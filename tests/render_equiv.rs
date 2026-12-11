// Эквивалентность быстрой заливки диска эталонной формуле — пиксель в пиксель.
//
// Быстрый disc рисует построчно: для каждого dy находит максимальный dx по
// условию dx²+dy²<=r² и заливает отрезок. Эталон перебирает каждый пиксель
// квадрата и проверяет то же условие. Расхождение хотя бы на пиксель — падение.

use survivor::{Frame, BG, ENEMY_COLOR, HERO_COLOR};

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

// --- Переиспользование буфера кадра ---
//
// Кадровый цикл держит один буфер, а не выделяет 7.4 МБ на кадр. Это меняет
// поведение: второй кадр рисуется ПОВЕРХ первого, и если фон не залит заново,
// на месте умершего врага останется его цвет. Тест сверяет такое рисование
// с честным новым кадром пиксель в пиксель — расхождение на пиксель роняет его.

use survivor::{load_dir, Battle, Camera};

/// Бой с одним врагом и героем без скорости — картинка полностью предсказуема.
fn battle_one_enemy(dir: &std::path::Path) -> Battle {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":100000,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let mut b = Battle::new(load_dir(dir).unwrap()).unwrap();
    b.run(1, None).unwrap();
    b
}

#[test]
fn reused_buffer_matches_a_fresh_frame_pixel_for_pixel() {
    let dir = std::env::temp_dir().join("surv-reuse-equiv");
    let battle = battle_one_enemy(&dir);
    let (w, h) = (200u32, 120u32);
    let scale = 0.001;
    let cam0 = Camera::new(0, 0, scale);

    // Первый кадр: враг на 80000. Второй: «мир уехал», враг на 95000, и камера
    // сдвинулась на 10000. Рисуем второй кадр в ТОТ ЖЕ буфер.
    let cam1 = Camera::new(10_000, 0, scale);

    let mut reused = Frame::new(w, h);
    reused.draw_into(&battle, w, h, cam0, None);
    let first = Frame::render(&battle, w, h, cam0);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            assert_eq!(reused.pixel(x, y), first.pixel(x, y), "первый кадр в готовом буфере ({x},{y})");
        }
    }

    // Грязный буфер: закрашиваем ВЕСЬ кадр белым. Если draw_into не заливает фон
    // заново, белое останется в кадре — тест обязан это поймать.
    for px in reused.pixels.chunks_exact_mut(3) {
        px.copy_from_slice(&[255, 255, 255]);
    }

    reused.draw_into(&battle, w, h, cam1, None);
    let second = Frame::render(&battle, w, h, cam1);
    let mut diff = 0;
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if reused.pixel(x, y) != second.pixel(x, y) {
                diff += 1;
            }
        }
    }
    assert_eq!(diff, 0, "переиспользованный кадр отличается от нового в {diff} точках");

    // Старое место врага (80000 при прежней камере) теперь обязано быть фоном:
    // оно попадает в кадр второй камеры, но врага там больше нет.
    let (ox, oy) = second.project(90_000, 0, cam1);
    assert_eq!(reused.pixel(ox, oy), BG, "на месте ушедшего врага остался след");
    let (nx, ny) = second.project(85_000, 0, cam1);
    assert_eq!(reused.pixel(nx, ny), ENEMY_COLOR, "враг нарисован по новой позиции");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reuse_with_other_size_reallocates_and_still_draws() {
    let dir = std::env::temp_dir().join("surv-reuse-size");
    let battle = battle_one_enemy(&dir);
    let cam = Camera::new(0, 0, 0.001);

    let mut frame = Frame::new(80, 40);
    frame.draw_into(&battle, 80, 40, cam, None);

    // Другая геометрия — буфер пересоздаётся, старые пиксели не «переезжают».
    frame.draw_into(&battle, 200, 120, cam, None);
    assert_eq!((frame.width, frame.height), (200, 120), "геометрия кадра сменилась");
    assert_eq!(frame.pixels.len(), 200 * 120 * 3, "буфер ровно под новую геометрию");

    let fresh = Frame::render(&battle, 200, 120, cam);
    for y in 0..120i32 {
        for x in 0..200i32 {
            assert_eq!(frame.pixel(x, y), fresh.pixel(x, y), "кадр после смены размера ({x},{y})");
        }
    }
    assert_eq!(frame.pixel(100, 60), HERO_COLOR, "герой в центре после смены размера");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reuse_clears_the_whole_frame_to_background() {
    // После reuse в буфере не должно остаться ничего от прошлого кадра:
    // все пиксели равны BG (в том числе в середине и в последней строке).
    let (w, h) = (37u32, 29u32);
    let mut frame = Frame::new(w, h);
    frame.disc(18, 14, 8, ENEMY_COLOR);
    frame.disc(2, 2, 3, [255, 0, 0]);

    frame.reuse(w, h);

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            assert_eq!(frame.pixel(x, y), BG, "после reuse в ({x},{y}) остался старый цвет");
        }
    }
}

#[test]
fn reuse_with_a_different_size_rebuilds_the_buffer() {
    let mut frame = Frame::new(10, 10);
    frame.disc(5, 5, 3, ENEMY_COLOR);
    frame.reuse(20, 15);
    assert_eq!(frame.width, 20);
    assert_eq!(frame.height, 15);
    assert_eq!(frame.pixels.len(), 20 * 15 * 3);
    for y in 0..15i32 {
        for x in 0..20i32 {
            assert_eq!(frame.pixel(x, y), BG, "новый размер должен быть чистым фоном");
        }
    }
}
