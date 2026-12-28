//! Рендер: кадр в RGB, ARGB, RGB565 и указатель на буфер.
//!
//! Вынесено из `ffi.rs`. Точки входа остаются точками входа:
//! `#[no_mangle] pub extern "C"`, просто лежат в своём файле.

use super::*;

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
    // Ошибка `run` — не повод не рисовать. Если бой ждёт выбора улучшения,
    // он стоит на паузе сам (тик не растёт), и повторный вызов безопасен:
    // кадр нужен под меню, иначе экран замирает в момент выбора — ровно то,
    // что владелец называл зависанием.
    battle.set_viewport(width,height);
    if let Err(e) = battle.run(tick, None) {
        if !battle.awaiting_choice() {
            return 6;
        }
        eprintln!("[draw] tick={tick}: {e} — кадр рисуем, бой ждёт выбора");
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
    // Бой мог ОСТАНОВИТЬСЯ на выборе улучшения. Это не ошибка отрисовки:
    // бой сам себя держит на паузе (run() возвращает Paused и тик не растёт),
    // поэтому повторный вызов безопасен. Раньше здесь возвращался код 6, кадр
    // не рисовался вовсе, и игра выглядела мёртвой (логи: tick 61).
    // Ошибка `run` — не повод не рисовать. Если бой ждёт выбора улучшения,
    // он стоит на паузе сам (тик не растёт), и повторный вызов безопасен:
    // кадр нужен под меню, иначе экран замирает в момент выбора — ровно то,
    // что владелец называл зависанием.
    battle.set_viewport(width,height);
    if let Err(e) = battle.run(tick, None) {
        if !battle.awaiting_choice() {
            return 6;
        }
        eprintln!("[draw] tick={tick}: {e} — кадр рисуем, бой ждёт выбора");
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

/// Нарисовать кадр и СРАЗУ отдать его как ARGB — под одной блокировкой.
///
/// Почему не через `frame_ptr` + `rgb_to_argb`, как было раньше:
/// `frame_ptr` отдаёт адрес внутреннего Vec, но блокировку СНИМАЕТ. Между
/// возвратом указателя и чтением памяти `FRAME` может быть пересоздан
/// (смена размера окна, `reset`, следующий `draw`), и Java читает уже
/// освобождённый буфер. Это use-after-free на границе C-ABI: на устройстве
/// он выглядит как мусор на экране, падение в libc или зависание —
/// «через раз», потому что зависит от момента смены размера.
///
/// Здесь рисование и чтение пикселей идут под ОДНИМ guard-ом, копия
/// забирается в массив Java до его снятия. Указатель наружу не отдаётся.
#[no_mangle]
pub extern "C" fn survivor_draw_argb(
    out: *mut i32,
    cap: u32,
    tick: u32,
    width: u32,
    height: u32,
) -> i32 {
    if out.is_null() {
        return 2;
    }
    let need_px = (width as usize).saturating_mul(height as usize);
    if (cap as usize) < need_px {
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
    // Бой мог ОСТАНОВИТЬСЯ на выборе улучшения — это НЕ ошибка отрисовки.
    // run() сам держит бой на паузе, поэтому повторный вызов безопасен, а
    // кадр обязан быть нарисован: иначе игра выглядит мёртвой (логи: tick 61).
    // Откат тика назад НЕ делаем (Опус): бой и так стоит, а откат путает
    // счётчик и время.
    battle.set_viewport(width,height);
    match battle.run(tick, None) {
        Ok(_) => {}
        Err(_) => {
            if !battle.awaiting_choice() {
                return 6;
            }
        }
    }
    let (hx, hy) = battle.hero_pos();
    let cam = Camera::new(hx, hy, battle.camera_zoom());

    let mut fg = match FRAME.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let frame = fg.get_or_insert_with(|| Frame::new(width, height));
    frame.draw_into(battle, width, height, cam, None);
    if frame.pixels.len() < need_px * 3 {
        return 15;
    }

    // RGB8 -> ARGB_8888 прямо в массив Java, пока guard ещё наш.
    unsafe {
        let src = frame.pixels.as_ptr();
        for i in 0..need_px {
            let r = *src.add(i * 3) as u32;
            let g8 = *src.add(i * 3 + 1) as u32;
            let b = *src.add(i * 3 + 2) as u32;
            *out.add(i) = (0xFF00_0000u32 | (r << 16) | (g8 << 8) | b) as i32;
        }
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
    // Бой мог ОСТАНОВИТЬСЯ на выборе улучшения — это НЕ ошибка отрисовки.
    // run() сам держит бой на паузе, поэтому повторный вызов безопасен, а
    // кадр обязан быть нарисован: иначе игра выглядит мёртвой (логи: tick 61).
    // Откат тика назад НЕ делаем (Опус): бой и так стоит, а откат путает
    // счётчик и время.
    battle.set_viewport(width,height);
    match battle.run(tick, None) {
        Ok(_) => {}
        Err(_) => {
            if !battle.awaiting_choice() {
                return 6;
            }
        }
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
    // Ошибка `run` — не повод не рисовать. Если бой ждёт выбора улучшения,
    // он стоит на паузе сам (тик не растёт), и повторный вызов безопасен:
    // кадр нужен под меню, иначе экран замирает в момент выбора — ровно то,
    // что владелец называл зависанием.
    battle.set_viewport(width,height);
    if let Err(e) = battle.run(tick, None) {
        if !battle.awaiting_choice() {
            return 6;
        }
        eprintln!("[draw] tick={tick}: {e} — кадр рисуем, бой ждёт выбора");
    }
    let (hx, hy) = battle.hero_pos();
    let cam = Camera::new(hx, hy, battle.camera_zoom());
    let mut fg = match FRAME.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    let frame = fg.get_or_insert_with(|| Frame::new(width, height));
    // ПРЯМАЯ растеризация в формат окна: без промежуточного RGB8 на 7.2 МБ
    // и без конверсии 2.4 млн пикселей отдельным проходом. Замер:
    // 3.33 мс (RGB8->ARGB) против 0.31 мс (прямо в RGB565) на 1080x2207.
    let buf = unsafe { std::slice::from_raw_parts_mut(out, need) };
    frame.draw_into_rgb565(battle, width, height, cam, stride, buf, None);
    0
}

/// Сколько `u16` нужно для кадра при шаге строки окна.
/// Шаг окна может быть больше ширины (строка выровнена) — объём считается
/// как `(h-1)*stride + w`, поэтому длина кадра `h*w` не подходит.
/// 0 при нулевой геометрии.
#[no_mangle]
pub extern "C" fn survivor_rgb565_len(width: u32, height: u32, stride: u32) -> u32 {
    Frame::rgb565_len(width, height, stride) as u32
}
