// Потенциал: растеризовать СРАЗУ в RGB565, без промежуточного RGB8 и без
// конверсии 2.4 млн пикселей. Это проверка гипотезы, а не готовый рендер:
// рисуем только фон, сетку и N дисков — то же, что делает draw_into.
use std::time::Instant;

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p / 100.0).round() as usize]
}

#[inline]
fn c565(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
}

fn hline565(buf: &mut [u16], stride: usize, w: usize, y: i32, x0: i32, x1: i32, c: u16) {
    if y < 0 || x1 < x0 {
        return;
    }
    let y = y as usize;
    if y >= buf.len() / stride {
        return;
    }
    let lo = x0.max(0) as usize;
    let hi = (x1 as usize).min(w - 1);
    if hi < lo {
        return;
    }
    let base = y * stride;
    buf[base + lo..=base + hi].fill(c);
}

fn disc565(buf: &mut [u16], stride: usize, w: usize, h: usize, cx: i32, cy: i32, r: i32, c: u16) {
    let r2 = r * r;
    for dy in -r..=r {
        let y = cy + dy;
        if y < 0 || y >= h as i32 {
            continue;
        }
        let rem = r2 - dy * dy;
        if rem < 0 {
            continue;
        }
        let dx = (rem as f64).sqrt() as i32;
        hline565(buf, stride, w, y, cx - dx, cx + dx, c);
    }
}

fn main() {
    let (w, h) = (1080usize, 2207usize);
    let stride = 1088usize;
    let mut buf = vec![0u16; stride * h];
    let bg = c565(12, 12, 16);
    let grid_c = c565(92, 96, 118);
    let enemy_c = c565(230, 80, 70);
    let hero_c = c565(80, 200, 255);

    // 128 врагов по кругу в кадре + герой в центре.
    let mut pts = Vec::new();
    for i in 0..128u32 {
        let a = i as f64 * 0.618 * 6.283;
        let r = 200.0 + (i % 40) as f64 * 9.0;
        let x = (w as f64 / 2.0 + r * a.cos()) as i32;
        let y = (h as f64 / 2.0 + r * a.sin()) as i32;
        pts.push((x, y));
    }

    let mut t = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        // 1. фон: заливка с шагом строки (хвост строки не трогаем).
        for y in 0..h {
            buf[y * stride..y * stride + w].fill(bg);
        }
        // 2. сетка: 8 линий по вертикали и по горизонтали (как в контенте).
        for i in 0..9 {
            let x = (w / 8 * i).min(w - 1);
            for y in 0..h {
                buf[y * stride + x] = grid_c;
            }
            let y = (h / 8 * i).min(h - 1);
            buf[y * stride..y * stride + w].fill(grid_c);
        }
        // 3. объекты.
        for (x, y) in &pts {
            disc565(&mut buf, stride, w, h, *x, *y, 14, enemy_c);
        }
        disc565(&mut buf, stride, w, h, w as i32 / 2, h as i32 / 2, 16, hero_c);
        std::hint::black_box(&buf);
        t.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    let a = pct(t, 50.0);
    println!("прямая растеризация в RGB565 (фон+сетка+129 дисков): p50 {a:.3} мс");
    println!("для сравнения, текущий путь телефона:                  3.33 мс");
    println!("отношение: {:.1}x", 3.33 / a);
}
