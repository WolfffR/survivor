// Где ещё осталась работа в кадре RGB565: разбор draw_rgb565 по частям.
use std::ffi::CString;
use std::time::Instant;

use survivor::ffi::{survivor_draw_rgb565, survivor_rgb565_len};
use survivor::ffi_open;
use survivor::{load_dir, Battle, Camera, Frame};
use std::path::Path;

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p / 100.0).round() as usize]
}

fn main() {
    let (w, h) = (1080u32, 2207u32);
    let stride = 1088u32;
    let need = survivor_rgb565_len(w, h, stride) as usize;

    let content = load_dir(Path::new("android/app/src/main/assets/content")).unwrap();
    let mut b = Battle::new(content).unwrap();
    // довести до ~120 живых
    let mut n = 0;
    while b.living_count() < 100 && n < 4000 {
        b.step_once().unwrap();
        n += 1;
    }
    println!("состояние: тик {} живых {}", b.tick(), b.living_count());

    let cam = Camera::new(b.hero_pos().0, b.hero_pos().1, b.camera_zoom());
    let mut f = Frame::new(w, h);
    let mut buf = vec![0u16; need];

    // 1. Только фон + сетка + объекты, без аллокаций списков.
    let mut t = Vec::new();
    for _ in 0..100 {
        let t0 = Instant::now();
        f.draw_into_rgb565(&b, w, h, cam, stride, &mut buf, None);
        std::hint::black_box(&buf);
        t.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    println!("draw_into_rgb565:            p50 {:5.3} мс", pct(t.clone(), 50.0));

    // 2. Стоимость списков, которые он зовёт внутри.
    let mut t2 = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        let v = b.enemies_xy();
        std::hint::black_box(&v);
        t2.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    println!("  enemies_xy() внутри:       p50 {:5.1} мкс ({} живых)", pct(t2.clone(), 50.0), b.living_count());

    let mut t3 = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        let v = b.projectiles_xy();
        std::hint::black_box(&v);
        t3.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    println!("  projectiles_xy() внутри:   p50 {:5.1} мкс", pct(t3.clone(), 50.0));

    let mut t4 = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        let v = b.shots_xy();
        std::hint::black_box(&v);
        t4.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    println!("  shots_xy() внутри:         p50 {:5.1} мкс", pct(t4.clone(), 50.0));

    // 3. Живой тик того же боя (run внутри draw).
    let mut t5 = Vec::new();
    for _ in 0..100 {
        let t0 = Instant::now();
        b.step_once().unwrap();
        t5.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    println!("СИМУЛЯЦИЯ шаг:               p50 {:5.3} мс ({} живых)", pct(t5.clone(), 50.0), b.living_count());

    // 4. Путь телефона целиком.
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let mut t6 = Vec::new();
    for tick in 1..=120u32 {
        let t0 = Instant::now();
        let c = unsafe { survivor_draw_rgb565(buf.as_mut_ptr(), buf.len() as u32, tick, w, h, stride) };
        assert_eq!(c, 0);
        t6.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    let p50 = pct(t6.clone(), 50.0);
    println!("survivor_draw_rgb565 (телефон): p50 {p50:5.3} | p99 {:5.3} мс", pct(t6, 99.0));
    println!("  из них бюджет 16.7 мс: {:.1}%", p50 / 16.7 * 100.0);
}
