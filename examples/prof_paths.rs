// Сравнение двух путей кадра на телефон: ARGB (текущий) против RGB565.
// RGB565 уже реализован в survivor_draw_rgb565 и вдвое меньше по трафику.
use std::ffi::CString;
use std::time::Instant;

use survivor::ffi::survivor_draw_argb;
use survivor::ffi::{survivor_draw_rgb565, survivor_rgb565_len};
use survivor::ffi_open;

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p / 100.0).round() as usize]
}

fn main() {
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let (w, h) = (1080u32, 2207u32);
    let stride = 1088u32; // выравнивание окна, как в замерах prof_565
    let n = (w * h) as usize;

    let mut argb = vec![0i32; n];
    let need565 = survivor_rgb565_len(w, h, stride) as usize;
    let mut px565 = vec![0u16; need565];
    println!(
        "буферы: ARGB {:.1} МБ | RGB565 {:.1} МБ (в {:.2} раза меньше)",
        n as f64 * 4.0 / 1e6,
        need565 as f64 * 2.0 / 1e6,
        (n * 4) as f64 / (need565 * 2) as f64
    );

    // прогрев
    for t in 1..=20 {
        unsafe { survivor_draw_argb(argb.as_mut_ptr(), argb.len() as u32, t, w, h) };
        unsafe {
            survivor_draw_rgb565(
                px565.as_mut_ptr(),
                px565.len() as u32,
                t,
                w,
                h,
                stride,
            )
        };
    }

    let mut a = Vec::new();
    let mut b = Vec::new();
    for t in 21..=140u32 {
        let t0 = Instant::now();
        let c = unsafe { survivor_draw_argb(argb.as_mut_ptr(), argb.len() as u32, t, w, h) };
        assert_eq!(c, 0);
        a.push(t0.elapsed().as_secs_f64() * 1e3);

        let t1 = Instant::now();
        let c2 = unsafe {
            survivor_draw_rgb565(px565.as_mut_ptr(), px565.len() as u32, t, w, h, stride)
        };
        assert_eq!(c2, 0);
        b.push(t1.elapsed().as_secs_f64() * 1e3);
    }
    let a50 = pct(a.clone(), 50.0);
    let b50 = pct(b.clone(), 50.0);
    println!("ARGB   (draw_argb):  p50 {a50:6.2} | p99 {:6.2} мс", pct(a, 99.0));
    println!("RGB565 (draw_rgb565):p50 {b50:6.2} | p99 {:6.2} мс", pct(b, 99.0));
    println!("выигрыш RGB565: {:.2}x ({:.2} мс на кадр)", a50 / b50, a50 - b50);
    println!("при 60 Гц RGB565 тратит {:.1}% бюджета кадра", b50 / 16.7 * 100.0);
}
