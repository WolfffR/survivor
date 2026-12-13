// Разбор «сильный урон даёт 0 убийств»: урон 200 против hp 5 обязан убивать
// мгновенно. Ноль убийств значит, что заклинание не бьёт вовсе.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn main() {
    let dir: &Path = &std::env::temp_dir().join("surv-dbg-strong");
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("c.json"),
        r#"{"mod":"core","seed":6000,"limits":{"max_alive":128,"max_spawn":128,"pickup_radius":100000},
            "hero":{"hp":250,"speed":8},
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":6},"effects":[{"kind":"damage","amount":200}]}],
            "enemies":[{"id":"slime","hp":5,"speed":4,"damage":25,"contact_every":20,"xp":2}],
            "waves":[{"id":"w1","at":1,"every":20,"bursts":60,"spawns":[{"enemy":"core:slime","count":3}]}],
            "levels":[{"id":"l1","at":10,"effects":[{"kind":"add_damage","amount":2}]}],
            "upgrades":[{"id":"sharp","effects":[{"kind":"add_damage","amount":5}]}]}"#,
    )
    .unwrap();

    let content = load_dir(dir).unwrap();
    println!("спеллов загружено: {}", content.spells.len());
    for s in &content.spells {
        println!("  {} триггер {:?} эффектов {}", s.key, s.trigger, s.effects.len());
    }
    println!("врагов в контенте: {}", content.enemies.len());
    for (k, d) in &content.enemies {
        println!("  {k}: hp={} speed={} damage={}", d.hp, d.speed, d.damage);
    }

    let mut b = Battle::new(content).unwrap();
    for t in 0..80u32 {
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { println!("пустое предложение!"); break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        let before = b.events.len();
        let r = b.step_once();
        if r.is_err() {
            println!("тик {t}: step_once отказал: {:?}", r.err().map(|e| e.to_string()));
            break;
        }
        let new_ev = &b.events[before..];
        let hits = new_ev.iter().filter(|e| matches!(e, Ev::Hit{..})).count();
        let kills = new_ev.iter().filter(|e| matches!(e, Ev::Kill{..})).count();
        let spawned = new_ev.iter().filter(|e| matches!(e, Ev::Spawn{..})).count();
        if t < 30 || hits > 0 || kills > 0 || spawned > 0 {
            println!("тик {:3} | живых {:3} | спавн {spawned} | попаданий {hits} | убийств {kills} | hp {}",
                t, b.living_count(), b.hero_hp());
        }
        if b.hero_hp() <= 0 { println!("герой погиб на тике {t}"); break; }
    }
    println!("\n--- журнал (последние 12) ---");
    for l in b.log.iter().rev().take(12).collect::<Vec<_>>().iter().rev() {
        println!("  {l}");
    }
    let total_hits = b.events.iter().filter(|e| matches!(e, Ev::Hit{..})).count();
    let total_kills = b.events.iter().filter(|e| matches!(e, Ev::Kill{..})).count();
    println!("\nвсего попаданий {total_hits}, убийств {total_kills}, тик {}", b.tick());
}
