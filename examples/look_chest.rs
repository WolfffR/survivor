// ЖИВОЙ КАДР С СУНДУКОМ: проверить глазами, что награду видно.
// Сундук спавнится на 44-й секунде (тик ~2670) в 90..140 от героя.
// Рисуем кадр сразу после появления — сундук обязан быть на экране.
use std::ffi::CString;

use survivor::ffi::{survivor_draw_rgb565, survivor_rgb565_len};
use survivor::ffi_open;
use survivor::rgb565_to_rgb;

fn main() {
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let (w, h) = (720u32, 1280u32);
    let stride = w;
    let need = survivor_rgb565_len(w, h, stride) as usize;
    let mut buf = vec![0u16; need];

    // Цвета сундука из рендера: тело [235,190,60], крышка [150,110,20].
    let body = survivor::rgb565(235, 190, 60);
    let lid = survivor::rgb565(150, 110, 20);

    // Идём по тикам и ищем кадр, где сундук В КАДРЕ (пиксели его цвета есть).
    let mut best_tick = 0u32;
    let mut best_n = 0usize;
    let mut best_snapshot = vec![0u16; need];
    for t in 1..=3200u32 {
        let c = unsafe { survivor_draw_rgb565(buf.as_mut_ptr(), buf.len() as u32, t, w, h, stride) };
        assert!(c == 0 || c == 6, "кадр не нарисовался на тике {t}: код {c}");
        let n = buf.iter().filter(|p| **p == body || **p == lid).count();
        if n > best_n {
            best_n = n;
            best_tick = t;
            best_snapshot.copy_from_slice(&buf);
        }
    }
    println!("лучший кадр: тик {best_tick}, пикселей сундука {best_n}");
    assert!(
        best_n > 200,
        "сундук НЕ ВИДЕН в кадре: {best_n} пикселей — игрок его не найдёт"
    );

    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in best_snapshot.iter() {
        rgb.extend_from_slice(&rgb565_to_rgb(*p));
    }
    let file = std::fs::File::create("/tmp/chest_frame.png").unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgb).unwrap();
    println!("записано /tmp/chest_frame.png");
}
