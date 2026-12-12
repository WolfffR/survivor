// Кольцевой журнал на ДЛИННОМ забеге с ПОСТОЯННЫМИ убийствами: именно они
// пишут в журнал чаще всего (спавн + убийство + подбор опыта на каждого).
// Бессмертный герой и мгновенные снаряды дают непрерывный поток событий.
use std::fs;
use survivor::{load_dir, Battle};

fn main() {
    let dir = std::env::temp_dir().join("surv-logcap-long");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("c.json"),
        r#"{"mod":"core","seed":7,"hero":{"hp":2000000000,"speed":0},
            "limits":{"max_alive":64,"max_spawn":200,"pickup_radius":100000},
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"damage","amount":50}]}],
            "enemies":[{"id":"slime","hp":1,"speed":6,"damage":0,"contact_every":1,"xp":1}],
            "waves":[{"id":"w1","at":1,"every":1,"bursts":4000,
                      "spawns":[{"enemy":"core:slime","count":4}]}]}"#,
    )
    .unwrap();

    let mut b = Battle::new(load_dir(&dir).unwrap()).unwrap();
    let mut peak = 0usize;
    let mut ticks = 0u32;
    for _ in 0..12000u32 {
        if b.step_once().is_err() { break; }
        ticks += 1;
        peak = peak.max(b.log.len());
    }
    let kills = b.events.iter().filter(|e| matches!(e, survivor::Ev::Kill { .. })).count();
    println!("тик {ticks} | убийств {kills} | строк сейчас {} | ПИК журнала {peak}", b.log.len());
    println!("последние 2 строки:");
    for l in b.log.iter().rev().take(2).collect::<Vec<_>>().iter().rev() {
        println!("  {l}");
    }
    // Чистим пачкой при > 2*512 = 1024, значит пик не выше 1024 + одна пачка.
    assert!(peak <= 1024 + 64, "журнал вырос сверх потолка: пик {peak}");
    assert!(kills > 500, "сценарий обязан давать много убийств, а их {kills}");
    println!("OK: {kills} убийств, журнал ограничен, пик {peak} строк");
}
