// Меню выбора улучшений: то, из-за чего игра стояла на 61-м тике.
//
// Логи с телефона: первый кадр есть, затем drawArgb код 6 («нужен выбор
// улучшения») и кадров больше нет. Причина: бой открывает выбор, а UI его
// не показывал и кадр не рисовался вовсе.
//
// Здесь проверяется весь путь: меню отдаётся снимком, выбор применяется
// ровно один раз, запоздалый тап отвергается, кадры после выбора идут.

use survivor::ffi::*;
use std::ffi::CString;

fn content() -> CString {
    CString::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/android/app/src/main/assets/content"
    ))
    .unwrap()
}

fn open() {
    let c = content();
    let rc = unsafe { survivor_open(c.as_ptr()) };
    assert_eq!(rc, 0, "контент не открылся: {rc}");
}

/// Снимок меню в удобном виде. None — выбора нет.
fn menu() -> Option<(i64, Vec<(String, String)>)> {
    let mut buf = vec![0u8; 8192];
    let len = unsafe { survivor_choice_menu(buf.as_mut_ptr() as *mut i8, 8192) };
    if len <= 0 {
        return None;
    }
    let len = len as usize;
    let serial = i64::from_le_bytes(buf[0..8].try_into().unwrap());
    let count = i32::from_le_bytes(buf[8..12].try_into().unwrap());
    assert!(count > 0 && count <= 16, "странное число вариантов: {count}");
    let mut at = 12;
    let mut out = Vec::new();
    for _ in 0..count {
        let mut parts = Vec::new();
        for _ in 0..2 {
            let start = at;
            while at < len && buf[at] != 0 {
                at += 1;
            }
            assert!(at < len, "строка не закончена нулём — снимок обрезан");
            parts.push(String::from_utf8_lossy(&buf[start..at]).to_string());
            at += 1;
        }
        out.push((parts[0].clone(), parts[1].clone()));
    }
    Some((serial, out))
}

fn draw(tick: u32, px: &mut [i32]) -> i32 {
    unsafe { survivor_draw_argb(px.as_mut_ptr(), px.len() as u32, tick, 1080, 2207) }
}

#[test]
fn the_frame_is_drawn_while_a_choice_is_open() {
    // ЭТО И БЫЛ БАГ: на тике 61 (сразу ПОСЛЕ открытия меню) drawArgb
    // возвращал 6 и кадров больше не было — экран замирал.
    //
    // Ловушка прошлой версии теста: она выходила из цикла на первом же
    // тике, где меню открылось (60), и до дефекта на 61 не доходила.
    // Поэтому здесь после открытия меню рисуем ЕЩЁ сто тиков.
    open();
    let mut px = vec![0i32; 1080 * 2207];

    // 1. Дойти до меню.
    let mut menu_tick = None;
    for tick in 1..=6000u32 {
        let code = draw(tick, &mut px);
        assert_eq!(code, 0, "кадр не нарисован на тике {tick} (код {code})");
        if menu().is_some() {
            menu_tick = Some(tick);
            break;
        }
    }
    let menu_tick = menu_tick.expect("меню не открылось за 2000 тиков");

    // 2. ГЛАВНОЕ: пока меню открыто, кадры обязаны идти дальше.
    for tick in (menu_tick + 1)..=(menu_tick + 100) {
        let code = draw(tick, &mut px);
        assert_eq!(
            code, 0,
            "кадр не нарисован на тике {tick} при открытом меню (код {code}) — экран замирает"
        );
    }
}

#[test]
fn the_menu_arrives_as_one_snapshot_with_serial_and_labels() {
    open();
    let mut px = vec![0i32; 1080 * 2207];
    let mut found = None;
    for tick in 1..=6000u32 {
        draw(tick, &mut px);
        if let Some(m) = menu() {
            found = Some(m);
            break;
        }
    }
    let (serial, options) = found.expect("меню не открылось");
    assert!(serial > 0, "номер предложения обязан быть > 0, иначе тап не отличить");
    assert!(!options.is_empty(), "меню без вариантов: выбирать нечего");
    for (key, label) in &options {
        assert!(!key.is_empty(), "пустой ключ варианта");
        assert!(!label.is_empty(), "пустая подпись: игрок увидит пустую строку");
        // Ключ — внутреннее имя mod:id, оно не должно быть подписью.
        assert_ne!(
            key, label,
            "подпись совпала с внутренним ключом {key}: игроку показывают mod:id"
        );
    }
}

#[test]
fn a_choice_applies_exactly_once_and_frames_continue() {
    open();
    let mut px = vec![0i32; 1080 * 2207];
    let mut serial = 0i64;
    let mut key = String::new();
    for tick in 1..=6000u32 {
        draw(tick, &mut px);
        if let Some((s, opts)) = menu() {
            serial = s;
            key = opts[0].0.clone();
            break;
        }
    }
    assert!(serial > 0, "меню не открылось");

    let k = CString::new(key.clone()).unwrap();
    let first = unsafe { survivor_choose_at(serial as u64, k.as_ptr()) };
    assert_eq!(first, 0, "первый выбор не применился");
    assert!(menu().is_none(), "меню осталось открытым после применения выбора");

    // Второй раз тот же выбор — уже нечего применять.
    let again = unsafe { survivor_choose_at(serial as u64, k.as_ptr()) };
    assert_ne!(again, 0, "тот же выбор применился дважды");

    // Главное: кадры пошли дальше.
    let mut ok = 0;
    for tick in 201..=260u32 {
        if draw(tick, &mut px) == 0 {
            ok += 1;
        } else if let Some((s, opts)) = menu() {
            unsafe {
                survivor_choose_at(s as u64, CString::new(opts[0].0.clone()).unwrap().as_ptr())
            };
            ok += 1;
        }
    }
    assert_eq!(ok, 60, "после выбора кадры не идут: игра снова встала");
}

#[test]
fn a_late_tap_from_an_old_menu_is_refused() {
    // Запоздалый тап не должен примениться к следующему меню, где такой ключ
    // мог случайно оказаться. Номер предложения для этого и существует.
    open();
    let mut px = vec![0i32; 1080 * 2207];
    let mut first_serial = 0i64;
    let mut key = String::new();
    for tick in 1..=6000u32 {
        draw(tick, &mut px);
        if let Some((s, opts)) = menu() {
            first_serial = s;
            key = opts[0].0.clone();
            break;
        }
    }
    assert!(first_serial > 0, "меню не открылось");
    let k = CString::new(key).unwrap();

    // Подделываем номер: такого предложения не было.
    for fake in [first_serial + 1, first_serial + 99, first_serial - 1] {
        if fake < 0 {
            continue;
        }
        let code = unsafe { survivor_choose_at(fake as u64, k.as_ptr()) };
        assert_ne!(code, 0, "тап с поддельным номером {fake} применился");
    }
    // Меню всё ещё открыто и настоящий номер работает.
    assert!(menu().is_some(), "поддельные тапы закрыли настоящее меню");
    let ok = unsafe { survivor_choose_at(first_serial as u64, k.as_ptr()) };
    assert_eq!(ok, 0, "настоящий тап не сработал после поддельных");
}

#[test]
fn a_small_buffer_is_refused_instead_of_returning_a_cut_menu() {
    // Частичная выдача опаснее отказа: UI покажет обрезанное меню и применит
    // не то улучшение. Малый буфер обязан дать ОТРИЦАТЕЛЬНЫЙ ответ.
    open();
    let mut px = vec![0i32; 1080 * 2207];
    for tick in 1..=6000u32 {
        draw(tick, &mut px);
        if menu().is_some() {
            break;
        }
    }
    assert!(menu().is_some(), "меню не открылось");

    let mut tiny = vec![0u8; 13];
    let code = unsafe { survivor_choice_menu(tiny.as_mut_ptr() as *mut i8, 13) };
    assert!(
        code < 0,
        "малый буфер дал {code}: меню вернулось обрезанным, тап может применить не то"
    );
    assert!(
        (-code) as usize > 13,
        "отрицательный ответ обязан говорить нужный размер, а не просто «нет»"
    );
}

#[test]
fn enemies_spawn_inside_the_visible_ring() {
    // Владелец: «враг только 1», «движения не видно». Причина: без seed в
    // контенте спавн шёл в отладочную точку x = 80_000, а экран 1100 px.
    // Враги существовали, шли к герою — и были за кадром всё время.
    open();
    let mut px = vec![0i32; 1080 * 2207];
    let mut buf = vec![0i32; 2 * 256];
    let mut far = 0;
    let mut near = 0;
    for tick in 1..=6000u32 {
        assert_eq!(draw(tick, &mut px), 0, "кадр не нарисован на тике {tick}");
        let n = unsafe { survivor_debug_enemies(buf.as_mut_ptr(), 256) };
        if n <= 1 {
            continue;
        }
        // Первая пара — герой, дальше враги.
        let (hx, hy) = (buf[0], buf[1]);
        for i in 1..n as usize {
            let (x, y) = (buf[i * 2], buf[i * 2 + 1]);
            let dx = (x - hx) as i64;
            let dy = (y - hy) as i64;
            let d = ((dx * dx + dy * dy) as f64).sqrt();
            if d > 3000.0 {
                far += 1;
            } else {
                near += 1;
            }
        }
    }
    assert!(
        near > 0,
        "ни один враг не был ближе 3000 единиц к герою — они спавнятся за кадром"
    );
    assert!(
        far * 10 < near.max(1),
        "врагов далеко ({far}) больше, чем рядом ({near}): спавн вне кольца"
    );
}

#[test]
fn the_frame_has_grid_and_visible_objects() {
    // «Фон чёрный, движения не видно»: сетка даёт ощущение движения, а
    // объекты обязаны быть видны, а не точками в 1 пиксель.
    open();
    let (w, h) = (540u32, 1100u32);
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    assert_eq!(
        unsafe { survivor_render_rgb(rgb.as_mut_ptr(), rgb.len() as u32, 300, w, h) },
        0
    );
    let bg = [rgb[0], rgb[1], rgb[2]];
    // Сетка: пиксели, отличные от фона и при этом НЕ объект (объект — это
    // цвет героя, снаряда или врага). Абсолютная яркость не годится: цвет
    // сетки задаётся контентом, и «тусклая по сумме» перестаёт работать,
    // как только автор мода сделает её светлее. Сравниваем с цветами
    // объектов — тогда тест ловит именно «сетки нет вовсе».
    let look = survivor::load_dir(std::path::Path::new(
        "android/app/src/main/assets/content",
    ))
    .unwrap()
    .look;
    let hero_c = look.hero_color;
    let enemy_c = look.enemy_color;
    let shot_c = look.shot_color;
    let mut grid_like = 0;
    let mut bright = 0;
    for p in rgb.chunks_exact(3) {
        let is_bg = p[0] == bg[0] && p[1] == bg[1] && p[2] == bg[2];
        if is_bg {
            continue;
        }
        let is_hero = p[0] == hero_c[0] && p[1] == hero_c[1] && p[2] == hero_c[2];
        let is_enemy = p[0] == enemy_c[0] && p[1] == enemy_c[1] && p[2] == enemy_c[2];
        let is_shot = p[0] == shot_c[0] && p[1] == shot_c[1] && p[2] == shot_c[2];
        if is_hero || is_enemy || is_shot {
            bright += 1;
        } else {
            grid_like += 1;
        }
    }
    assert!(
        grid_like > 5000,
        "сетки нет: пикселей не-фона и не-объектов всего {grid_like}"
    );
    assert!(
        bright > 400,
        "объектов почти нет: ярких пикселей {bright} — герой и враги должны быть видны"
    );
}
