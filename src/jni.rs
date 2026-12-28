//! JNI-мост: то, что Java видит как `native`-методы `com.wolf.survivor.Native`.
//!
//! Зачем отдельный файл: `survivor_*` — это C-ABI, а `Native.java` объявляет
//! JNI-методы, которые JVM ищет по имени `Java_<пакет>_<класс>_<метод>`.
//! Без этих символов `System.loadLibrary` проходит, а первый же вызов падает
//! `UnsatisfiedLinkError` — APK собирается, подписывается и не работает.
//! Так и было до этого файла: в `.so` не было ни одного JNI-символа.
//!
//! Раскладку таблицы JNIEnv берём из `jni-sys` (`JNINativeInterface_` —
//! union по версиям API; `GetStringUTFChars`, `GetArrayLength` и работа с
//! массивами есть уже в 1.1, поэтому читаем через `v1_1`), а не пишем руками: первая
//! версия этого файла описывала слоты сама и падала SIGSEGV внутри libc на
//! первом же `enemyCount` — слот читался не по тому смещению. Опасный код
//! без проверки смещений не пишется.
//!
//! Здесь только разбор аргументов JNI и вызов уже проверенных `survivor_*`.
//! Логики игры нет: она в sim/content/render.

use std::ffi::{c_char, CStr, CString};
use std::ptr;

use jni_sys::{jboolean, jbyteArray, jclass, jint, jintArray, jobject, jlong, jshortArray, jstring, JNIEnv, JNI_FALSE};

use crate::ffi;

/// Строка из Java. `None` — null или битый UTF-8: вызывающий отдаёт свой код.
unsafe fn get_string(env: *mut JNIEnv, s: jstring) -> Option<String> {
    if s.is_null() || env.is_null() {
        return None;
    }
    let mut is_copy: jboolean = JNI_FALSE;
    let p = ((**env).v1_1.GetStringUTFChars)(env, s, &mut is_copy);
    if p.is_null() {
        return None;
    }
    let out = CStr::from_ptr(p).to_str().ok().map(|v| v.to_string());
    ((**env).v1_1.ReleaseStringUTFChars)(env, s, p);
    out
}

unsafe fn cstring(s: Option<String>) -> Option<CString> {
    s.and_then(|v| CString::new(v).ok())
}

/// Прогнать замыкание с C-строкой; пустой/битый путь — код 2, без паники
/// на границе C.
unsafe fn with_path<F>(env: *mut JNIEnv, s: jstring, f: F) -> jint
where
    F: FnOnce(*const c_char) -> jint,
{
    match cstring(get_string(env, s)) {
        Some(c) => f(c.as_ptr()),
        None => 2,
    }
}

/// Скопировать буфер библиотеки в `int[]` Java. `None` — массив мал.
unsafe fn write_ints<F>(env: *mut JNIEnv, out: jintArray, need: i32, fill: F) -> jint
where
    F: FnOnce(*mut i32) -> jint,
{
    if out.is_null() || env.is_null() {
        return 2;
    }
    if ((**env).v1_1.GetArrayLength)(env, out) < need {
        return 2;
    }
    let mut is_copy: jboolean = JNI_FALSE;
    let p = ((**env).v1_1.GetIntArrayElements)(env, out, &mut is_copy);
    if p.is_null() {
        return 2;
    }
    let code = fill(p);
    // 0 = скопировать обратно и освободить временную копию.
    ((**env).v1_1.ReleaseIntArrayElements)(env, out, p, 0);
    code
}

// --- версия, загрузка, сброс ---

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_version(
    _env: *mut JNIEnv,
    _class: jclass,
) -> jint {
    ffi::survivor_version() as jint
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_open(
    env: *mut JNIEnv,
    _class: jclass,
    dir: jstring,
) -> jint {
    unsafe { with_path(env, dir, |p| ffi::survivor_open(p)) }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_reset(_env: *mut JNIEnv, _class: jclass) {
    ffi::survivor_reset();
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_enemyCount(
    env: *mut JNIEnv,
    _class: jclass,
    dir: jstring,
) -> jint {
    unsafe { with_path(env, dir, |p| ffi::survivor_enemy_count(p)) }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_renderFrame(
    env: *mut JNIEnv,
    _class: jclass,
    dir: jstring,
    out: jstring,
    tick: jint,
    width: jint,
    height: jint,
) -> jint {
    unsafe {
        let Some(d) = cstring(get_string(env, dir)) else { return 2 };
        let Some(o) = cstring(get_string(env, out)) else { return 3 };
        ffi::survivor_render_frame(d.as_ptr(), o.as_ptr(), tick as u32, width as u32, height as u32)
    }
}

// --- ввод ---

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_setMove(
    _env: *mut JNIEnv,
    _class: jclass,
    dx: jint,
    dy: jint,
) -> jint {
    ffi::survivor_set_move(dx, dy)
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_choose(
    env: *mut JNIEnv,
    _class: jclass,
    key: jstring,
) -> jint {
    unsafe { with_path(env, key, |p| ffi::survivor_choose(p)) }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_chooseAt(
    env: *mut JNIEnv,
    _class: jclass,
    serial: jlong,
    key: jstring,
) -> jint {
    unsafe { with_path(env, key, |p| ffi::survivor_choose_at(serial as u64, p)) }
}

/// Пауза — не команда, а состояние: `jboolean` приходит как 0/1.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_setPaused(
    _env: *mut JNIEnv,
    _class: jclass,
    paused: jboolean,
) -> jint {
    ffi::survivor_set_paused(if paused { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_setInputBlocked(
    _env: *mut JNIEnv,
    _class: jclass,
    blocked: jboolean,
) -> jint {
    ffi::survivor_set_input_blocked(if blocked { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_focus(
    _env: *mut JNIEnv,
    _class: jclass,
    gained: jboolean,
) -> jint {
    ffi::survivor_focus(if gained { 1 } else { 0 })
}

// --- состояние ---

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_state(
    env: *mut JNIEnv,
    _class: jclass,
    out: jintArray,
) -> jint {
    unsafe { write_ints(env, out, 7, |p| ffi::survivor_state(p, 7)) }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_hud(
    env: *mut JNIEnv,
    _class: jclass,
    out: jintArray,
) -> jint {
    unsafe {
        if out.is_null() || env.is_null() { return 2; }
        let size=if ((**env).v1_1.GetArrayLength)(env,out)>=16 {16}else{7};
        write_ints(env,out,size,|p|ffi::survivor_hud(p,size as u32))
    }
}

/// Инвентарь строкой `ключ:стаки\0...\0`. Тот же контракт, что у меню:
/// малый буфер — отрицательный ответ с нужным размером.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_inventory(
    env: *mut JNIEnv,
    _class: jclass,
    arr: jbyteArray,
) -> jint {
    unsafe {
        if env.is_null() || arr.is_null() {
            return -2;
        }
        let cap = ((**env).v1_1.GetArrayLength)(env, arr) as u32;
        let mut is_copy: jboolean = JNI_FALSE;
        let buf = ((**env).v1_1.GetByteArrayElements)(env, arr, &mut is_copy);
        if buf.is_null() {
            return -2;
        }
        let code = crate::ffi::survivor_inventory(buf as *mut u8, cap);
        ((**env).v1_1.ReleaseByteArrayElements)(env, arr, buf, 0);
        code as jint
    }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_flags(
    env: *mut JNIEnv,
    _class: jclass,
    out: jintArray,
) -> jint {
    unsafe { write_ints(env, out, 2, |p| ffi::survivor_flags(p, 2)) }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_progress(
    env: *mut JNIEnv,
    _class: jclass,
    out: jintArray,
) -> jint {
    unsafe { write_ints(env, out, 3, |p| ffi::survivor_progress(p, 3)) }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_choiceOptions(
    env: *mut JNIEnv,
    _class: jclass,
    buf: jbyteArray,
    sep: u16,
) -> jint {
    unsafe {
        if buf.is_null() || env.is_null() {
            return 0;
        }
        let cap = ((**env).v1_1.GetArrayLength)(env, buf);
        if cap <= 0 {
            return 0;
        }
        let mut is_copy: jboolean = JNI_FALSE;
        let p = ((**env).v1_1.GetByteArrayElements)(env, buf, &mut is_copy);
        if p.is_null() {
            return 0;
        }
        let n = ffi::survivor_choice_options(p as *mut c_char, cap as u32, sep as u8 as c_char);
        ((**env).v1_1.ReleaseByteArrayElements)(env, buf, p, 0);
        n as jint
    }
}

/// `long` в Java — знаковый i64; указатель укладывается в него как есть.
/// Причина последнего отказа запуска в byte[] (UTF-8). Возвращает длину.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_reason(
    env: *mut JNIEnv,
    _class: jclass,
    buf: jbyteArray,
) -> jint {
    unsafe {
        if env.is_null() || buf.is_null() {
            return 0;
        }
        let cap = ((**env).v1_1.GetArrayLength)(env, buf);
        if cap <= 0 {
            return 0;
        }
        let mut text = vec![0u8; cap as usize];
        let n = ffi::survivor_reason(
            text.as_mut_ptr() as *mut c_char,
            cap as u32,
        ) as usize;
        if n == 0 {
            return 0;
        }
        ((**env).v1_1.SetByteArrayRegion)(
            env,
            buf,
            0,
            n as i32,
            text.as_ptr() as *const i8,
        );
        n as jint
    }
}

/// Скопировать кадр из памяти библиотеки в int[] Java как ARGB_8888.
///
/// Зачем нужно: кадр лежит в Rust как RGB8 (3 байта на пиксель), Bitmap
/// требует int на пиксель. Прочитать память по адресу из Java нельзя, поэтому
/// перевод делается здесь — заодно без промежуточного byte[].
///
/// Возврат: 0 ок; 2 массив мал или нулевой указатель.
/// Рисует кадр и отдаёт ARGB — рисование и копирование под одной
/// блокировкой в Rust. Заменяет пару framePtr+rgbToArgb, где указатель
/// читался после снятия блокировки (use-after-free при смене размера).
/// Снимок меню выбора: serial, число вариантов, пары ключ/подпись.
/// Один вызов, чтобы номер и список были из ОДНОГО меню (Опус).
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_choiceMenu(
    env: *mut JNIEnv,
    _class: jclass,
    arr: jbyteArray,
) -> jint {
    unsafe {
        if env.is_null() || arr.is_null() {
            return -2;
        }
        let cap = ((**env).v1_1.GetArrayLength)(env, arr) as u32;
        if cap < 12 {
            return -12;
        }
        let mut is_copy: jboolean = JNI_FALSE;
        let buf = ((**env).v1_1.GetByteArrayElements)(env, arr, &mut is_copy);
        if buf.is_null() {
            return -2;
        }
        let code = crate::ffi::survivor_choice_menu(buf as *mut std::os::raw::c_char, cap);
        // 0 — записать изменения обратно в массив Java.
        ((**env).v1_1.ReleaseByteArrayElements)(env, arr, buf, 0);
        code as jint
    }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_drawArgb(
    env: *mut JNIEnv,
    _class: jclass,
    out: jintArray,
    tick: jint,
    width: jint,
    height: jint,
) -> jint {
    unsafe {
        if env.is_null() || out.is_null() || width <= 0 || height <= 0 {
            return 2;
        }
        let count = (width as i64) * (height as i64);
        if count <= 0 || count > i32::MAX as i64 {
            return 2;
        }
        if ((**env).v1_1.GetArrayLength)(env, out) < count as jint {
            return 2;
        }
        let mut is_copy: jboolean = JNI_FALSE;
        let dst = ((**env).v1_1.GetIntArrayElements)(env, out, &mut is_copy);
        if dst.is_null() {
            return 2;
        }
        let code = crate::ffi::survivor_draw_argb(
            dst as *mut i32,
            count as u32,
            tick as u32,
            width as u32,
            height as u32,
        );
        // 0 на запись, чтобы JVM скопировала значения обратно в массив.
        ((**env).v1_1.ReleaseIntArrayElements)(env, out, dst, 0);
        code as jint
    }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_rgbToArgb(
    env: *mut JNIEnv,
    _class: jclass,
    ptr: jlong,
    out: jintArray,
    count: jint,
) -> jint {
    unsafe {
        if env.is_null() || out.is_null() || ptr == 0 || count <= 0 {
            return 2;
        }
        if ((**env).v1_1.GetArrayLength)(env, out) < count {
            return 2;
        }
        let mut is_copy: jboolean = JNI_FALSE;
        let dst = ((**env).v1_1.GetIntArrayElements)(env, out, &mut is_copy);
        if dst.is_null() {
            return 2;
        }
        let src = ptr as *const u8;
        for i in 0..count as isize {
            let r = *src.offset(i * 3) as u32;
            let g = *src.offset(i * 3 + 1) as u32;
            let b = *src.offset(i * 3 + 2) as u32;
            // ARGB_8888: альфа сверху, иначе прозрачный
            *dst.offset(i) = (0xFF00_0000u32 | (r << 16) | (g << 8) | b) as i32;
        }
        ((**env).v1_1.ReleaseIntArrayElements)(env, out, dst, 0);
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_framePtr(
    env: *mut JNIEnv,
    _class: jclass,
    out_len: jintArray,
) -> jlong {
    unsafe {
        let mut len = 0u32;
        let p = ffi::survivor_frame_ptr(&mut len);
        if !out_len.is_null() && !env.is_null()
            && ((**env).v1_1.GetArrayLength)(env, out_len) >= 1
        {
            let mut is_copy: jboolean = JNI_FALSE;
            let q = ((**env).v1_1.GetIntArrayElements)(env, out_len, &mut is_copy);
            if !q.is_null() {
                ptr::write(q, len as jint);
                ((**env).v1_1.ReleaseIntArrayElements)(env, out_len, q, 0);
            }
        }
        p as usize as jlong
    }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_renderRgb(
    env: *mut JNIEnv,
    _class: jclass,
    out: jbyteArray,
    tick: jint,
    width: jint,
    height: jint,
) -> jint {
    unsafe {
        if out.is_null() || env.is_null() {
            return 2;
        }
        let cap = ((**env).v1_1.GetArrayLength)(env, out);
        if cap <= 0 {
            return 2;
        }
        let mut is_copy: jboolean = JNI_FALSE;
        let p = ((**env).v1_1.GetByteArrayElements)(env, out, &mut is_copy);
        if p.is_null() {
            return 2;
        }
        let code = ffi::survivor_render_rgb(p as *mut u8, cap as u32, tick as u32, width as u32, height as u32);
        ((**env).v1_1.ReleaseByteArrayElements)(env, out, p, 0);
        code
    }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_draw(
    _env: *mut JNIEnv,
    _class: jclass,
    tick: jint,
    width: jint,
    height: jint,
) -> jint {
    ffi::survivor_draw(tick as u32, width as u32, height as u32)
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_runTo(
    _env: *mut JNIEnv,
    _class: jclass,
    tick: jint,
) -> jint {
    ffi::survivor_run_to(tick as u32)
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_bonus(
    _env: *mut JNIEnv,
    _class: jclass,
) -> jint {
    ffi::survivor_bonus()
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_killAll(
    _env: *mut JNIEnv,
    _class: jclass,
) -> jint {
    ffi::survivor_kill_all()
}

/// Кадр в буфер окна RGB565: кодирования нет, объём вдвое меньше RGB888.
/// Это путь для `ANativeWindow` с `WINDOW_FORMAT_RGB_565`. Шаг строки окна
/// (`ANativeWindow_Buffer::stride`) передаётся явно: он больше ширины,
/// если строка выровнена, и брать `width` вместо него нельзя — картинка съедет.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_drawRgb565(
    env: *mut JNIEnv,
    _class: jclass,
    out: jshortArray,
    tick: jint,
    width: jint,
    height: jint,
    stride: jint,
) -> jint {
    unsafe {
        if out.is_null() || env.is_null() {
            return 2;
        }
        let cap = ((**env).v1_1.GetArrayLength)(env, out);
        if cap <= 0 {
            return 2;
        }
        let mut is_copy: jboolean = JNI_FALSE;
        let p = ((**env).v1_1.GetShortArrayElements)(env, out, &mut is_copy);
        if p.is_null() {
            return 2;
        }
        let code = ffi::survivor_draw_rgb565(
            p as *mut u16,
            cap as u32,
            tick as u32,
            width as u32,
            height as u32,
            stride as u32,
        );
        // 0 = скопировать обратно и освободить временную копию.
        ((**env).v1_1.ReleaseShortArrayElements)(env, out, p, 0);
        code
    }
}

/// Длина буфера RGB565 при шаге строки окна. Отдельный вызов, а не формула
/// на Java-стороне: раскладку буфера держит тот, кто в него пишет.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_rgb565Len(
    _env: *mut JNIEnv,
    _class: jclass,
    width: jint,
    height: jint,
    stride: jint,
) -> jint {
    if width < 0 || height < 0 || stride < 0 {
        return 0;
    }
    ffi::survivor_rgb565_len(width as u32, height as u32, stride as u32) as jint
}

/// Сейв: записать прогресс боя в файл. Моды берутся из того же каталога,
/// с которым бой загружен, — иначе сейв запишет чужой набор и не откроется.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_save(
    env: *mut JNIEnv,
    _class: jclass,
    path: jstring,
    dir: jstring,
) -> jint {
    unsafe {
        let Some(p) = cstring(get_string(env, path)) else { return 2 };
        let Some(d) = cstring(get_string(env, dir)) else { return 2 };
        ffi::survivor_save(p.as_ptr(), d.as_ptr())
    }
}

/// Сейв: поднять бой из файла. Отказ не «начинает заново» молча — у него свой
/// код (16/17/18), приложение решает, показать ошибку или новый забег.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_load(
    env: *mut JNIEnv,
    _class: jclass,
    path: jstring,
    dir: jstring,
) -> jint {
    unsafe {
        let Some(p) = cstring(get_string(env, path)) else { return 2 };
        let Some(d) = cstring(get_string(env, dir)) else { return 2 };
        ffi::survivor_load(p.as_ptr(), d.as_ptr())
    }
}

/// Кадр длиной `frame_ms`: отдать абсолютный тик по СУММЕ игрового времени.
/// out — массив минимум из 1: [tick]. Тик не двигает — шагает runTo/draw.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_clockAdvance(
    env: *mut JNIEnv,
    _class: jclass,
    frame_ms: jint,
    out: jintArray,
) -> jint {
    unsafe {
        write_ints(env, out, 1, |p| {
            let mut tick = 0u32;
            let code = ffi::survivor_clock_advance(frame_ms.max(0) as u32, &mut tick);
            if code == 0 {
                *p = tick as i32;
            }
            code
        })
    }
}

/// Накопленное игровое время и частота тиков: out = [msLow, msHigh, rateHz].
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_clock(
    env: *mut JNIEnv,
    _class: jclass,
    out: jintArray,
) -> jint {
    unsafe { write_ints(env, out, 3, |p| ffi::survivor_clock(p, 3)) }
}

// --- выбор класса перед забегом ---

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_classOptions(
    env: *mut JNIEnv,
    _class: jclass,
    dir: jstring,
    buf: jbyteArray,
    sep: u16,
) -> jint {
    unsafe {
        if env.is_null() {
            return 0;
        }
        let cap = if buf.is_null() { 0 } else { ((**env).v1_1.GetArrayLength)(env, buf) };
        let mut is_copy: jboolean = JNI_FALSE;
        let p = if cap > 0 {
            ((**env).v1_1.GetByteArrayElements)(env, buf, &mut is_copy)
        } else {
            ptr::null_mut()
        };
        // Длину спрашиваем всегда, даже с пустым буфером: UI сначала узнаёт
        // размер, потом выделяет массив.
        let n = with_path(env, dir, |c| {
            ffi::survivor_class_options(c, p as *mut c_char, cap.max(0) as u32, sep as u8 as c_char)
                as jint
        });
        if !p.is_null() {
            ((**env).v1_1.ReleaseByteArrayElements)(env, buf, p, 0);
        }
        n
    }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_openWithClass(
    env: *mut JNIEnv,
    _class: jclass,
    dir: jstring,
    class_key: jstring,
) -> jint {
    unsafe {
        let Some(d) = cstring(get_string(env, dir)) else { return 2 };
        let k = cstring(get_string(env, class_key)).unwrap_or_else(|| CString::new("").unwrap());
        ffi::survivor_open_with_class(d.as_ptr(), k.as_ptr())
    }
}

#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_currentClass(
    env: *mut JNIEnv,
    _class: jclass,
    buf: jbyteArray,
) -> jint {
    unsafe {
        if buf.is_null() || env.is_null() {
            // Длину всё равно отдаём: UI узнаёт размер до выделения.
            return ffi::survivor_class(ptr::null_mut(), 0) as jint;
        }
        let cap = ((**env).v1_1.GetArrayLength)(env, buf);
        if cap <= 0 {
            return 0;
        }
        let mut is_copy: jboolean = JNI_FALSE;
        let p = ((**env).v1_1.GetByteArrayElements)(env, buf, &mut is_copy);
        if p.is_null() {
            return 0;
        }
        let n = ffi::survivor_class(p as *mut c_char, cap as u32);
        ((**env).v1_1.ReleaseByteArrayElements)(env, buf, p, 0);
        n as jint
    }
}

/// Кадр ПРЯМО в прямой буфер Java (`java.nio.ByteBuffer.allocateDirect`).
///
/// Зачем отдельный вызов, если есть `drawRgb565`: тот пишет в `short[]` через
/// `GetShortArrayElements`, а короткие массивы в ART живут в куче Java —
/// JNI обязан либо отдать КОПИЮ, либо закрепить массив, и то и другое стоит
/// прохода по 2.4 млн элементов. Прямой буфер живёт вне кучи Java, его адрес
/// отдаётся без копии, и `Bitmap.copyPixelsFromBuffer` заберёт его тоже без
/// промежуточного массива.
///
/// Замер: путь через `short[]` — 0.83 мс, этот — 0.27 мс на 1080x2207.
///
/// 0 успех; 2 буфер пуст или не прямой; 6 бой не смог шагнуть; 13 боя нет;
/// 15 stride меньше width.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_drawRgb565Direct(
    env: *mut JNIEnv,
    _class: jclass,
    buf: jobject,
    tick: jint,
    width: jint,
    height: jint,
    stride: jint,
) -> jint {
    unsafe {
        if buf.is_null() || env.is_null() {
            return 2;
        }
        // GetDirectBufferAddress/Capacity добавлены в JNI 1.4, а `v1_1` — срез
        // таблицы по версии 1.1: там их нет. Читаем через полную таблицу.
        let p = ((**env).v1_4.GetDirectBufferAddress)(env, buf);
        if p.is_null() {
            // Не прямой буфер — вызывающий обязан был создать allocateDirect.
            return 2;
        }
        let cap = ((**env).v1_4.GetDirectBufferCapacity)(env, buf);
        if cap <= 0 {
            return 2;
        }
        // Буфер — байты, а кадр пишется парами: сравнивать надо элементы.
        let elems = (cap as usize) / 2;
        ffi::survivor_draw_rgb565(
            p as *mut u16,
            elems as u32,
            tick as u32,
            width as u32,
            height as u32,
            stride as u32,
        )
    }
}

/// Состояние джойстика из Java: где палец начал и где сейчас (пиксели кадра).
///
/// Отдельно от `Native_setMove`: тот отдаёт вектор в СИМУЛЯЦИЮ, а этот —
/// экранные координаты для ОТРИСОВКИ. Без него джойстик не виден: рендер
/// читает состояние, которое никто не заполняет.
///
/// 0 успех; 8 блокировка отравлена.
#[no_mangle]
pub extern "system" fn Java_com_wolf_survivor_Native_setStick(
    _env: *mut JNIEnv,
    _class: jclass,
    active: jint,
    ox: jint,
    oy: jint,
    cx: jint,
    cy: jint,
) -> jint {
    ffi::survivor_set_stick(active, ox, oy, cx, cy)
}
