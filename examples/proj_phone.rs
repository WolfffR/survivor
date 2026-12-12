// Кадр в РАЗМЕРЕ ТЕЛЕФОНА (1080x2207), как видит игрок.
use std::ffi::CString;

use survivor::{ffi_open, ffi_render_rgb};

fn main() {
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    if ffi_open(&dir) != 0 {
        return;
    }
    let (w, h) = (1080u32, 2207u32);
    let mut rgb = vec![0u8; (w * h * 3) as usize];

    let mut best = None;
    for t in 1..=400u32 {
        if ffi_render_rgb(&mut rgb, t, w, h) != 0 {
            continue;
        }
        let red = rgb.chunks_exact(3).filter(|p| p[0] > 150 && p[1] < 130).count();
        if red > 800 {
            best = Some((t, red));
            break;
        }
    }
    match best {
        Some((t, red)) => println!("кадр {t}: красных {red} — враги видны"),
        None => println!("врагов в кадре не было за 400 тиков"),
    }
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend_from_slice(&rgb);
    std::fs::write("/tmp/proj_frame.ppm", out).unwrap();
}
