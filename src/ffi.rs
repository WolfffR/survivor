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

mod clock_api;
mod render_api;
mod save_api;

pub use clock_api::{survivor_clock, survivor_clock_advance};
pub use render_api::{
    survivor_draw, survivor_draw_argb, survivor_draw_rgb565, survivor_frame_ptr,
    survivor_render_frame, survivor_render_rgb, survivor_rgb565_len,
};
pub use save_api::{survivor_load, survivor_save};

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
        // Старый клиент по-прежнему получает ровно семь чисел.
        if cap>=16 {
            for (i,n) in b.expedition_hud().into_iter().enumerate(){ *out.add(i+7)=n; }
        }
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
