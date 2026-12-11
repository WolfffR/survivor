// Кадровый цикл: новый буфер кадра на каждый кадр против переиспользования одного.
use std::fs;
use std::time::Instant;
use survivor::{load_dir, Battle, Camera, Frame};

fn pct(s: &[f64], p: f64) -> f64 {
    s[((s.len() as f64 - 1.0) * p).round() as usize]
}

fn main() {
    let (w, h) = (1080u32, 2400u32);
    let dir = std::env::temp_dir().join("surv-reuse");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let waves: Vec<String> = (0..2)
        .map(|i| format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#, at = i + 1))
        .collect();
    fs::write(
        dir.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":20000}},
                "enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,
            waves.join(",")
        ),
    )
    .unwrap();

    let content = load_dir(&dir).unwrap();
    let mut b = Battle::new(content).unwrap();
    b.run(2, None).unwrap();
    let (hx, hy) = b.hero_pos();
    let cam = Camera::new(hx, hy, 0.0008);
    let n = 120;

    // A: Frame::render — выделяет и заливает буфер заново каждый кадр.
    let mut fresh = Vec::new();
    for _ in 0..n {
        let t = Instant::now();
        let f = Frame::render(&b, w, h, cam);
        std::hint::black_box(&f);
        fresh.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // B: один буфер на весь цикл, draw_into заливает фон и рисует поверх.
    let mut frame = Frame::new(w, h);
    let mut reused = Vec::new();
    for _ in 0..n {
        let t = Instant::now();
        frame.draw_into(&b, w, h, cam, None);
        std::hint::black_box(&frame);
        reused.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    fresh.sort_by(|a, b| a.partial_cmp(b).unwrap());
    reused.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("кадров на {}x{}, врагов {}:", w, h, b.enemies_xy().len());
    println!("  новый буфер на кадр: p50 {:6.2} | p99 {:6.2} мс", pct(&fresh, 0.5), pct(&fresh, 0.99));
    println!("  переиспользование:   p50 {:6.2} | p99 {:6.2} мс", pct(&reused, 0.5), pct(&reused, 0.99));
    println!("  выигрыш p99: {:.1}x, бюджет 60 Гц = 16.67 мс", pct(&fresh, 0.99) / pct(&reused, 0.99));
    let _ = fs::remove_dir_all(&dir);
}
