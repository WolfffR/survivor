pub mod clock;
pub mod content;
pub mod items;
pub mod save;
pub mod ffi;
/// JNI-мост для Android. Компилируется и на хосте: символы нужны
/// для проверки в живой JVM, а не только для сборки под arm64.
mod jni;
mod render;
pub mod rng;
mod sim;

/// Версия кода — пригодится и в APK, и в тестах.
pub const VERSION_CODE: u32 = 1;

pub use content::{load_dir, load_dirs, Content, LoadError, ModRef};
pub use clock::SimClock;
pub use save::{Save, SaveError, SAVE_SCHEMA};
pub use render::{rgb565, rgb565_to_rgb, Camera, Frame, PackError, BG, ENEMY_COLOR, HERO_COLOR, SHOT_COLOR};
pub use rng::{sub_seed, Rng};
pub use sim::{swept_touching, touching, touching_with, Battle, Ev, PlayError, Status};

/// Хостовые обёртки над C-ABI: те же функции, что зовёт Android, но без указателей.
/// Нужны, чтобы проверить контракт на хосте, а не гадать по сборке.
pub fn ffi_enemy_count(dir: &std::ffi::CStr) -> i32 {
    ffi::survivor_enemy_count(dir.as_ptr())
}

pub fn ffi_render_frame(
    dir: &std::ffi::CStr,
    out: &std::ffi::CStr,
    ticks: u32,
    width: u32,
    height: u32,
) -> i32 {
    ffi::survivor_render_frame(dir.as_ptr(), out.as_ptr(), ticks, width, height)
}

pub fn ffi_version() -> u32 {
    ffi::survivor_version()
}

/// Сбросить состояние боя в C-ABI (нужно тестам: они делят один процесс).
pub fn ffi_reset() {
    ffi::survivor_reset();
}

pub fn ffi_open(dir: &std::ffi::CStr) -> i32 {
    ffi::survivor_open(dir.as_ptr())
}

pub fn ffi_set_move(dx: i32, dy: i32) -> i32 {
    ffi::survivor_set_move(dx, dy)
}

pub fn ffi_choose(key: &std::ffi::CStr) -> i32 {
    ffi::survivor_choose(key.as_ptr())
}

pub fn ffi_choose_at(serial: u64, key: &std::ffi::CStr) -> i32 {
    ffi::survivor_choose_at(serial, key.as_ptr())
}

pub fn ffi_inventory(out: &mut [u8]) -> i32 {
    ffi::survivor_inventory(out.as_mut_ptr(), out.len() as u32)
}

pub fn ffi_hud(out: &mut [i32; 7]) -> i32 {
    ffi::survivor_hud(out.as_mut_ptr(), 7)
}

pub fn ffi_state(out: &mut [i32; 7]) -> i32 {
    ffi::survivor_state(out.as_mut_ptr(), out.len() as u32)
}

pub fn ffi_choice_options(buf: &mut [u8], sep: char) -> u32 {
    ffi::survivor_choice_options(
        buf.as_mut_ptr() as *mut std::os::raw::c_char,
        buf.len() as u32,
        sep as i32 as std::os::raw::c_char,
    )
}

/// Довести бой до абсолютного тика (тестам нужен шаг).
pub fn ffi_tick_to(tick: u32) -> i32 {
    ffi::survivor_run_to(tick)
}

pub fn ffi_draw(tick: u32, width: u32, height: u32) -> i32 {
    ffi::survivor_draw(tick, width, height)
}

pub fn ffi_render_rgb(out: &mut [u8], tick: u32, width: u32, height: u32) -> i32 {
    ffi::survivor_render_rgb(out.as_mut_ptr(), out.len() as u32, tick, width, height)
}

pub fn ffi_frame_ptr() -> (usize, u32) {
    let mut len = 0u32;
    let p = ffi::survivor_frame_ptr(&mut len);
    (p as usize, len)
}

pub fn ffi_reason(buf: &mut [u8]) -> u32 {
    ffi::survivor_reason(buf.as_mut_ptr() as *mut std::os::raw::c_char, buf.len() as u32)
}

pub fn ffi_bonus() -> i32 {
    ffi::survivor_bonus()
}

/// Прогресс героя через C-ABI, сырыми числами из контракта.
pub fn ffi_progress_into(out: &mut [i32], cap: u32) -> i32 {
    ffi::survivor_progress(out.as_mut_ptr(), cap)
}

/// Прогресс героя через C-ABI: (уровень, накопленный опыт).
pub fn ffi_progress() -> Option<(u32, i64)> {
    let mut out = [0i32; 3];
    if ffi::survivor_progress(out.as_mut_ptr(), 3) != 0 {
        return None;
    }
    let lo = out[1] as u32 as u64;
    let hi = out[2] as u32 as u64;
    Some((out[0] as u32, ((hi << 32) | lo) as i64))
}

pub fn ffi_kill_all() -> i32 {
    ffi::survivor_kill_all()
}

pub fn ffi_set_paused(paused: bool) -> i32 {
    ffi::survivor_set_paused(if paused { 1 } else { 0 })
}

pub fn ffi_set_input_blocked(blocked: bool) -> i32 {
    ffi::survivor_set_input_blocked(if blocked { 1 } else { 0 })
}

pub fn ffi_focus(gained: bool) -> i32 {
    ffi::survivor_focus(if gained { 1 } else { 0 })
}

pub fn ffi_flags_get() -> Option<(bool, bool)> {
    let mut out = [0i32; 2];
    if ffi::survivor_flags(out.as_mut_ptr(), 2) != 0 {
        return None;
    }
    Some((out[0] != 0, out[1] != 0))
}

/// Кадр в буфер окна RGB565 (путь для `ANativeWindow`). Тесты зовут тот же
/// C-ABI, что и приложение, поэтому раскладка проверяется не по копии кода.
pub fn ffi_draw_rgb565(out: &mut [u16], tick: u32, width: u32, height: u32, stride: u32) -> i32 {
    ffi::survivor_draw_rgb565(
        out.as_mut_ptr(),
        out.len() as u32,
        tick,
        width,
        height,
        stride,
    )
}

pub fn ffi_rgb565_len(width: u32, height: u32, stride: u32) -> u32 {
    ffi::survivor_rgb565_len(width, height, stride)
}

/// Учесть кадр длиной `frame_ms` и получить абсолютный тик по сумме времени.
pub fn ffi_clock_advance(frame_ms: u32) -> Option<u32> {
    let mut tick = 0u32;
    if ffi::survivor_clock_advance(frame_ms, &mut tick) != 0 {
        return None;
    }
    Some(tick)
}

/// Накопленное игровое время кадра (мс) и частота тиков через C-ABI.
pub fn ffi_clock() -> Option<(u64, u32)> {
    let mut out = [0i32; 3];
    if ffi::survivor_clock(out.as_mut_ptr(), 3) != 0 {
        return None;
    }
    let lo = out[0] as u32 as u64;
    let hi = out[1] as u32 as u64;
    Some(((hi << 32) | lo, out[2] as u32))
}

pub fn ffi_save(path: &std::ffi::CStr, content: &std::ffi::CStr) -> i32 {
    ffi::survivor_save(path.as_ptr(), content.as_ptr())
}

pub fn ffi_load(path: &std::ffi::CStr, content: &std::ffi::CStr) -> i32 {
    ffi::survivor_load(path.as_ptr(), content.as_ptr())
}

/// Ключи классов контента через C-ABI. `None` — контент не читается.
pub fn ffi_class_options(dir: &std::ffi::CStr, sep: char) -> Option<String> {
    let need = ffi::survivor_class_options(dir.as_ptr(), std::ptr::null_mut(), 0, sep as u8 as std::os::raw::c_char);
    if need == 0 {
        return None;
    }
    let mut buf = vec![0u8; need as usize + 1];
    let n = ffi::survivor_class_options(
        dir.as_ptr(),
        buf.as_mut_ptr() as *mut std::os::raw::c_char,
        buf.len() as u32,
        sep as u8 as std::os::raw::c_char,
    );
    buf.truncate(n as usize);
    String::from_utf8(buf).ok()
}

/// Открыть бой выбранным классом через C-ABI.
pub fn ffi_open_with_class(dir: &std::ffi::CStr, class: &std::ffi::CStr) -> i32 {
    ffi::survivor_open_with_class(dir.as_ptr(), class.as_ptr())
}

/// Класс текущего боя через C-ABI. `None` — боя нет или забег без класса.
pub fn ffi_current_class() -> Option<String> {
    let need = ffi::survivor_class(std::ptr::null_mut(), 0);
    if need == 0 {
        return None;
    }
    let mut buf = vec![0u8; need as usize + 1];
    let n = ffi::survivor_class(buf.as_mut_ptr() as *mut std::os::raw::c_char, buf.len() as u32);
    buf.truncate(n as usize);
    String::from_utf8(buf).ok()
}
