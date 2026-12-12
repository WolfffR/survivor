// Цена упаковки кадра в RGB565 против PNG-пути и пути с копией RGB8.
// Запуск: cargo run --release --example prof_565 [кадров]
use std::time::Instant;

fn pct(s: &[f64], p: f64) -> f64 {
    s[(((s.len() as f64) - 1.0) * p).round() as usize]
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(200);
    let (w, h) = (1080u32, 2400u32);
    let stride = w + 8; // как выравнивает окно

    // Кадр уже нарисован: мерим только упаковку, рисование — отдельное слагаемое.
    let mut f = survivor::Frame::new(w, h);
    for (i, p) in f.pixels.iter_mut().enumerate() {
        *p = (i % 251) as u8;
    }
    let need = survivor::Frame::rgb565_len(w, h, stride);
    let mut out = vec![0u16; need];

    let mut pack = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        f.pack_rgb565(&mut out, stride).unwrap();
        std::hint::black_box(&out);
        pack.push(t.elapsed().as_secs_f64() * 1e3);
    }

    // Копия RGB8 наружу — то, что делает render_rgb (7.4 МБ memcpy).
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    let mut copy = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        rgb.copy_from_slice(&f.pixels);
        std::hint::black_box(&rgb);
        copy.push(t.elapsed().as_secs_f64() * 1e3);
    }

    // PNG в файл — путь отладки, для сравнения порядка величины.
    let dir = std::env::temp_dir().join("surv-565-png");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("f.png");
    let mut png_t = Vec::with_capacity(n.min(20));
    for _ in 0..n.min(20) {
        let t = Instant::now();
        f.save_png(&path).unwrap();
        png_t.push(t.elapsed().as_secs_f64() * 1e3);
    }

    for (name, mut v) in [
        ("упаковка в окно RGB565", pack),
        ("копия RGB8 наружу", copy),
        ("PNG в файл", png_t),
    ] {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "{name:24} p50 {:7.2} | p99 {:7.2} мс",
            pct(&v, 0.5),
            pct(&v, 0.99)
        );
    }
    println!("кадр {w}x{h}, шаг окна {stride}, элементов {need} ({:.1} МБ)", (need * 2) as f64 / 1e6);
}
