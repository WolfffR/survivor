// Кадр с новым спрайтом врага: сохранить PNG, чтобы ПОСМОТРЕТЬ глазами.
// Маска 24x24 выводится в 36x36 — проверяем, что силуэт читается.
use std::ffi::CString;
use survivor::ffi::{survivor_draw_rgb565, survivor_rgb565_len};
use survivor::ffi_open;
use survivor::rgb565_to_rgb as c565_to_rgb;

fn try_draw(buf: &mut [u16], t: u32, w: u32, h: u32, stride: u32) {
    let c = unsafe { survivor_draw_rgb565(buf.as_mut_ptr(), buf.len() as u32, t, w, h, stride) };
    // 6 = бой ждёт выбора улучшения; кадр при этом рисуется, это не ошибка.
    assert!(c == 0 || c == 6, "кадр не нарисовался на тике {t}: код {c}");
}

fn main() {
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let (w, h) = (720u32, 1280u32);
    let stride = w;
    let need = survivor_rgb565_len(w, h, stride) as usize;
    let mut buf = vec![0u16; need];

    // Догоняем до момента, когда враги в кадре. Кольцо спавна 500..700, враг
    // идёт со скоростью 2, поэтому до центра он добирается к ~250-му тику.
    // Кадр снимаем на том тике, где пикселей врага БОЛЬШЕ ВСЕГО.
    let want = survivor::rgb565(230, 80, 70);
    let mut best = 0usize;
    let mut best_snapshot = vec![0u16; need];
    for t in 1..=1200u32 {
        try_draw(&mut buf, t, w, h, stride);
        let n = buf.iter().filter(|p| **p == want).count();
        if n > best {
            best = n;
            best_snapshot.copy_from_slice(&buf);
        }
    }
    buf = best_snapshot;
    println!("пикселей врага в кадре: {best}");

    // RGB565 -> RGB8 для PNG.
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in buf.iter() {
        let c = c565_to_rgb(*p);
        rgb.extend_from_slice(&c);
    }
    let file = std::fs::File::create("/tmp/enemy_look.png").unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().unwrap();
    wr.write_image_data(&rgb).unwrap();
    println!("записано /tmp/enemy_look.png ({w}x{h})");
}
