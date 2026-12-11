// Эквивалентность быстрой заливки диска эталонной формуле — пиксель в пиксель.
//
// Быстрый disc рисует построчно: для каждого dy находит максимальный dx по
// условию dx²+dy²<=r² и заливает отрезок. Эталон перебирает каждый пиксель
// квадрата и проверяет то же условие. Расхождение хотя бы на пиксель — падение.

use survivor::{Frame, BG, ENEMY_COLOR};

/// Эталон: закрасить те и только те пиксели, где dx²+dy² <= r², с обрезкой.
fn naive_disc(frame: &mut Frame, cx: i32, cy: i32, radius: i32, color: [u8; 3]) {
    let w = frame.width as i32;
    let h = frame.height as i32;
    let r2 = radius * radius;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= r2 {
                let x = cx + dx;
                let y = cy + dy;
                if x >= 0 && y >= 0 && x < w && y < h {
                    let i = ((y as u32 * frame.width + x as u32) * 3) as usize;
                    frame.pixels[i..i + 3].copy_from_slice(&color);
                }
            }
        }
    }
}

#[test]
fn fast_disc_matches_naive_disc_exactly() {
    let (w, h) = (61u32, 47u32);

    // Радиусы 0..=9 и центры, включая выход за все четыре края и за углы.
    let radii = [0i32, 1, 2, 3, 4, 5, 7, 9];
    let xs = [-6i32, -1, 0, 3, 30, 60, 66];
    let ys = [-5i32, -1, 0, 2, 23, 46, 52];

    let mut cases = 0;
    for &radius in &radii {
        for &cx in &xs {
            for &cy in &ys {
                let mut fast = Frame::new(w, h);
                fast.disc(cx, cy, radius, ENEMY_COLOR);

                let mut naive = Frame::new(w, h);
                naive_disc(&mut naive, cx, cy, radius, ENEMY_COLOR);

                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        assert_eq!(
                            fast.pixel(x, y),
                            naive.pixel(x, y),
                            "расхождение: r={radius} cx={cx} cy={cy} в ({x},{y})"
                        );
                    }
                }
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 8 * 7 * 7, "проверены все сочетания");
}

#[test]
fn disc_does_not_touch_pixels_outside_the_circle() {
    // Диск не должен оставлять следов вне круга: все пиксели вокруг — фон.
    let (w, h) = (41u32, 41u32);
    let mut frame = Frame::new(w, h);
    let (cx, cy, r) = (20i32, 20i32, 6i32);
    frame.disc(cx, cy, r, ENEMY_COLOR);

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let dx = x - cx;
            let dy = y - cy;
            let inside = dx * dx + dy * dy <= r * r;
            let got = frame.pixel(x, y);
            if inside {
                assert_eq!(got, ENEMY_COLOR, "внутри круга ({x},{y}) должен быть цвет");
            } else {
                assert_eq!(got, BG, "снаружи круга ({x},{y}) должен быть фон");
            }
        }
    }
}
