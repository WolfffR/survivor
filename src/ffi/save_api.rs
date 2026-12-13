//! Сохранение и загрузка забега.
//!
//! Вынесено из `ffi.rs`. Точки входа остаются точками входа:
//! `#[no_mangle] pub extern "C"`, просто лежат в своём файле.

use super::*;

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
