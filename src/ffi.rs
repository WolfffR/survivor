//! C-ABI для Android: то, что вызывает Java/Kotlin через JNI.
//!
//! Здесь только входные точки, никакой логики: вся игра — в sim/content/render.
//!
//! Производительность: бой живёт между вызовами. Раньше `survivor_render_frame`
//! заново читал JSON и прогонял бой с первого тика на каждый кадр — замер показал
//! 11× дороже шага поверх готового состояния (examples/prof_reload.rs).

use std::path::Path;
use std::sync::Mutex;

use crate::render::{Camera, Frame};
use crate::{load_dir, Battle};

static BATTLE: Mutex<Option<Battle>> = Mutex::new(None);
static FRAME: Mutex<Option<Frame>> = Mutex::new(None);

/// Версия сборки — приложение может показать её и проверить, что .so свежая.
#[no_mangle]
pub extern "C" fn survivor_version() -> u32 {
    crate::VERSION_CODE
}

unsafe fn cstr(p: *const std::os::raw::c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    std::ffi::CStr::from_ptr(p).to_str().ok().map(|s| s.to_string())
}

/// Загрузить бой из каталога с JSON и держать его в памяти.
/// Возвращает 0 при успехе.
#[no_mangle]
pub extern "C" fn survivor_open(content_dir: *const std::os::raw::c_char) -> i32 {
    let dir = match unsafe { cstr(content_dir) } {
        Some(d) => d,
        None => return 2,
    };
    let content = match load_dir(Path::new(&dir)) {
        Ok(c) => c,
        Err(_) => return 4,
    };
    let battle = match Battle::new(content) {
        Ok(b) => b,
        Err(_) => return 5,
    };
    match BATTLE.lock() {
        Ok(mut g) => *g = Some(battle),
        Err(_) => return 8,
    }
    0
}

/// Довести бой до абсолютного тика `tick` и сохранить кадр в PNG.
/// Первый вызов загружает контент, дальше только шагает. Возвращает 0 при успехе.
#[no_mangle]
pub extern "C" fn survivor_render_frame(
    content_dir: *const std::os::raw::c_char,
    out_png: *const std::os::raw::c_char,
    tick: u32,
    width: u32,
    height: u32,
) -> i32 {
    let dir = match unsafe { cstr(content_dir) } {
        Some(d) => d,
        None => return 2,
    };
    let out = match unsafe { cstr(out_png) } {
        Some(o) => o,
        None => return 3,
    };

    let mut guard = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    if guard.is_none() {
        drop(guard);
        let c = match std::ffi::CString::new(dir) {
            Ok(c) => c,
            Err(_) => return 3,
        };
        let code = survivor_open(c.as_ptr());
        if code != 0 {
            return code;
        }
        guard = match BATTLE.lock() {
            Ok(g) => g,
            Err(_) => return 8,
        };
    }

    let battle = match guard.as_mut() {
        Some(b) => b,
        None => return 8,
    };
    if battle.run(tick, None).is_err() {
        return 6;
    }
    let (hx, hy) = battle.hero_pos();
    let cam = Camera::new(hx, hy, battle.camera_zoom());

    // Геометрия не меняется между кадрами: держим буфер, а не выделяем 7.4 МБ заново.
    let mut fg = match FRAME.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let frame = fg.get_or_insert_with(|| Frame::new(width, height));
    frame.draw_into(battle, width, height, cam, None);
    match frame.save_png(Path::new(&out)) {
        Ok(()) => 0,
        Err(_) => 7,
    }
}

/// Сбросить бой: следующий кадр начнётся с загрузки контента.
#[no_mangle]
pub extern "C" fn survivor_reset() -> i32 {
    if let Ok(mut g) = BATTLE.lock() {
        *g = None;
    }
    if let Ok(mut g) = FRAME.lock() {
        *g = None;
    }
    0
}

/// Направление движения героя: dx и dy равны -1, 0 или 1.
/// Держится до следующего вызова — экран нажал, отпустил, зовёт с (0,0).
/// 0 при успехе, 9 если бой не открыт, 10 если направление вне -1..1.
#[no_mangle]
pub extern "C" fn survivor_set_move(dx: i32, dy: i32) -> i32 {
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    match g.as_mut() {
        Some(b) => {
            if b.input_blocked() {
                // Отдельный код на каждый отказ: приложение по 10 будет
                // искать ошибку в своём стике, а тут ввод просто закрыт.
                return 14;
            }
            match b.set_move(dx, dy) {
                Ok(()) => 0,
                Err(_) => 10,
            }
        }
        None => 9,
    }
}

/// Пауза сима. На паузе тик не идёт и НЕ копится: снял паузу — бой
/// продолжается с того же тика. Это отдельный флаг от блока ввода.
/// 0 при успехе, 9 если бой не открыт.
#[no_mangle]
pub extern "C" fn survivor_set_paused(paused: i32) -> i32 {
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    match g.as_mut() {
        Some(b) => {
            b.set_paused(paused != 0);
            0
        }
        None => 9,
    }
}

/// Заблокировать ввод, НЕ останавливая бой (экран меню, мини-игра).
/// 0 при успехе, 9 если бой не открыт.
#[no_mangle]
pub extern "C" fn survivor_set_input_blocked(blocked: i32) -> i32 {
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    match g.as_mut() {
        Some(b) => {
            b.set_input_blocked(blocked != 0);
            0
        }
        None => 9,
    }
}

/// Окно потеряло/получило фокус. Потеря сбрасывает зажатый стик и закрывает
/// ввод: иначе герой идёт сам без пальца. Возврат открывает ввод, но стик
/// остаётся в нуле. 0 при успехе, 9 если бой не открыт.
#[no_mangle]
pub extern "C" fn survivor_focus(gained: i32) -> i32 {
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    match g.as_mut() {
        Some(b) => {
            if gained != 0 {
                b.focus_gained();
            } else {
                b.focus_lost();
            }
            0
        }
        None => 9,
    }
}

/// Флаги кадра: out — массив минимум из 2 i32 — [paused, input_blocked].
/// Отдельный вызов, а не расширение survivor_state: приложение, собранное
/// под старый контракт из 7 чисел, не должно получать мусор в конце.
/// 0 при успехе, 2 мал буфер, 9 нет боя.
#[no_mangle]
pub extern "C" fn survivor_flags(out: *mut i32, cap: u32) -> i32 {
    if out.is_null() || cap < 2 {
        return 2;
    }
    let g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let b = match g.as_ref() {
        Some(b) => b,
        None => return 9,
    };
    unsafe {
        *out = if b.paused() { 1 } else { 0 };
        *out.add(1) = if b.input_blocked() { 1 } else { 0 };
    }
    0
}

/// Выбрать улучшение по ключу из предложения с номером `serial`.
/// Номер UI получает из survivor_choice_options / survivor_state.
/// Ключ вне предложения и устаревший номер отвергаются.
/// 0 при успехе, 9 нет боя, 11 выбор закрыт / ключ не предложен / номер устарел.
#[no_mangle]
pub extern "C" fn survivor_choose_at(
    serial: u64,
    key: *const std::os::raw::c_char,
) -> i32 {
    let k = match unsafe { cstr(key) } {
        Some(k) => k,
        None => return 2,
    };
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    match g.as_mut() {
        Some(b) => match b.choose_at(serial, &k) {
            Ok(()) => 0,
            Err(_) => 11,
        },
        None => 9,
    }
}

/// Выбрать улучшение по ключу без номера предложения.
/// Оставлено для совместимости; предпочтителен survivor_choose_at.
#[no_mangle]
pub extern "C" fn survivor_choose(key: *const std::os::raw::c_char) -> i32 {
    let k = match unsafe { cstr(key) } {
        Some(k) => k,
        None => return 2,
    };
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    match g.as_mut() {
        Some(b) => match b.choose(&k) {
            Ok(()) => 0,
            Err(_) => 11,
        },
        None => 9,
    }
}

/// Состояние боя одним вызовом, чтобы Java не звала несколько функций на кадр.
/// out — массив минимум из 7 i32:
/// [tick, hero_hp, hero_x, hero_y, alive, pending, choice_serial].
/// 0 при успехе, 9 если бой не открыт.
#[no_mangle]
pub extern "C" fn survivor_state(out: *mut i32, cap: u32) -> i32 {
    if out.is_null() || cap < 7 {
        return 2;
    }
    let g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let b = match g.as_ref() {
        Some(b) => b,
        None => return 9,
    };
    let (hx, hy) = b.hero_pos();
    unsafe {
        *out = b.tick() as i32;
        *out.add(1) = b.hero_hp();
        *out.add(2) = hx;
        *out.add(3) = hy;
        *out.add(4) = b.living_count() as i32;
        *out.add(5) = if b.awaiting_choice() { 1 } else { 0 };
        // Номер предложения обрезан до i32: UI передаёт его назад как u64.
        *out.add(6) = b.choice_serial() as i32;
    }
    0
}

/// Ключи, из которых сейчас можно выбрать, через разделитель `sep`.
/// Возвращает длину строки (без нуля). Пустая строка — выбор не открыт.
#[no_mangle]
pub extern "C" fn survivor_choice_options(
    buf: *mut std::os::raw::c_char,
    cap: u32,
    sep: std::os::raw::c_char,
) -> u32 {
    if buf.is_null() || cap == 0 {
        return 0;
    }
    let joined = match BATTLE.lock() {
        Ok(g) => match g.as_ref() {
            Some(b) => b.choice_options().join(&(sep as u8 as char).to_string()),
            None => String::new(),
        },
        Err(_) => String::new(),
    };
    let bytes = joined.as_bytes();
    let n = bytes.len().min(cap as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, n);
        *buf.add(n) = 0;
    }
    n as u32
}

/// Довести бой до абсолютного тика `tick` без отрисовки. Нужно приложению,
/// когда кадры идут реже, чем тики, и тестам.
/// 0 при успехе, 9 нет боя, 6 бой не смог шагнуть.
#[no_mangle]
pub extern "C" fn survivor_run_to(tick: u32) -> i32 {
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    match g.as_mut() {
        Some(b) => match b.run(tick, None) {
            Ok(_) => 0,
            Err(_) => 6,
        },
        None => 9,
    }
}

/// Текущий бонус урона героя (сумма выбранных улучшений).
/// -1 если бой не открыт.
#[no_mangle]
pub extern "C" fn survivor_bonus() -> i32 {
    match BATTLE.lock() {
        Ok(g) => match g.as_ref() {
            Some(b) => b.bonus(),
            None => -1,
        },
        Err(_) => -1,
    }
}

/// Прогресс героя: сколько опыта накоплено и сколько ступеней пройдено.
///
/// Отдельная функция, а не восьмое число в `survivor_state`: приложение,
/// собранное под старый контракт из семи чисел, не должно получить мусор в
/// переиспользованном массиве.
///
/// out — минимум 3 i32: `[level, xp_low, xp_high]`. Опыт — 64-битный и
/// отдаётся двумя половинами, а не обрезком: обрезанный счётчик соврёт молча,
/// а «опыт переполнился» игрок обязан увидеть в цифре, а не в поведении.
/// 0 при успехе; 2 мал буфер; 9 бой не открыт.
#[no_mangle]
pub extern "C" fn survivor_progress(out: *mut i32, cap: u32) -> i32 {
    if out.is_null() || cap < 3 {
        return 2;
    }
    let g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let b = match g.as_ref() {
        Some(b) => b,
        None => return 9,
    };
    let xp = b.xp() as u64;
    unsafe {
        *out = b.level() as i32;
        *out.add(1) = (xp & 0xffff_ffff) as u32 as i32;
        *out.add(2) = (xp >> 32) as u32 as i32;
    }
    0
}

/// Убить всех врагов (для тестов и отладки). Не игровая механика:
/// в приложении не вызывается. 0 при успехе, 9 нет боя.
#[no_mangle]
pub extern "C" fn survivor_kill_all() -> i32 {
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    match g.as_mut() {
        Some(b) => {
            b.kill_all_for_tests();
            0
        }
        None => 9,
    }
}

/// Довести бой до тика, нарисовать кадр во ВНУТРЕННИЙ буфер и ничего не
/// копировать. Затем забрать указатель через survivor_frame_ptr.
/// Это самый быстрый путь: нет ни PNG, ни копии 7.4 МБ.
/// 0 при успехе; 13 если бой не открыт; 6 если бой не смог шагнуть.
#[no_mangle]
pub extern "C" fn survivor_draw(tick: u32, width: u32, height: u32) -> i32 {
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let battle = match g.as_mut() {
        Some(b) => b,
        None => return 13,
    };
    if battle.run(tick, None).is_err() {
        return 6;
    }
    let (hx, hy) = battle.hero_pos();
    let cam = Camera::new(hx, hy, battle.camera_zoom());
    let mut fg = match FRAME.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let frame = fg.get_or_insert_with(|| Frame::new(width, height));
    frame.draw_into(battle, width, height, cam, None);
    0
}

/// Довести бой до тика `tick`, нарисовать кадр и отдать СЫРОЙ буфер RGB
/// в память вызывающего. Никакого PNG: кодирование zlib — 73–89% времени
/// кадра (замер examples/prof_png.rs), приложению оно не нужно, если кадр
/// рисуется на экран напрямую.
///
/// out — буфер минимум width*height*3 байт (RGB8, построчно).
/// 0 при успехе; 12 если буфер мал; 13 если бой не открыт.
#[no_mangle]
pub extern "C" fn survivor_render_rgb(
    out: *mut u8,
    cap: u32,
    tick: u32,
    width: u32,
    height: u32,
) -> i32 {
    if out.is_null() {
        return 2;
    }
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let battle = match g.as_mut() {
        Some(b) => b,
        None => return 13,
    };
    if battle.run(tick, None).is_err() {
        return 6;
    }
    let (hx, hy) = battle.hero_pos();
    let cam = Camera::new(hx, hy, battle.camera_zoom());

    let mut fg = match FRAME.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let frame = fg.get_or_insert_with(|| Frame::new(width, height));
    frame.draw_into(battle, width, height, cam, None);

    let need = frame.pixels.len();
    if (cap as usize) < need {
        return 12;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(frame.pixels.as_ptr(), out, need);
    }
    0
}

/// Указатель на внутренний буфер последнего кадра — без копирования.
/// Валиден до следующего вызова, который меняет кадр (render_rgb,
/// render_frame, reset). Длину отдаёт через out_len, если он не нулевой.
/// Возвращает нуль, если кадра ещё нет.
#[no_mangle]
pub extern "C" fn survivor_frame_ptr(out_len: *mut u32) -> *const u8 {
    let fg = match FRAME.lock() {
        Ok(g) => g,
        Err(_) => return std::ptr::null(),
    };
    match fg.as_ref() {
        Some(f) => {
            if !out_len.is_null() {
                unsafe { *out_len = f.pixels.len() as u32 };
            }
            f.pixels.as_ptr()
        }
        None => std::ptr::null(),
    }
}

/// Сколько живых врагов в бою из каталога. -1 при ошибке загрузки.
#[no_mangle]
pub extern "C" fn survivor_enemy_count(content_dir: *const std::os::raw::c_char) -> i32 {
    let dir = match unsafe { cstr(content_dir) } {
        Some(d) => d,
        None => return -1,
    };
    let content = match load_dir(Path::new(&dir)) {
        Ok(c) => c,
        Err(_) => return -1,
    };
    match Battle::new(content) {
        Ok(battle) => battle.enemies_xy().len() as i32,
        Err(_) => -1,
    }
}

/// Сколько `u16` нужно для кадра при шаге строки окна.
/// Шаг окна может быть больше ширины (строка выровнена) — объём считается
/// как `(h-1)*stride + w`, поэтому длина кадра `h*w` не подходит.
/// 0 при нулевой геометрии.
#[no_mangle]
pub extern "C" fn survivor_rgb565_len(width: u32, height: u32, stride: u32) -> u32 {
    Frame::rgb565_len(width, height, stride) as u32
}

/// Довести бой до тика, нарисовать кадр и упаковать его в буфер окна
/// RGB565 построчно по `stride`. Это путь для `ANativeWindow`:
/// кодирования нет вовсе, объём вдвое меньше RGB888.
///
/// `out` — буфер минимум `survivor_rgb565_len(w, h, stride)` элементов `u16`.
/// Пиксель `(x, y)` пишется в `y*stride + x`; хвост строки (от `w` до
/// `stride`) не трогается — он принадлежит окну, а не нам.
///
/// 0 при успехе; 2 нулевой указатель; 6 бой не смог шагнуть;
/// 12 буфер мал; 13 бой не открыт; 15 шаг строки меньше ширины.
#[no_mangle]
pub extern "C" fn survivor_draw_rgb565(
    out: *mut u16,
    cap: u32,
    tick: u32,
    width: u32,
    height: u32,
    stride: u32,
) -> i32 {
    if out.is_null() {
        return 2;
    }
    if (stride as u64) < width as u64 {
        return 15;
    }
    let need = Frame::rgb565_len(width, height, stride);
    if (cap as usize) < need {
        return 12;
    }
    let mut g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let battle = match g.as_mut() {
        Some(b) => b,
        None => return 13,
    };
    if battle.run(tick, None).is_err() {
        return 6;
    }
    let (hx, hy) = battle.hero_pos();
    let cam = Camera::new(hx, hy, battle.camera_zoom());
    let mut fg = match FRAME.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let frame = fg.get_or_insert_with(|| Frame::new(width, height));
    frame.draw_into(battle, width, height, cam, None);
    let buf = unsafe { std::slice::from_raw_parts_mut(out, need) };
    match frame.pack_rgb565(buf, stride) {
        Ok(()) => 0,
        Err(_) => 12,
    }
}

/// Записать прогресс боя в файл сейва (атомарно, см. `Save::write_atomic`).
///
/// `content_dir` читается только ради списка модов: сейв хранит ключи и версии,
/// а не индексы, и без них загрузка не сможет понять, тот ли это мир.
/// 0 при успехе; 9 бой не открыт; 2 плохой путь; 4 контент не читается;
/// 16 сейв не записался.
#[no_mangle]
pub extern "C" fn survivor_save(
    path: *const std::os::raw::c_char,
    content_dir: *const std::os::raw::c_char,
) -> i32 {
    let out = match unsafe { cstr(path) } {
        Some(p) => p,
        None => return 2,
    };
    let dir = match unsafe { cstr(content_dir) } {
        Some(d) => d,
        None => return 2,
    };
    let content = match load_dir(Path::new(&dir)) {
        Ok(c) => c,
        Err(_) => return 4,
    };
    let g = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let battle = match g.as_ref() {
        Some(b) => b,
        None => return 9,
    };
    let save = crate::save::Save::from_battle_with_mods(battle, &content);
    match save.write_atomic(Path::new(&out)) {
        Ok(()) => 0,
        Err(_) => 16,
    }
}

/// Поднять бой из файла сейва и держать его в памяти вместо текущего.
///
/// Отказы не молчат и не начинают забег с нуля: сейв, записанный не с этим
/// набором модов или с чужим прогрессом волн, — это потеря прогресса, о которой
/// игрок обязан узнать. 0 при успехе; 2 плохой путь; 4 контент не читается;
/// 16 сейв не читается; 17 сейв не от этого контента (мод/версия);
/// 18 бой не поднялся (прогресс не сходится с контентом).
#[no_mangle]
pub extern "C" fn survivor_load(
    path: *const std::os::raw::c_char,
    content_dir: *const std::os::raw::c_char,
) -> i32 {
    let file = match unsafe { cstr(path) } {
        Some(p) => p,
        None => return 2,
    };
    let dir = match unsafe { cstr(content_dir) } {
        Some(d) => d,
        None => return 2,
    };
    let content = match load_dir(Path::new(&dir)) {
        Ok(c) => c,
        Err(_) => return 4,
    };
    let save = match crate::save::Save::load(Path::new(&file)) {
        Ok(s) => s,
        Err(_) => return 16,
    };
    if save.check_mods(&content).is_err() {
        return 17;
    }
    let battle = match Battle::from_save(content, &save) {
        Ok(b) => b,
        Err(_) => return 18,
    };
    match BATTLE.lock() {
        Ok(mut g) => {
            *g = Some(battle);
            0
        }
        Err(_) => 8,
    }
}
