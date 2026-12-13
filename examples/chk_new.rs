// Проверка НОВЫХ механик фактом: сундуки, три магии, скорострельность, веер.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn main() {
    let base = fs::read_to_string(
        "/root/projects/survivor/android/app/src/main/assets/content/base.json",
    )
    .unwrap();

    // 1. СУНДУКИ: сколько появилось и когда.
    let dir: &Path = &std::env::temp_dir().join("surv-chest-chk");
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("c.json"), &base).unwrap();
    let mut b = Battle::new(load_dir(dir).unwrap()).unwrap();
    let mut chest_ticks: Vec<u32> = Vec::new();
    let mut chest_xp = 0i64;
    for _ in 0..12000u32 {
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        let before = b.events.len();
        if b.step_once().is_err() { break; }
        for e in &b.events[before..] {
            if let Ev::ItemDropped { item } = e {
                if item.contains("chest") { chest_ticks.push(b.tick()); }
            }
            if let Ev::Pickup { xp } = e { chest_xp += *xp as i64; }
        }
        if b.hero_hp() <= 0 { break; }
    }
    println!("=== СУНДУКИ ===");
    println!("появилось: {} за {} тиков ({:.0} с)", chest_ticks.len(), b.tick(), b.tick() as f64 / 60.0);
    for t in &chest_ticks {
        println!("  тик {t} = {:.0} с", *t as f64 / 60.0);
    }
    println!("опыта собрано всего: {chest_xp}");

    // 2. МАГИИ: каждая обязана что-то делать.
    println!("\n=== МАГИИ ===");
    for (id, key) in [
        ("Ледяное кольцо", "base:frost_ring"),
        ("Пепельная печать", "base:ash_seal"),
        ("Цепная молния", "base:fork_lightning"),
    ] {
        let d: &Path = &std::env::temp_dir().join(format!("surv-magic-{key}"));
        let _ = fs::remove_dir_all(d);
        fs::create_dir_all(d).unwrap();
        // Контент, где магия УЖЕ активна (dormant: false): проверяем эффект.
        let mut v: serde_json::Value = serde_json::from_str(&base).unwrap();
        for s in v["spells"].as_array_mut().unwrap() {
            if s["id"].as_str() == Some(&key[5..]) {
                s["dormant"] = serde_json::json!(false);
                // Ускоряем: каждые 20 тиков, чтобы увидеть срабатывания.
                s["trigger"]["every"] = serde_json::json!(20);
            }
        }
        fs::write(d.join("c.json"), serde_json::to_string_pretty(&v).unwrap()).unwrap();
        let mut b = Battle::new(load_dir(d).unwrap()).unwrap();
        let mut fired = 0;
        let mut kills = 0;
        for _ in 0..2400u32 {
            b.set_move(0, 0).unwrap();
            if b.awaiting_choice() {
                let o = b.choice_options();
                if o.is_empty() { break; }
                b.choose_at(b.choice_serial(), &o[0]).unwrap();
            }
            if b.step_once().is_err() { break; }
            kills = b.events.iter().filter(|e| matches!(e, Ev::Kill{..})).count();
            if b.hero_hp() <= 0 { break; }
        }
        // Считаем срабатывания по журналу.
        for line in &b.log {
            if line.contains(&key[5..]) && (line.contains("накрыл") || line.contains("печать") || line.contains("прошла")) {
                fired += 1;
            }
        }
        println!("  {id}: срабатываний {fired}, убийств за прогон {kills}, тик {}", b.tick());
        if fired == 0 {
            println!("    ВНИМАНИЕ: магия не сработала ни разу!");
        }
    }

    // 3. СКОРОСТРЕЛЬНОСТЬ: rapid должен учащаться.
    println!("\n=== СКОРОСТРЕЛЬНОСТЬ ===");
    for (label, rapid) in [("без rapid", 0), ("rapid x3", 3)] {
        let d: &Path = &std::env::temp_dir().join(format!("surv-rapid-{rapid}"));
        let _ = fs::remove_dir_all(d);
        fs::create_dir_all(d).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&base).unwrap();
        if rapid > 0 {
            // Три стака rapid прямо в стартовые пассивки героя через класс.
            v["upgrades"] = serde_json::json!([]);
            let extra: Vec<serde_json::Value> = (0..rapid)
                .map(|_| serde_json::json!({"kind":"add_interval","amount":-5}))
                .collect();
            v["class"] = serde_json::json!({"id":"test","passives":extra});
        }
        fs::write(d.join("c.json"), serde_json::to_string_pretty(&v).unwrap()).unwrap();
        let mut b = Battle::new(load_dir(d).unwrap()).unwrap();
        let mut hits = 0;
        for _ in 0..1200u32 {
            b.set_move(0, 0).unwrap();
            if b.awaiting_choice() {
                let o = b.choice_options();
                if o.is_empty() { break; }
                b.choose_at(b.choice_serial(), &o[0]).unwrap();
            }
            if b.step_once().is_err() { break; }
            if b.hero_hp() <= 0 { break; }
        }
        hits = b.events.iter().filter(|e| matches!(e, Ev::Hit{..})).count();
        println!("  {label}: попаданий за 1200 тиков {hits}");
    }
}
