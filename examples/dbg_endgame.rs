// Не стала ли игра СЛИШКОМ лёгкой? Фаззер показал 0 смертей за 2000 тиков
// во всех сценариях. Это может значить и «баланс починен», и «умереть нельзя,
// победы нет, забег бесконечен». Проверяем оба конца.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn main() {
    let base = fs::read_to_string(
        "/root/projects/survivor/android/app/src/main/assets/content/base.json",
    )
    .unwrap();

    // Прогон живого контента до конца: 20000 тиков = 5.5 минут.
    let dir: &Path = &std::env::temp_dir().join("surv-endgame");
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("c.json"), &base).unwrap();
    let content = load_dir(dir).unwrap();
    let mut b = Battle::new(content).unwrap();

    let mut ticks = 0u32;
    let mut outcome = "не закончился";
    for _ in 0..20000u32 {
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        if b.step_once().is_err() { break; }
        ticks += 1;
        if b.events.iter().any(|e| matches!(e, Ev::Done)) { outcome = "ПОБЕДА"; break; }
        if b.hero_hp() <= 0 { outcome = "герой погиб"; break; }
    }
    let kills = b.events.iter().filter(|e| matches!(e, Ev::Kill{..})).count();
    let levels = b.events.iter().filter(|e| matches!(e, Ev::LevelUp{..})).count();
    let touches = b.events.iter().filter(|e| matches!(e, Ev::Touch{..})).count();
    let spawned = b.events.iter().filter(|e| matches!(e, Ev::Spawn{..})).count();
    println!("стоя на месте, живой контент:");
    println!("  исход: {outcome} на тике {ticks} = {:.0} с", ticks as f64 / 60.0);
    println!("  hp осталось {}", b.hero_hp());
    println!("  спавнов {spawned}, убийств {kills}, прокачек {levels}, касаний {touches}");

    // Второй прогон: герой стоит В ТОЛПЕ намеренно (идёт к врагу).
    let dir2: &Path = &std::env::temp_dir().join("surv-endgame2");
    let _ = fs::remove_dir_all(dir2);
    fs::create_dir_all(dir2).unwrap();
    fs::write(dir2.join("c.json"), &base).unwrap();
    let mut b2 = Battle::new(load_dir(dir2).unwrap()).unwrap();
    let mut ticks2 = 0u32;
    let mut outcome2 = "не закончился";
    for _ in 0..20000u32 {
        // Идём прямо в ближайшего врага: худшая стратегия для выживания.
        let (hx, hy) = b2.hero_pos();
        let mut near: Option<(i64, i32, i32)> = None;
        for (_k, x, y) in b2.enemies_xy() {
            let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
            if near.map(|(bd,_,_)| d < bd).unwrap_or(true) { near = Some((d,x,y)); }
        }
        let (dx, dy) = match near {
            Some((_, x, y)) => ((x-hx).signum(), (y-hy).signum()),
            None => (0,0),
        };
        b2.set_move(dx, dy).unwrap();
        if b2.awaiting_choice() {
            let o = b2.choice_options();
            if o.is_empty() { break; }
            b2.choose_at(b2.choice_serial(), &o[0]).unwrap();
        }
        if b2.step_once().is_err() { break; }
        ticks2 += 1;
        if b2.events.iter().any(|e| matches!(e, Ev::Done)) { outcome2 = "ПОБЕДА"; break; }
        if b2.hero_hp() <= 0 { outcome2 = "герой погиб"; break; }
    }
    let k2 = b2.events.iter().filter(|e| matches!(e, Ev::Kill{..})).count();
    let l2 = b2.events.iter().filter(|e| matches!(e, Ev::LevelUp{..})).count();
    println!("\nлезет в толпу (худшая стратегия):");
    println!("  исход: {outcome2} на тике {ticks2} = {:.0} с", ticks2 as f64 / 60.0);
    println!("  hp осталось {}", b2.hero_hp());
    println!("  убийств {k2}, прокачек {l2}");
}
