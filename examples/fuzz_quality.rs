// Проверка САМОГО фаззера: не обрываются ли эксперименты на первых тиках.
// Чистый прогон из 200 ничего не значит, если каждый бой умирает на тике 3:
// тогда инварианты проверялись на пустом мире.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle};

fn main() {
    // та же матрица, что в fuzz200 — держим копию, чтобы числа были сопоставимы
    let n = 200usize;
    let mut ticks_hist = [0usize; 5];
    let mut total_spawns = 0usize;
    let mut total_kills = 0usize;
    let mut total_ticks = 0u64;
    let mut early_deaths = 0usize;
    let mut loaded_fail = 0usize;

    for i in 0..n {
        let seed = (i as u64).wrapping_mul(2_654_435_761).wrapping_add(12345);
        let max_alive = match i % 8 { 0 => 1, 1 => 2, 2 => 4, 3 => 16, 4 => 64, 5 => 128, 6 => 256, _ => 512 };
        let inner = match i % 5 { 0 => 1, 1 => 50, 2 => 500, 3 => 50_000, _ => 500_000 };
        let outer = match i % 5 { 0 => 1, 1 => 200, 2 => 700, 3 => 80_000, _ => 900_000 };
        let bursts = match i % 6 { 0 => 1, 1 => 2, _ => 5 + (i % 40) as u32 };
        let every = match i % 4 { 0 => 1, 1 => 10, 2 => 100, _ => 1000 };
        let count = match i % 5 { 0 => 1, 1 => 2, _ => 4 + (i % 20) as u32 };
        let spells = (i % 4) as u32;
        let hero_hp = match i % 3 { 0 => 1, 1 => 100, _ => 1_000_000 };
        let hero_speed = match i % 3 { 0 => 0, 1 => 8, _ => 2000 };

        let mut sp = String::new();
        for k in 0..spells {
            if k > 0 { sp.push(','); }
            sp.push_str(&format!(
                r#"{{"id":"s{k}","trigger":{{"kind":"interval","every":{}}},"effects":[{{"kind":"damage","amount":{}}}]}}"#,
                5 + k * 7, 10 + k * 5
            ));
        }
        let json = format!(
            r#"{{"mod":"core","seed":{seed},"limits":{{"max_alive":{max_alive},"max_spawn":256,"pickup_radius":100000,"spawn_inner":{inner},"spawn_outer":{outer}}},"hero":{{"hp":{hero_hp},"speed":{hero_speed}}},"spells":[{sp}],"enemies":[{{"id":"slime","hp":{},"speed":{},"damage":{},"contact_every":{},"xp":{}}}],"waves":[{{"id":"w1","at":1,"every":{every},"bursts":{bursts},"spawns":[{{"enemy":"core:slime","count":{count}}}]}}]}}"#,
            1 + (seed % 60) as i32, 1 + (seed % 12) as i32, seed % 6, 1 + (seed % 90) as u32, seed % 4
        );

        let dir: &Path = &std::env::temp_dir().join(format!("surv-fzchk-{i}"));
        let _ = fs::remove_dir_all(dir);
        if fs::create_dir_all(dir).is_err() { continue; }
        if fs::write(dir.join("c.json"), &json).is_err() { continue; }
        let content = match load_dir(dir) { Ok(c) => c, Err(_) => { loaded_fail += 1; continue; } };
        let mut b = match Battle::new(content) { Ok(b) => b, Err(_) => { loaded_fail += 1; continue; } };

        let mut t = 0u32;
        for _ in 0..400u32 {
            // ИИ: 0 стоять, 1 убегать, 2 кружить, 3 к врагу — как в фаззере.
            let ai = (i % 4) as u8;
            let (hx, hy) = b.hero_pos();
            let mut near: Option<(i64, i32, i32)> = None;
            for (_k, x, y) in b.enemies_xy() {
                let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
                if near.map(|(bd, _, _)| d < bd).unwrap_or(true) { near = Some((d, x, y)); }
            }
            let (dx, dy) = match (ai, near) {
                (0, _) | (_, None) => (0, 0),
                (3, Some((_, x, y))) => ((x - hx).signum(), (y - hy).signum()),
                (2, Some((_, x, y))) => { let a = (hx - x).signum(); let bb = (hy - y).signum(); (-bb, a) }
                (_, Some((_, x, y))) => {
                    let a = (hx - x).signum(); let bb = (hy - y).signum();
                    if a.abs() >= bb.abs() { (a, 0) } else { (0, bb) }
                }
            };
            b.set_move(dx, dy).ok();
            if b.awaiting_choice() {
                let o = b.choice_options();
                if o.is_empty() { break; }
                b.choose_at(b.choice_serial(), &o[0]).ok();
            }
            if b.step_once().is_err() { break; }
            t += 1;
            if b.hero_hp() <= 0 { break; }
        }
        total_ticks += t as u64;
        total_spawns += b.events.iter().filter(|e| matches!(e, survivor::Ev::Spawn { .. })).count();
        total_kills += b.events.iter().filter(|e| matches!(e, survivor::Ev::Kill { .. })).count();
        let bucket = match t { 0..=2 => 0, 3..=10 => 1, 11..=50 => 2, 51..=200 => 3, _ => 4 };
        ticks_hist[bucket] += 1;
        if t < 20 { early_deaths += 1; }
    }

    println!("экспериментов: {n}, не загрузилось: {loaded_fail}");
    println!("средний прогон: {:.1} тиков", total_ticks as f64 / n as f64);
    println!("спавнов всего {total_spawns}, убийств всего {total_kills}");
    println!("распределение длины прогона:");
    println!("  0-2 тика:    {:3}  <- бой умер сразу", ticks_hist[0]);
    println!("  3-10:        {:3}", ticks_hist[1]);
    println!("  11-50:       {:3}", ticks_hist[2]);
    println!("  51-200:      {:3}", ticks_hist[3]);
    println!("  201-400:     {:3}", ticks_hist[4]);
    println!("прогонов короче 20 тиков: {early_deaths} из {n}");
}
