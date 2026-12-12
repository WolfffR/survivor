// Почему при убегании почти нет убийств: считаем судьбу каждого снаряда.
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn run(flee: bool, ticks: u32, label: &str) {
    let content = load_dir(Path::new("android/app/src/main/assets/content")).unwrap();
    let mut b = Battle::new(content).unwrap();
    let mut spawned = 0usize;
    let mut hits = 0usize;
    let mut prev_live = 0usize;
    let mut kills = 0;
    for _ in 0..ticks {
        let dir = if flee {
            let (hx, hy) = b.hero_pos();
            let mut near: Option<(i64, i32, i32)> = None;
            for (_k, x, y) in b.enemies_xy() {
                let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
                if near.map(|(bd, _, _)| d < bd).unwrap_or(true) { near = Some((d, x, y)); }
            }
            match near {
                Some((_, x, y)) => {
                    let dx = (hx - x).signum(); let dy = (hy - y).signum();
                    if dx.abs() >= dy.abs() { (dx, 0) } else { (0, dy) }
                }
                None => (0, 0),
            }
        } else { (0, 0) };
        b.set_move(dir.0, dir.1).unwrap();
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        let before = b.events.len();
        if b.step_once().is_err() { break; }
        for ev in &b.events[before..] {
            if matches!(ev, Ev::Hit { .. }) { hits += 1; }
            if matches!(ev, Ev::Kill { .. }) { kills += 1; }
        }
        let live = b.projectiles_xy().len();
        if live > prev_live { spawned += live - prev_live; }
        prev_live = live;
        if b.hero_hp() <= 0 { break; }
    }
    let dist = {
        let (hx, hy) = b.hero_pos();
        let mut best = i64::MAX;
        for (_k, x, y) in b.enemies_xy() {
            let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
            best = best.min(d);
        }
        if best == i64::MAX { -1.0 } else { (best as f64).sqrt() }
    };
    println!("{label}: тик {} | живых {} | снарядов создано {spawned} | попаданий {hits} | убийств {kills} | ближайший враг {dist:.0} | hp {}",
        b.tick(), b.living_count(), b.hero_hp());
}

fn main() {
    run(false, 3000, "стоя на месте ");
    run(true, 3000, "убегая        ");
}
