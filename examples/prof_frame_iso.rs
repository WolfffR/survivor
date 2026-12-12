// Честный замер: ОДИН путь на процесс. В перемежающем тесте буфер ARGB на
// 9.5 МБ выбивает кэш, и RGB565 выглядит медленнее, чем он есть на телефоне.
// Аргумент: "argb" или "565".
use std::ffi::CString;
use std::time::Instant;

use survivor::ffi::{survivor_draw_argb, survivor_draw_rgb565, survivor_rgb565_len};
use survivor::ffi_open;

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p / 100.0).round() as usize]
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "565".into());
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let (w, h) = (1080u32, 2207u32);
    let stride = 1080u32;

    if mode == "argb" {
        let mut buf = vec![0i32; (w * h) as usize];
        for t in 1..=40 {
            let c = unsafe { survivor_draw_argb(buf.as_mut_ptr(), buf.len() as u32, t, w, h) };
            assert_eq!(c, 0);
        }
        let mut v = Vec::new();
        for t in 41..=300u32 {
            let t0 = Instant::now();
            let c = unsafe { survivor_draw_argb(buf.as_mut_ptr(), buf.len() as u32, t, w, h) };
            assert_eq!(c, 0);
            v.push(t0.elapsed().as_secs_f64() * 1e3);
        }
        println!("ARGB_8888 (было):   p50 {:6.3} | p99 {:6.3} мс", pct(v.clone(), 50.0), pct(v, 99.0));
    } else {
        let need = survivor_rgb565_len(w, h, stride) as usize;
        let mut buf = vec![0u16; need];
        for t in 1..=40 {
            let c = unsafe {
                survivor_draw_rgb565(buf.as_mut_ptr(), buf.len() as u32, t, w, h, stride)
            };
            assert_eq!(c, 0);
        }
        let mut v = Vec::new();
        for t in 41..=300u32 {
            let t0 = Instant::now();
            let c = unsafe {
                survivor_draw_rgb565(buf.as_mut_ptr(), buf.len() as u32, t, w, h, stride)
            };
            assert_eq!(c, 0);
            v.push(t0.elapsed().as_secs_f64() * 1e3);
        }
        println!("RGB565 прямо (стало): p50 {:6.3} | p99 {:6.3} мс", pct(v.clone(), 50.0), pct(v, 99.0));
    }
}
