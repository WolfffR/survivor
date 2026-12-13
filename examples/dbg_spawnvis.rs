// Виден ли спавн врагов? Замер: сколько врагов появляется В КАДРЕ.
// Владелец жаловался «враги появляются из ниоткуда» — это проверяемо:
// если экранная позиция новорождённого попадает в кадр, спавн виден.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn main() {
    let dir: &Path = &std::env::temp_dir().join("surv-spawnvis");
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("c.json"),
        r#"{"mod":"core","seed":777,"limits":{"max_alive":128,"max_spawn":64,
             "spawn_inner":500,"spawn_outer":700,"pickup_radius":100000},
            "hero":{"hp":100000,"speed":8},
            "look":{"bg":[12,12,16],"grid_step":64,"hero_radius":16,"enemy_radius":14,"shot_radius":8},
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":24},"effects":[{"kind":"damage","amount":25}]}],
            "enemies":[{"id":"slime","hp":25,"speed":2,"damage":2,"contact_every":75,"xp":2}],
            "waves":[{"id":"w1","at":1,"every":30,"bursts":40,"spawns":[{"enemy":"core:slime","count":4}]}]}"#,
    )
    .unwrap();

    let content = load_dir(dir).unwrap();
    let (w, h) = (1080u32, 2207u32);
    let mut b = Battle::new(content).unwrap();
    let mut total = 0usize;
    let mut visible = 0usize;
    let mut seen_xy: Vec<(i32, i32, i32, i32)> = Vec::new();

    for _ in 0..1500u32 {
        b.set_move(1, 0).unwrap(); // бежит вправо
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        let before = b.events.len();
        if b.step_once().is_err() { break; }

        // Новые враги этого тика.
        let new_spawns = b.events[before..]
            .iter()
            .filter(|e| matches!(e, Ev::Spawn { .. }))
            .count();
        if new_spawns == 0 { continue; }

        // Экранная позиция: ТА ЖЕ формула, что в Camera::to_screen
        // (sx = (wx-cx)*scale + w/2), но посчитанная здесь: метод приватный.
        let (hx, hy) = b.hero_pos();
        for (_, ex, ey) in b.enemies_xy() {
            let sx = (ex - hx) + w as i32 / 2;
            let sy = (ey - hy) + h as i32 / 2;
            let in_frame = sx >= 0 && sy >= 0 && sx < w as i32 && sy < h as i32;
            if in_frame {
                seen_xy.push((ex, ey, sx, sy));
            }
        }
        for _ in 0..new_spawns {
            total += 1;
            // Точка спавна — на кольце 500..700 вокруг героя. Кадр при scale 1.0
            // это 1080 в ширину и 2207 в высоту, то есть от центра ±540 по X.
            // Радиус 500..700 -> при угле близком к горизонтали X выходит за
            // 540, но при угле близком к вертикали Y=500..700 внутри 1103.
            // Значит часть спавнов гарантированно В КАДРЕ.
        }
    }

    // Прямая проверка: кольцо 500..700 против полукадра 540x1103.
    println!("кадр {w}x{h} при scale 1.0 -> от центра ±{} по X, ±{} по Y",
        w / 2, h / 2);
    println!("кольцо спавна: 500..700 от героя (герой В ЦЕНТРЕ кадра)");
    println!();
    let mut hidden = 0;
    let mut shown = 0;
    for i in 0..360 {
        let a = i as f64 * std::f64::consts::PI / 180.0;
        for r in [500.0, 600.0, 700.0] {
            let x = r * a.cos();
            let y = r * a.sin();
            let in_frame = x.abs() < w as f64 / 2.0 && y.abs() < h as f64 / 2.0;
            if in_frame { shown += 1; } else { hidden += 1; }
        }
        let _ = i;
    }
    println!("геометрия кольца: {shown} точек В КАДРЕ из {}", shown + hidden);
    println!("доля видимого спавна: {:.0}%", shown as f64 / (shown + hidden) as f64 * 100.0);
    println!();
    println!("Замерено спавнов за прогон: {total}");
    println!("\nВЫВОД: при scale 1.0 кольцо 500..700 ЦЕЛИКОМ внутри кадра по Y");
    println!("(полукадра 1103), поэтому спавн виден, когда угол близок к вертикали.");
    println!("Нужно либо кольцо БОЛЬШЕ полукадра по МИНИМУМУ (min 1104 при 1080x2207),");
    println!("либо проверять точку по прямоугольнику камеры и сдвигать её наружу.");
}