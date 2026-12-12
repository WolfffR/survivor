// ФИЗИЧЕСКИЙ ПРЕДЕЛ кадра: сколько стоит просто ЗАПИСАТЬ кадр в память,
// без всякой логики. Это нижняя граница для любого рендера: нельзя нарисовать
// кадр дешевле, чем записать его байты.
use std::time::Instant;

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p / 100.0).round() as usize]
}

fn main() {
    let (w, h) = (1080u32, 2207u32);
    let n = (w * h) as usize;

    // 1. ARGB: залить одним u32-значением (та же работа, что даёт memset).
    let mut argb = vec![0u32; n];
    let mut t = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        argb.fill(0xFF0C0C10);
        std::hint::black_box(&argb);
        t.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    let a = pct(t, 50.0);
    println!(
        "ЗАЛИВКА ARGB  {:.1} МБ: p50 {:.3} мс  ({:.1} ГБ/с)",
        n as f64 * 4.0 / 1e6,
        a,
        n as f64 * 4.0 / 1e9 / (a / 1e3)
    );

    // 2. RGB565: то же в u16.
    let mut p565 = vec![0u16; (w * 1088) as usize];
    let mut t = Vec::new();
    for _ in 0..200 {
        let t0 = Instant::now();
        p565.fill(0x18C2);
        std::hint::black_box(&p565);
        t.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    let b = pct(t, 50.0);
    println!(
        "ЗАЛИВКА RGB565 {:.1} МБ: p50 {:.3} мс  ({:.1} ГБ/с)",
        p565.len() as f64 * 2.0 / 1e6,
        b,
        p565.len() as f64 * 2.0 / 1e9 / (b / 1e3)
    );

    // 3. Копия ARGB (столько стоит отдать кадр в Bitmap).
    let mut dst = vec![0u32; n];
    let mut t = Vec::new();
    for _ in 0..100 {
        let t0 = Instant::now();
        dst.copy_from_slice(&argb);
        t.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    let c = pct(t, 50.0);
    println!(
        "КОПИЯ ARGB    {:.1} МБ: p50 {:.3} мс  ({:.1} ГБ/с)",
        n as f64 * 4.0 / 1e6,
        c,
        n as f64 * 4.0 / 1e9 / (c / 1e3)
    );

    println!();
    println!("Предел для пути ARGB (заливка + копия в Bitmap): {:.2} мс", a + c);
    println!("Предел для пути RGB565 (заливка + вывод в окно):  {:.2} мс", b);
    println!("Бюджет кадра при 60 Гц: 16.7 мс");
    println!();
    println!("Вывод: 10x от 3.33 мс значит цель 0.33 мс.");
    println!("Заливка одного ARGB-кадра уже стоит {a:.2} мс — цель НИЖЕ физического предела.");
}
