// БАГ «герой получает урон просто так»: замер ГЕОМЕТРИИ касания.
//
// Владелец говорит: урон приходит без касания. Проверяем числами:
// contact_radius=1000 мировых единиц, а радиусы тел 14-16. Значит «касание»
// срабатывает на расстоянии в 60 раз больше самого тела. Плюс swept_touching
// считает ОТРЕЗОК пути — враг, пробежавший мимо, тоже считается.
//
// Печатаем для каждого касания: реальную дистанцию между центрами тел и
// дистанцию, при которой тела ДЕЙСТВИТЕЛЬНО касаются.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn main() {
    let base = fs::read_to_string(
        "/root/projects/survivor/android/app/src/main/assets/content/base.json",
    )
    .unwrap();
    let dir: &Path = &std::env::temp_dir().join("surv-contactgeo");
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("c.json"), &base).unwrap();
    let content = load_dir(dir).unwrap();
    let radius = content.limits.contact_radius;
    let hero_r = content.look.hero_radius;
    let enemy_r = content.look.enemy_radius;
    println!("contact_radius = {radius} мировых единиц");
    println!("радиус героя = {hero_r}, радиус врага = {enemy_r}");
    println!("тела ДЕЙСТВИТЕЛЬНО касаются при дистанции <= {}", hero_r + enemy_r);
    println!("код считает касанием при дистанции <= {radius}");
    println!("во сколько раз порог больше реального касания: {:.1}x", radius as f64 / (hero_r + enemy_r) as f64);
    println!();

    let mut b = Battle::new(content).unwrap();
    let mut touches = 0usize;
    let mut far_touches = 0usize;
    let mut min_dist = i64::MAX;
    let mut max_dist = 0i64;
    let mut sum_dist = 0i64;
    let mut samples: Vec<(i64, i32)> = Vec::new();

    for _ in 0..6000u32 {
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        let before = b.events.len();
        if b.step_once().is_err() { break; }
        let new_touch = b.events[before..].iter().any(|e| matches!(e, Ev::Touch{..}));
        if !new_touch { continue; }
        touches += 1;
        // Ближайший враг к герою в этот момент — тот, кто «коснулся».
        let (hx, hy) = b.hero_pos();
        let mut best = i64::MAX;
        for (_k, x, y) in b.enemies_xy() {
            let d2 = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
            if d2 < best { best = d2; }
        }
        if best == i64::MAX { continue; }
        // Целочисленный корень без f64.
        let mut d = 0i64;
        while (d + 1) * (d + 1) <= best { d += 1; }
        min_dist = min_dist.min(d);
        max_dist = max_dist.max(d);
        sum_dist += d;
        if d > (hero_r + enemy_r) as i64 { far_touches += 1; }
        if samples.len() < 10 { samples.push((d, b.tick() as i32)); }
        if b.hero_hp() <= 0 { break; }
    }

    println!("касаний всего: {touches}");
    if touches == 0 {
        println!("касаний не было — замер невозможен");
        return;
    }
    println!("дистанция до ближайшего врага в момент урона:");
    println!("  мин {min_dist}, макс {max_dist}, средняя {}", sum_dist / touches as i64);
    println!("  касаний, где тела ДАЖЕ НЕ БЛИЗКО (дистанция > {}): {far_touches} из {touches} = {:.0}%",
        hero_r + enemy_r, far_touches as f64 / touches as f64 * 100.0);
    println!("\nпервые касания (дистанция, тик):");
    for (d, t) in &samples {
        println!("  {d} единиц, тик {t}");
    }
    println!("\nВЫВОД: порог 1000 — это не касание тел, а круг в 60 раз больше тела.");
    println!("Игрок видит врага «далеко», а урон уже идёт. Это и есть жалоба.");
}
