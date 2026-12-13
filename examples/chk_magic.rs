// Прямая проверка трёх магий на МИНИМАЛЬНОЙ фикстуре.
// Тест chk_new падал раньше из-за ошибки в его же фикстуре класса, поэтому
// магии там не проверились. Здесь — чистая проверка: магия активна с первого
// тика, враги стоят рядом, смотрим журнал.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle};

fn probe(label: &str, spell_json: &str, expect: &str) {
    let d: &Path = &std::env::temp_dir().join(format!("surv-probe-{label}"));
    let _ = fs::remove_dir_all(d);
    fs::create_dir_all(d).unwrap();
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":5,"limits":{{"max_alive":64,"max_spawn":64,
                 "spawn_inner":60,"spawn_outer":90,"pickup_radius":100000,
                 "contact_damage_cap":2,"contact_guard_ticks":90}},
                "hero":{{"hp":100000,"speed":0}},
                "spells":[{spell_json}],
                "enemies":[{{"id":"slime","hp":25,"speed":3,"damage":1,"contact_every":90}}],
                "waves":[{{"id":"w1","at":1,"every":10,"bursts":40,
                           "spawns":[{{"enemy":"core:slime","count":3}}]}}]}}"#
        ),
    )
    .unwrap();
    let content = match load_dir(d) {
        Ok(c) => c,
        Err(e) => {
            println!("{label}: КОНТЕНТ НЕ ЗАГРУЗИЛСЯ: {e:?}");
            return;
        }
    };
    println!("{label}: заклинаний загружено {}", content.spells.len());
    let mut b = Battle::new(content).unwrap();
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
    let fired: Vec<&String> = b.log.iter().filter(|l| l.contains(expect)).collect();
    println!("  срабатываний: {}", fired.len());
    for l in fired.iter().take(3) {
        println!("    {l}");
    }
    if fired.is_empty() {
        println!("  ЖУРНАЛ (последние 6):");
        for l in b.log.iter().rev().take(6).collect::<Vec<_>>().iter().rev() {
            println!("    {l}");
        }
    }
}

fn main() {
    probe(
        "frost",
        r#"{"id":"frost_ring","trigger":{"kind":"interval","every":20},
            "effects":[{"kind":"radial_freeze","amount":5,"radius":85,"ticks":18}]}"#,
        "накрыл",
    );
    probe(
        "ash",
        r#"{"id":"ash_seal","trigger":{"kind":"interval","every":20},
            "effects":[{"kind":"drop_mine","amount":25,"radius":54,"ticks":8}]}"#,
        "печать",
    );
    probe(
        "chain",
        r#"{"id":"fork_lightning","trigger":{"kind":"interval","every":20},
            "effects":[{"kind":"chain_hit","amount":15,"radius":150,"ticks":3}]}"#,
        "прошла",
    );
}
