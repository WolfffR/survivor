pub mod content;
mod ffi;
mod render;
mod rng;
mod sim;

/// Версия кода — пригодится и в APK, и в тестах.
pub const VERSION_CODE: u32 = 1;

pub use content::{load_dir, load_dirs, Content, LoadError};
pub use render::{Camera, Frame, BG, ENEMY_COLOR, HERO_COLOR, SHOT_COLOR};
pub use rng::{sub_seed, Rng};
pub use sim::{touching, Battle, Ev, PlayError, Status};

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
