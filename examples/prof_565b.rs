// Сравнение двух реализаций упаковки: пиксель в пиксель и парами в u32.
use std::time::Instant;

#[inline]
fn to565(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
}

fn pack_pairs(px: &[u8], out: &mut [u16], w: usize, h: usize, stride: usize) {
    for y in 0..h {
        let src = &px[y * w * 3..(y + 1) * w * 3];
        let base = y * stride;
        let mut x = 0;
        while x + 1 < w {
            let a = to565(src[x * 3], src[x * 3 + 1], src[x * 3 + 2]) as u32;
            let b = to565(src[x * 3 + 3], src[x * 3 + 4], src[x * 3 + 5]) as u32;
            let pair = a | (b << 16);
            out[base + x] = pair as u16;
            out[base + x + 1] = (pair >> 16) as u16;
            x += 2;
        }
        if x < w {
            out[base + x] = to565(src[x * 3], src[x * 3 + 1], src[x * 3 + 2]);
        }
    }
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(200);
    let (w, h) = (1080usize, 2400usize);
    let stride = w + 8;
    let mut f = survivor::Frame::new(w as u32, h as u32);
    for (i, p) in f.pixels.iter_mut().enumerate() {
        *p = (i % 251) as u8;
    }
    let need = survivor::Frame::rgb565_len(w as u32, h as u32, stride as u32);
    let mut a = vec![0u16; need];
    let mut b = vec![0u16; need];

    let mut ta = Vec::new();
    let mut tb = Vec::new();
    for _ in 0..n {
        let t = Instant::now();
        f.pack_rgb565(&mut a, stride as u32).unwrap();
        ta.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        pack_pairs(&f.pixels, &mut b, w, h, stride);
        tb.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ta.sort_by(|x, y| x.partial_cmp(y).unwrap());
    tb.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let md = |v: &Vec<f64>| v[v.len() / 2];
    println!("пары совпали: {}", a == b);
    println!("пиксель в пиксель p50 {:6.2} мс", md(&ta));
    println!("парами в u32      p50 {:6.2} мс", md(&tb));
    println!("отношение {:.2}x", md(&ta) / md(&tb));
}
