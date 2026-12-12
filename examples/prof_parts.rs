// Разбор кадра по частям: где именно уходит время на пути телефона.
// Мерим ОДНО и то же состояние, чтобы цифры складывались, а не путались.
use std::ffi::CString;
use std::time::Instant;

use survivor::ffi::survivor_draw_argb;
use survivor::{ffi_open, load_dir, Battle, Camera, Frame};
use std::path::Path;

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p / 100.0).round() as usize]
}

fn main() {
    let (w, h) = (1080u32, 2207u32);

    // 1. Симуляция: тик на 128 врагах.
    let content = load_dir(Path::new("android/app/src/main/assets/content")).unwrap();
    let mut b = Battle::new(content).unwrap();
    // догнать до 120 врагов
    let mut ticks = 0;
    while b.living_count() < 120 && ticks < 3000 {
        b.step_once().unwrap();
        ticks += 1;
    }
    println!("состояние: тик {} живых {}", b.tick(), b.living_count());
    let mut sim = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        b.step_once().unwrap();
        sim.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    println!(
        "СИМУЛЯЦИЯ тик @{} врагов:  p50 {:7.0} нс  p99 {:7.0} нс",
        b.living_count(),
        pct(sim.clone(), 50.0),
        pct(sim, 99.0)
    );
    // сколько строк журнала набежало
    println!("  строк в self.log: {} (растёт без предела)", b.log.len());

    // 2. Части кадра на ЭТОМ состоянии.
    let cam = Camera::new(b.hero_pos().0, b.hero_pos().1, 1.0);
    let mut f = Frame::new(w, h);
    f.draw_into(&b, w, h, cam, None); // прогрев
    let mut full = Vec::new();
    for _ in 0..100 {
        let t0 = Instant::now();
        f.draw_into(&b, w, h, cam, None);
        full.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    println!("draw_into (весь кадр):          p50 {:6.2} мс", pct(full.clone(), 50.0));

    // только заливка фона
    let mut fill = Vec::new();
    for _ in 0..100 {
        let t0 = Instant::now();
        f.reuse(w, h);
        fill.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    println!("  из них заливка фона:          p50 {:6.2} мс", pct(fill.clone(), 50.0));

    // 3. Путь телефона целиком (draw_argb), на том же состоянии.
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let n = (w * h) as usize;
    let mut px = vec![0i32; n];
    let tick = b.tick();
    let _ = unsafe { survivor_draw_argb(px.as_mut_ptr(), px.len() as u32, tick, w, h) };
    let mut arb = Vec::new();
    for _ in 0..100 {
        let t0 = Instant::now();
        let c = unsafe { survivor_draw_argb(px.as_mut_ptr(), px.len() as u32, tick, w, h) };
        assert_eq!(c, 0);
        arb.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    println!("draw_argb (кадр на телефон):    p50 {:6.2} мс", pct(arb.clone(), 50.0));

    // 4. Только конверсия RGB8->ARGB: тот же объём, чистая арифметика.
    let src = vec![7u8; n * 3];
    let mut conv = Vec::new();
    for _ in 0..100 {
        let t0 = Instant::now();
        unsafe {
            let s = src.as_ptr();
            for i in 0..n {
                let r = *s.add(i * 3) as u32;
                let g = *s.add(i * 3 + 1) as u32;
                let bl = *s.add(i * 3 + 2) as u32;
                *px.as_mut_ptr().add(i) = (0xFF00_0000u32 | (r << 16) | (g << 8) | bl) as i32;
            }
        }
        conv.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    println!("конверсия RGB8->ARGB отдельно:  p50 {:6.2} мс", pct(conv.clone(), 50.0));

    // 5. Сбор списков для рендера (то, что зовётся КАЖДЫЙ кадр и аллоцирует).
    let mut e_xy = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        let v = b.enemies_xy();
        std::hint::black_box(&v);
        e_xy.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    println!("enemies_xy() каждый кадр:       p50 {:6.0} мкс ({} врагов)", pct(e_xy.clone(), 50.0), b.living_count());
    let mut p_xy = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        let v = b.projectiles_xy();
        std::hint::black_box(&v);
        p_xy.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    println!("projectiles_xy() каждый кадр:   p50 {:6.0} мкс", pct(p_xy, 50.0));
    let mut lc = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        std::hint::black_box(b.living_count());
        lc.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    println!("living_count() (обход мира):    p50 {:6.0} мкс", pct(lc, 50.0));
}
