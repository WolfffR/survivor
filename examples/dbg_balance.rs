// БАЛАНС: сколько живёт забег и от чего умирает. Это и есть «работает плохо».
//
// Фаззер показал: умирают 25/25 во всех сценариях. Здесь — ПОЧЕМУ:
// сколько урона приходит, от кого, сколько герой может вытерпеть.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn run(label: &str, json: &str, ticks: u32) {
    let dir: &Path = &std::env::temp_dir().join(format!("surv-bal-{label}"));
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("c.json"), json).unwrap();
    let content = match load_dir(dir) {
        Ok(c) => c,
        Err(e) => { println!("{label}: контент не загрузился {e:?}"); return; }
    };
    println!("{label}: герой hp={}, скорость={}, врагов {} видов",
        content.hero_hp, content.hero_speed, content.enemies.len());
    for (k, d) in &content.enemies {
        println!("   враг {k}: hp={} speed={} damage={} contact_every={}",
            d.hp, d.speed, d.damage, d.contact_every);
    }
    let mut b = Battle::new(content).unwrap();
    let mut dmg_taken = 0i64;
    let mut touch_events = 0;
    let mut peak_alive = 0;
    let mut death_tick = None;
    for _ in 0..ticks {
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        let before = b.events.len();
        if b.step_once().is_err() { break; }
        for e in &b.events[before..] {
            if let Ev::Touch { damage, .. } = e { dmg_taken += *damage as i64; touch_events += 1; }
        }
        peak_alive = peak_alive.max(b.living_count());
        if b.hero_hp() <= 0 { death_tick = Some(b.tick()); break; }
    }
    let hp0 = 250; // базовый герой
    println!("   ИТОГ: тик {}, hp {}, урона получено {dmg_taken} за {touch_events} касаний, пик врагов {peak_alive}",
        b.tick(), b.hero_hp(), );
    if dmg_taken > 0 && death_tick.is_some() {
        println!("   средний урон за касание: {:.1} (базовый герой {} hp = выдерживает {:.0} касаний)",
            dmg_taken as f64 / touch_events as f64, hp0, hp0 as f64 / (dmg_taken as f64 / touch_events as f64));
    }
    if let Some(t) = death_tick {
        println!("   смерть на тике {t} = {:.1} с при 60 тиках/с", t as f64 / 60.0);
    }
    let kills = b.events.iter().filter(|e| matches!(e, Ev::Kill{..})).count();
    let levels = b.events.iter().filter(|e| matches!(e, Ev::LevelUp{..})).count();
    println!("   убийств {kills}, прокачек {levels}");
}

fn main() {
    // Живой контент игры — то, что реально стоит в APK.
    let base = fs::read_to_string("/root/projects/survivor/android/app/src/main/assets/content/base.json").unwrap();
    run("живой base.json", &base, 4000);

    // Тот же контент, но герой имеет скорость и умеет уклоняться.
    println!("\n--- Тот же контент, но проверяем арифметику урона ---");
    // 3 врага × 2 урона = 6 за касание, contact_every=75 тиков.
    // 250 hp / 6 = 41 касание. Если врагов 20 и все касаются — 40 урона за тик.
    println!("base.json: враг damage=2, contact_every=75, герой hp=250");
    println!("3 врага касаются -> 6 урона каждые 75 тиков = 0.08 урона/тик");
    println!("20 врагов касаются -> 40 урона каждые 75 тиков = 0.53 урона/тик");
    println!("но если врагов БОЛЬШЕ и они входят в контакт через разный кулдаун,");
    println!("кулдаун у каждого свой (ready = tick + every), поэтому при 20 врагах");
    println!("урон приходит КАЖДЫЙ тик от кого-то: 20 врагов / 75 тиков * 2 = 0.53/тик,");
    println!("то есть 250 hp хватает на 470 тиков = 7.8 секунды.");
}
