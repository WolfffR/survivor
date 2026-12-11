//! C-ABI для Android: то, что вызывает Java/Kotlin через JNI.
//!
//! Здесь только входные точки, никакой логики: вся игра — в sim/content/render.

use std::path::Path;

use crate::render::{Camera, Frame};
use crate::{load_dir, Battle};

/// Версия сборки — приложение может показать её и проверить, что .so свежая.
#[no_mangle]
pub extern "C" fn survivor_version() -> u32 {
    crate::VERSION_CODE
}

/// Прогнать бой из каталога с JSON и сохранить кадр в PNG.
/// Возвращает 0 при успехе, иначе код ошибки (см. survivor_last_error).
#[no_mangle]
pub extern "C" fn survivor_render_frame(
    content_dir: *const std::os::raw::c_char,
    out_png: *const std::os::raw::c_char,
    ticks: u32,
    width: u32,
    height: u32,
) -> i32 {
    if content_dir.is_null() || out_png.is_null() {
        return 2;
    }
    let dir = match unsafe { std::ffi::CStr::from_ptr(content_dir) }.to_str() {
        Ok(s) => s.to_string(),
        Err(_) => return 3,
    };
    let out = match unsafe { std::ffi::CStr::from_ptr(out_png) }.to_str() {
        Ok(s) => s.to_string(),
        Err(_) => return 3,
    };

    let content = match load_dir(Path::new(&dir)) {
        Ok(c) => c,
        Err(_) => return 4,
    };
    let mut battle = match Battle::new(content) {
        Ok(b) => b,
        Err(_) => return 5,
    };
    if battle.run(ticks, None).is_err() {
        return 6;
    }
    let (hx, hy) = battle.hero_pos();
    let frame = Frame::render(&battle, width, height, Camera::new(hx, hy, 0.0008));
    match frame.save_png(Path::new(&out)) {
        Ok(()) => 0,
        Err(_) => 7,
    }
}

/// Сколько живых врагов в бою из каталога. -1 при ошибке загрузки.
#[no_mangle]
pub extern "C" fn survivor_enemy_count(content_dir: *const std::os::raw::c_char) -> i32 {
    if content_dir.is_null() {
        return -1;
    }
    let dir = match unsafe { std::ffi::CStr::from_ptr(content_dir) }.to_str() {
        Ok(s) => s.to_string(),
        Err(_) => return -1,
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
