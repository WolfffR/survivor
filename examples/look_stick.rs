// ЖИВОЙ КАДР с джойстиком: проверить ГЛАЗАМИ, что он рисуется и читается.
// Логика проверена отдельно (survivor_set_stick/survivor_stick), но игрок
// видит КАРТИНКУ — значит смотреть надо кадр, а не числа.
use std::ffi::CString;

use survivor::ffi::{survivor_draw_rgb565, survivor_rgb565_len, survivor_set_stick};
use survivor::ffi_open;
use survivor::rgb565_to_rgb;

fn main() {
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let (w, h) = (720u32, 1280u32);
    let stride = w;
    let need = survivor_rgb565_len(w, h, stride) as usize;
    let mut buf = vec![0u16; need];

    // Догоняем до момента, когда враги в кадре.
    for t in 1..=400u32 {
        let c = unsafe { survivor_draw_rgb565(buf.as_mut_ptr(), buf.len() as u32, t, w, h, stride) };
        assert!(c == 0 || c == 6, "кадр не нарисовался: код {c}");
    }

    // Палец коснулся в точке (200, 1000) и ушёл в (320, 1060): ручка обязана
    // сместиться, но не дальше радиуса — это и проверяем глазами.
    let code = unsafe { survivor_set_stick(1, 200, 1000, 320, 1060) };
    assert_eq!(code, 0, "состояние джойстика не записалось");

    let c = unsafe { survivor_draw_rgb565(buf.as_mut_ptr(), buf.len() as u32, 401, w, h, stride) };
    assert!(c == 0 || c == 6);

    // Сохранить кадр.
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in buf.iter() {
        rgb.extend_from_slice(&rgb565_to_rgb(*p));
    }
    let file = std::fs::File::create("/tmp/stick_frame.png").unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgb).unwrap();
    println!("записано /tmp/stick_frame.png ({w}x{h})");

    // Посчитать, сколько пикселей цвета обода/ручки: он должен быть виден.
    let ring = survivor::rgb565(200, 210, 235);
    let n = buf.iter().filter(|p| **p == ring).count();
    println!("пикселей цвета джойстика: {n}");
    assert!(n > 500, "джойстик почти не виден: {n} пикселей");
}
