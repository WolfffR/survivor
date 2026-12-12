// Замер ТОГО пути, которым идёт телефон: draw_argb (RGB8 -> ARGB в массив Java).
// Раньше мерили draw_into и упаковку порознь; здесь — одна цифра на кадр,
// включая конверсию 2.4 млн пикселей, потому что именно она в цикле на экране.
use std::ffi::CString;
use std::time::Instant;

use survivor::ffi::survivor_draw_argb;
use survivor::{ffi_open, ffi_render_rgb};

fn draw_argb(out: &mut [i32], tick: u32, w: u32, h: u32) -> i32 {
    unsafe { survivor_draw_argb(out.as_mut_ptr(), out.len() as u32, tick, w, h) }
}

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let i = ((v.len() as f64 - 1.0) * p / 100.0).round() as usize;
    v[i]
}

fn main() {
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let (w, h) = (1080u32, 2207u32);
    let n = (w * h) as usize;
    let mut out = vec![0i32; n];
    let mut rgb = vec![0u8; n * 3];

    // прогрев
    for t in 1..=20 {
        let _ = draw_argb(&mut out, t, w, h);
    }
    let mut a = Vec::new();
    let mut b = Vec::new();
    for t in 21..=140u32 {
        let t0 = Instant::now();
        let code = draw_argb(&mut out, t, w, h);
        assert_eq!(code, 0);
        let dt = t0.elapsed().as_secs_f64() * 1000.0;
        a.push(dt);

        let t1 = Instant::now();
        let c2 = ffi_render_rgb(&mut rgb, t, w, h);
        assert_eq!(c2, 0);
        b.push(t1.elapsed().as_secs_f64() * 1000.0);
    }
    let a50 = pct(a.clone(), 50.0);
    let a99 = pct(a, 99.0);
    let b50 = pct(b.clone(), 50.0);
    let b99 = pct(b, 99.0);
    println!("draw_argb 1080x2207 (путь телефона)  p50 {a50:6.2} | p99 {a99:6.2} мс");
    println!("render_rgb (без конверсии в ARGB)    p50 {b50:6.2} | p99 {b99:6.2} мс");
    println!(
        "конверсия RGB8->ARGB: {:6.2} мс на кадр = {:.2} нс/пиксель",
        a50 - b50,
        (a50 - b50) * 1e6 / n as f64
    );
    println!("бюджет 16.7 мс: draw_argb занимает {:.1}%", a50 / 16.7 * 100.0);
    println!(
        "кадр {w}x{h} = {:.1} МБ ARGB против {:.1} МБ RGB8",
        n as f64 * 4.0 / 1e6,
        n as f64 * 3.0 / 1e6
    );
}
