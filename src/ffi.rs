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
    let cam = Camera::new(hx, hy, 0.0008);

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
