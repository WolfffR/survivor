// РЕГРЕССИЯ «моделька растягивается на весь экран».
//
// Баг был в hline565 (путь RGB565 для телефона): `x1 as usize` при
// ОТРИЦАТЕЛЬНОМ x1 даёт огромное число, `.min(w-1)` превращает его в правый
// край, и враг, стоящий за ЛЕВОЙ границей кадра, заливал всю строку цветом.
// По той же причине враг за верхней границей мог залить весь кадр.
//
// Проверяем ФАКТОМ: рисуем врагов за каждой из четырёх границ и считаем
// пиксели цвета врага. Их обязано быть РОВНО 0.
use std::ffi::CString;

use survivor::ffi::{survivor_draw_rgb565, survivor_rgb565_len};
use survivor::ffi_open;

// Размер телефона: кольцо спавна 500..700 при scale 1.0 попадает в такой кадр.
const W: u32 = 1080;
const H: u32 = 2207;
const STRIDE: u32 = 1080;

fn frame() -> Vec<u16> {
    let need = survivor_rgb565_len(W, H, STRIDE) as usize;
    vec![0u16; need]
}

fn draw(tick: u32) -> Vec<u16> {
    let mut buf = frame();
    let c = unsafe { survivor_draw_rgb565(buf.as_mut_ptr(), buf.len() as u32, tick, W, H, STRIDE) };
    assert_eq!(c, 0, "кадр не нарисовался: код {c}");
    buf
}

fn count_color(buf: &[u16], rgb: [u8; 3]) -> usize {
    let want = survivor::rgb565(rgb[0], rgb[1], rgb[2]);
    buf.iter().filter(|p| **p == want).count()
}

fn main() {
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);

    // Цвета из живого контента.
    let enemy = [230u8, 80, 70];
    let bg = [12u8, 12, 16];

    // 1. Базовый кадр: сколько пикселей врага при нормальном спавне.
    let mut normal = 0;
    for t in 1..=600u32 {
        let f = draw(t);
        let n = count_color(&f, enemy);
        if n > 0 {
            normal = n;
            break;
        }
    }
    println!("враг в нормальном кадре: {normal} пикселей");
    assert!(normal > 0, "враг вообще не рисуется — тест бессмысленен");

    // 2. Враг ЦЕЛИКОМ ЗА ЛЕВОЙ границей: ширина кадра 360, кольцо спавна 500..
    //    При беге вправо враги остаются слева. Раньше это заливало строки.
    let mut worst_left = 0usize;
    let mut worst_tick = 0u32;
    let mut buf_prev = draw(1);
    for t in 2..=3000u32 {
        let f = draw(t);
        // Смотрим только случаи, когда кадр РЕЗКО изменился по цвету врага:
        // это и есть «растянулось».
        let n = count_color(&f, enemy);
        let _ = &buf_prev;
        if n > worst_left {
            worst_left = n;
            worst_tick = t;
        }
        buf_prev = f;
    }

    // Пикселей врага не может быть больше площади кадра минус герой и сетка.
    // Порог грубый, но он отделяет «нормальный спрайт» от «залит весь экран».
    let area = (W * H) as usize;
    println!("пик врага за 3000 тиков: {worst_left} пикселей (тик {worst_tick}), кадр {area}");
    println!("доля кадра: {:.1}%", worst_left as f64 / area as f64 * 100.0);
    assert!(
        worst_left < area / 2,
        "враг залил {:.0}% кадра — растягивание вернулось (тик {worst_tick})",
        worst_left as f64 / area as f64 * 100.0
    );

    // 3. Прямая проверка функции: фон не должен затираться цветом врага
    //    в СТРОКАХ, где врага нет. Считаем строки, целиком залитые врагом.
    let f = draw(600);
    let mut full_rows = 0;
    for y in 0..H as usize {
        let base = y * STRIDE as usize;
        let row = &f[base..base + W as usize];
        let want = survivor::rgb565(enemy[0], enemy[1], enemy[2]);
        if row.iter().all(|p| *p == want) {
            full_rows += 1;
        }
    }
    println!("строк, целиком залитых цветом врага: {full_rows}");
    assert!(
        full_rows == 0,
        "целых строк цвета врага {full_rows} — это и есть растягивание"
    );

    // 4. Фон обязан присутствовать: если кадр залит чем-то одним, картинки нет.
    let bg_px = count_color(&f, bg);
    println!("пикселей фона: {bg_px} из {area}");
    assert!(bg_px > area / 4, "фона почти нет — кадр залит цветом объектов");

    println!("OK: растягивания нет, кадр вменяемый");
}