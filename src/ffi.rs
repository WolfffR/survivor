//! C-ABI для Android: то, что вызывает Java/Kotlin через JNI.
//!
//! Здесь только входные точки, никакой логики: вся игра — в sim/content/render.
//!
//! Производительность: бой живёт между вызовами. Раньше `survivor_render_frame`
//! заново читал JSON и прогонял бой с первого тика на каждый кадр — замер показал
//! 11× дороже шага поверх готового состояния (examples/prof_reload.rs).

use std::path::Path;
use std::sync::Mutex;

use crate::clock::SimClock;
use crate::render::{Camera, Frame};
use crate::{load_dir, Battle};

static BATTLE: Mutex<Option<Battle>> = Mutex::new(None);
static FRAME: Mutex<Option<Frame>> = Mutex::new(None);
/// Причина последнего отказа запуска (контент неиграбелен).
static LAST_REASON: Mutex<Option<String>> = Mutex::new(None);
/// Игровое время кадра. Живёт рядом с боем: частота тиков приходит из контента
/// (`limits.tick_hz`), а перевод «миллисекунды → тик» обязан быть один на всё
/// приложение, иначе физика зависит от FPS.
static CLOCK: Mutex<Option<SimClock>> = Mutex::new(None);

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
    // Контент бывает валиден как данные (тесты симуляции грузят его без
    // героя), но неиграбелен: с нулевой скоростью герой стоит, и по экрану
    // это неотличимо от зависания. Отдельный код 15 и причина для приложения.
    if let Err(why) = content.playability() {
        if let Ok(mut r) = LAST_REASON.lock() {
            *r = Some(why);
        }
        return 20;
    }
    let battle = match Battle::new(content) {
        Ok(b) => b,
        Err(_) => return 5,
    };
    let rate = battle.tick_hz();
    match BATTLE.lock() {
        Ok(mut g) => *g = Some(battle),
        Err(_) => return 8,
    }
    if let Ok(mut c) = CLOCK.lock() {
        *c = Some(SimClock::new(rate));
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
    // Бой мог ОСТАНОВИТЬСЯ на выборе улучшения — это НЕ ошибка отрисовки.
    // run() сам держит бой на паузе, поэтому повторный вызов безопасен, а
    // кадр обязан быть нарисован: иначе игра выглядит мёртвой (логи: tick 61).
    // Откат тика назад НЕ делаем (Опус): бой и так стоит, а откат путает
    // счётчик и время.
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

/// Сбросить бой: следующий кадр начнётся с загрузки контента.
#[no_mangle]
pub extern "C" fn survivor_reset() -> i32 {
    if let Ok(mut g) = BATTLE.lock() {
        *g = None;
    }
    if let Ok(mut g) = FRAME.lock() {
        *g = None;
    }
    if let Ok(mut c) = CLOCK.lock() {
        *c = None;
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
/// Инвентарь текстом: `ключ:стаки` через `\0`, в конце `\0\0`.
///
/// Текстом, а не числами: набор предметов — это ДАННЫЕ контента, число
/// предметов меняется модом, и фиксированный массив чисел пришлось бы
/// расширять с каждой правкой мода. Строку экран разберёт сам.
///
/// Малый буфер — отрицательный ответ с нужным размером, как у меню выбора:
/// обрезанный список предметов выглядел бы как «часть инвентаря пропала».
#[no_mangle]
pub extern "C" fn survivor_inventory(out: *mut u8, cap: u32) -> i32 {
    if out.is_null() {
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
    let mut text = String::new();
    for (key, stacks) in b.inventory() {
        text.push_str(&key);
        text.push(':');
        text.push_str(&stacks.to_string());
        text.push('\0');
    }
    text.push('\0');
    let need = text.len();
    if (cap as usize) < need {
        return -(need as i32);
    }
    unsafe {
        std::ptr::copy_nonoverlapping(text.as_ptr(), out, need);
    }
    0
}

/// Полное состояние для экрана: hp, максимум hp, опыт, порог следующей
/// ступени, уровень, тик.
///
/// Зачем отдельно от `state`: там 7 чисел и нет максимума hp и порога опыта,
/// а без них полосы не нарисовать — нечего брать в знаменатель. Формат:
/// `[hp, hp_max, xp, xp_next, level, tick, enemies]`.
#[no_mangle]
pub extern "C" fn survivor_hud(out: *mut i32, cap: u32) -> i32 {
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
    let (hp, hp_max, xp, xp_next, level) = b.hud();
    unsafe {
        *out = hp;
        *out.add(1) = hp_max;
        *out.add(2) = xp as i32;
        *out.add(3) = xp_next as i32;
        *out.add(4) = level as i32;
        *out.add(5) = b.tick() as i32;
        *out.add(6) = b.living_count() as i32;
    }
    0
}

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
    // Ошибка `run` — не повод не рисовать. Если бой ждёт выбора улучшения,
    // он стоит на паузе сам (тик не растёт), и повторный вызов безопасен:
    // кадр нужен под меню, иначе экран замирает в момент выбора — ровно то,
    // что владелец называл зависанием.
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

/// Отладка: позиции врагов и героя в мировых координатах.
/// Возвращает число записанных пар (x, y); out — массив i32 парами.
#[no_mangle]
pub extern "C" fn survivor_debug_enemies(out: *mut i32, cap: u32) -> i32 {
    if out.is_null() || cap < 2 {
        return -2;
    }
    let b = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return -8,
    };
    let battle = match b.as_ref() {
        Some(x) => x,
        None => return -13,
    };
    let (hx, hy) = battle.hero_pos();
    let mut n = 0u32;
    unsafe {
        *out = hx;
        *out.add(1) = hy;
    }
    n += 1;
    for (_, ex, ey) in battle.enemies_xy() {
        if n + 1 >= cap {
            break;
        }
        unsafe {
            *out.add(n as usize * 2) = ex;
            *out.add(n as usize * 2 + 1) = ey;
        }
        n += 1;
    }
    n as i32
}

/// Меню выбора улучшений ОДНИМ снимком: serial, число вариантов и строки.
///
/// Зачем снимок, а не отдельные опросы (Опус, оба): между «дай номер» и «дай
/// список» предложение может смениться, и UI покажет варианты от одного меню
/// с номером от другого. Тап применится не туда.
///
/// Формат: [serial:i64][count:i32][key1]\0[label1]\0[key2]\0[label2]\0...
/// Возвращает число записанных байт, 0 — выбора нет, отрицательное — мало
/// места (UI пересоздаёт буфер). Ключ нужен для команды, подпись — на экран.
#[no_mangle]
pub extern "C" fn survivor_choice_menu(buf: *mut std::os::raw::c_char, cap: u32) -> i32 {
    if buf.is_null() || cap < 12 {
        return -12;
    }
    let b = match BATTLE.lock() {
        Ok(g) => g,
        Err(_) => return -8,
    };
    let battle = match b.as_ref() {
        Some(x) => x,
        None => return -13,
    };
    if !battle.awaiting_choice() {
        return 0;
    }
    let options = battle.choice_options();
    if options.is_empty() {
        return 0;
    }
    let serial = battle.choice_serial();
    let count = options.len() as i32;

    // Сначала считаем нужный размер: частичная выдача опаснее отказа,
    // потому что UI покажет обрезанное меню и применит не то.
    let mut need = 12usize;
    for k in &options {
        need += k.len() + 1;
        need += battle.choice_label(k).len() + 1;
    }
    if (cap as usize) < need {
        return -(need as i32);
    }

    unsafe {
        let p = buf as *mut u8;
        std::ptr::copy_nonoverlapping(serial.to_le_bytes().as_ptr(), p, 8);
        std::ptr::copy_nonoverlapping(count.to_le_bytes().as_ptr(), p.add(8), 4);
        let mut at = 12usize;
        for k in &options {
            for part in [k.as_str(), battle.choice_label(k).as_str()] {
                let bytes = part.as_bytes();
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.add(at), bytes.len());
                at += bytes.len();
                *p.add(at) = 0;
                at += 1;
            }
        }
        need as i32
    }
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

/// Причина последнего отказа запуска (обычно: почему контент неиграбелен).
/// Возвращает длину строки без нуля; 0 — причины нет.
#[no_mangle]
pub extern "C" fn survivor_reason(buf: *mut std::os::raw::c_char, cap: u32) -> u32 {
    if buf.is_null() || cap == 0 {
        return 0;
    }
    let text = LAST_REASON
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default();
    let bytes = text.as_bytes();
    let n = bytes.len().min(cap as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, n);
        *buf.add(n) = 0;
    }
    n as u32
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
    // Ошибка `run` — не повод не рисовать. Если бой ждёт выбора улучшения,
    // он стоит на паузе сам (тик не растёт), и повторный вызов безопасен:
    // кадр нужен под меню, иначе экран замирает в момент выбора — ровно то,
    // что владелец называл зависанием.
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
    let battle = match Battle::resume(content, &save.snapshot()) {
        Ok(b) => b,
        Err(_) => return 18,
    };
    let rate = battle.tick_hz();
    let tick = battle.tick();
    match BATTLE.lock() {
        Ok(mut g) => *g = Some(battle),
        Err(_) => return 8,
    }
    // Время забега не начинается с нуля: бой продолжается с тика сейва,
    // и первый кадр не имеет права откатить его назад.
    if let Ok(mut c) = CLOCK.lock() {
        let mut clock = SimClock::new(rate);
        clock.rebase(tick);
        *c = Some(clock);
    }
    0
}

/// Учесть кадр длиной `frame_ms` и отдать абсолютный тик, до которого бой
/// обязан дойти. Именно это число приложение передаёт в `survivor_run_to` /
/// `survivor_draw`: тик считается по СУММЕ времени, а не по числу кадров,
/// поэтому 30 и 144 кадра в секунду дают одинаковый мир.
///
/// Тик не двигает: шагает его обычный `run_to`. Так «сколько прошло времени»
/// и «сделать шаг» — разные решения, и одно можно проверить без другого.
///
/// 0 при успехе; 2 нулевой указатель; 19 часы не заведены (боя нет).
#[no_mangle]
pub extern "C" fn survivor_clock_advance(frame_ms: u32, out_tick: *mut u32) -> i32 {
    if out_tick.is_null() {
        return 2;
    }
    // Пауза не копит время — и это проверяется по ФАКТУ состояния боя, а не
    // вторым флагом рядом с часами: второй флаг разъезжается с первым, и
    // «снял паузу — бой догнал минуту» получается молча.
    let paused = match BATTLE.lock() {
        Ok(g) => match g.as_ref() {
            Some(b) => b.paused(),
            None => return 19,
        },
        Err(_) => return 8,
    };
    let mut c = match CLOCK.lock() {
        Ok(c) => c,
        Err(_) => return 8,
    };
    match c.as_mut() {
        Some(clock) => {
            let tick = if paused { clock.target_tick() } else { clock.advance(frame_ms) };
            unsafe { *out_tick = tick };
            0
        }
        None => 19,
    }
}

/// Накопленное игровое время кадра в миллисекундах и частота тиков.
/// out — массив минимум из 3 i32: [elapsed_ms low, elapsed_ms high, rate_hz].
/// Нужно приложению для отладки и тесту — чтобы проверить, что пауза время
/// не копит, не читая состояние мира.
/// 0 при успехе; 2 буфер мал; 19 часы не заведены.
#[no_mangle]
pub extern "C" fn survivor_clock(out: *mut i32, cap: u32) -> i32 {
    if out.is_null() || cap < 3 {
        return 2;
    }
    let c = match CLOCK.lock() {
        Ok(c) => c,
        Err(_) => return 8,
    };
    match c.as_ref() {
        Some(clock) => {
            let ms = clock.elapsed_ms();
            unsafe {
                *out = ms as u32 as i32;
                *out.add(1) = (ms >> 32) as u32 as i32;
                *out.add(2) = clock.rate_hz() as i32;
            }
            0
        }
        None => 19,
    }
}

/// Ключи классов, объявленных в контенте, через разделитель `sep`.
///
/// Это меню выбора, и оно выводится из данных: список берётся из
/// `Content.classes`, а не пишется в приложении вторым литералом. Порядок
/// по алфавиту ключей — одинаковый при каждом запуске.
///
/// Возвращает длину строки (без нуля) или 0, если контент не прочитался.
/// Буфер мал — строка обрезается, поэтому UI, которому нужен полный список,
/// сначала спрашивает длину с пустым буфером.
#[no_mangle]
pub extern "C" fn survivor_class_options(
    content_dir: *const std::os::raw::c_char,
    buf: *mut std::os::raw::c_char,
    cap: u32,
    sep: std::os::raw::c_char,
) -> u32 {
    let dir = match unsafe { cstr(content_dir) } {
        Some(d) => d,
        None => return 0,
    };
    let joined = match load_dir(Path::new(&dir)) {
        Ok(c) => c
            .classes
            .iter()
            .map(|k| k.key.clone())
            .collect::<Vec<_>>()
            .join(&(sep as u8 as char).to_string()),
        Err(_) => return 0,
    };
    if buf.is_null() || cap == 0 {
        return joined.chars().count() as u32;
    }
    let bytes = joined.as_bytes();
    let n = bytes.len().min(cap as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, n);
        *buf.add(n) = 0;
    }
    n as u32
}

/// Открыть бой выбранным классом. Пустой ключ — класс из контента, как был.
///
/// Класс выбирается ДО первого тика: статы героя, его набор заклинаний и
/// пассивки считаются при сборке боя. Ключ, которого нет в контенте, —
/// отказ с кодом 5 (бой не собрался), а не молчаливая игра прежним классом:
/// игрок только что ткнул в этот класс в меню.
///
/// 0 успех; 2 пустой путь; 4 контент не читается; 5 класса нет в контенте
/// (или бой не собрался); 8 замок отравлен.
#[no_mangle]
pub extern "C" fn survivor_open_with_class(
    content_dir: *const std::os::raw::c_char,
    class_key: *const std::os::raw::c_char,
) -> i32 {
    let dir = match unsafe { cstr(content_dir) } {
        Some(d) => d,
        None => return 2,
    };
    let pick = match unsafe { cstr(class_key) } {
        Some(k) => k,
        None => return 2,
    };
    let content = match load_dir(Path::new(&dir)) {
        Ok(c) => c,
        Err(_) => return 4,
    };
    let content = if pick.is_empty() {
        content
    } else {
        match content.with_class(&pick) {
            Ok(c) => c,
            Err(_) => return 5,
        }
    };
    let battle = match Battle::new(content) {
        Ok(b) => b,
        Err(_) => return 5,
    };
    let rate = battle.tick_hz();
    match BATTLE.lock() {
        Ok(mut g) => *g = Some(battle),
        Err(_) => return 8,
    }
    if let Ok(mut c) = CLOCK.lock() {
        *c = Some(SimClock::new(rate));
    }
    0
}

/// Класс текущего боя (`mod:id`) в буфер. Возвращает длину строки; 0 —
/// боя нет или забег без класса. Нужно приложению, чтобы показать, кем
/// играет забег, и чтобы тест сверил выбор с боем.
#[no_mangle]
pub extern "C" fn survivor_class(
    buf: *mut std::os::raw::c_char,
    cap: u32,
) -> u32 {
    let key = match BATTLE.lock() {
        Ok(g) => g
            .as_ref()
            .and_then(|b| b.class_key().map(|k| k.to_string()))
            .unwrap_or_default(),
        Err(_) => String::new(),
    };
    if buf.is_null() || cap == 0 {
        return key.len() as u32;
    }
    let bytes = key.as_bytes();
    let n = bytes.len().min(cap as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, n);
        *buf.add(n) = 0;
    }
    n as u32
}

/// Состояние джойстика: где палец и где он начал касание.
///
/// Хранится в статике, а не в бою: это ВВОД, и он не входит в состояние мира.
/// Симуляция по-прежнему видит только вектор `set_move` — значит детерминизм
/// от сида не страдает, а запись повтора может хранить вектор по тикам.
static STICK: Mutex<(bool, i32, i32, i32, i32)> = Mutex::new((false, 0, 0, 0, 0));

/// Записать состояние джойстика в координатах КАДРА (пиксели буфера).
///
/// `active` — палец на экране. `ox, oy` — где началось касание, `cx, cy` —
/// где палец сейчас. Java зовёт это на DOWN/MOVE/UP, а Rust рисует круги
/// последним слоем кадра: отдельная поверхность и Bitmap ради двух
/// окружностей не нужны.
///
/// 0 успех; 8 блокировка отравлена.
#[no_mangle]
pub extern "C" fn survivor_set_stick(
    active: i32,
    ox: i32,
    oy: i32,
    cx: i32,
    cy: i32,
) -> i32 {
    let mut s = match STICK.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    *s = (active != 0, ox, oy, cx, cy);
    0
}

/// Прочитать состояние джойстика (для тестов и отладки).
#[no_mangle]
pub extern "C" fn survivor_stick(out: *mut i32, cap: u32) -> i32 {
    if out.is_null() || cap < 5 {
        return 2;
    }
    let s = match STICK.lock() {
        Ok(g) => g,
        Err(_) => return 8,
    };
    unsafe {
        *out.add(0) = s.0 as i32;
        *out.add(1) = s.1;
        *out.add(2) = s.2;
        *out.add(3) = s.3;
        *out.add(4) = s.4;
    }
    0
}

/// Состояние джойстика для рендера: (ox, oy, cx, cy) или None, если пальца нет.
///
/// Отдельная функция, а не прямой доступ к `STICK`: рендер не должен знать
/// про мьютекс, и брать блокировку на каждый кадр ради четырёх чисел дороже,
/// чем прочитать один раз.
pub fn stick_state() -> Option<(i32, i32, i32, i32)> {
    if let Ok(s) = STICK.lock() {
        if s.0 {
            return Some((s.1, s.2, s.3, s.4));
        }
    }
    None
}
