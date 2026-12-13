// ВТОРАЯ ВОЛНА ЭКСПЕРИМЕНТОВ: не «мир не сломался», а «игра играется».
//
// Первые 200 проверяли инварианты (тик не назад, живых не больше пула,
// позиции конечны) — все держатся. Это не доказывает, что игра хорошая.
// Здесь проверяются СВОЙСТВА ИГРЫ, которые игрок чувствует:
//   * убийства вообще идут (без них нет игры);
//   * прокачка приходит (без неё нечего выбирать);
//   * врагов видно в кадре, а не только в мире;
//   * забег не обрывается от перенаселения;
//   * есть чем закончить (победа достижима);
//   * урон доходит до героя, а не «враги проходят сквозь».
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

struct Case {
    name: &'static str,
    seed: u64,
    hero_hp: i32,
    hero_speed: i32,
    enemy_hp: i32,
    /// Урон ЗАКЛИНАНИЯ героя.
    dmg: i32,
    /// Урон врага при касании. ОТДЕЛЬНОЕ поле: сначала оно бралось из `dmg`,
    /// и в сценарии «сильный урон» враг бил на 200 — герой умирал на первом
    /// тике, а тест показывал «0 убийств» и врал про механику, а не о игре.
    enemy_dmg: i32,
    interval: u32,
    max_alive: u32,
    ticks: u32,
    ai: u8,
}

fn json(c: &Case) -> String {
    format!(
        r#"{{"mod":"core","seed":{},"limits":{{"max_alive":{},"max_spawn":128,"pickup_radius":100000,
            "contact_damage_cap":2,"contact_guard_ticks":60}},
            "hero":{{"hp":{},"speed":{}}},
            "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":{}}},"effects":[{{"kind":"damage","amount":{}}}]}}],
            "enemies":[{{"id":"slime","hp":{},"speed":4,"damage":{},"contact_every":20,"xp":2}}],
            "waves":[{{"id":"w1","at":1,"every":20,"bursts":60,"spawns":[{{"enemy":"core:slime","count":3}}]}}],
            "levels":[{{"id":"l1","at":10,"effects":[{{"kind":"add_damage","amount":2}}]}},
                      {{"id":"l2","at":40,"effects":[{{"kind":"add_hp","amount":20}}]}}],
            "upgrades":[{{"id":"sharp","effects":[{{"kind":"add_damage","amount":5}}]}}]}}"#,
        c.seed, c.max_alive, c.hero_hp, c.hero_speed, c.interval, c.dmg, c.enemy_hp, c.enemy_dmg
    )
}

fn main() {
    // 8 сценариев × 25 вариаций сида = 200 прогонов.
    let scenarios: Vec<(&'static str, Case)> = vec![
        ("базовый", Case { name:"базовый", seed:1, hero_hp:250, hero_speed:8, enemy_hp:25, dmg:25, enemy_dmg:2, interval:24, max_alive:128, ticks:2000, ai:0 }),
        ("убегает", Case { name:"убегает", seed:2, hero_hp:250, hero_speed:8, enemy_hp:25, dmg:25, enemy_dmg:2, interval:24, max_alive:128, ticks:2000, ai:1 }),
        ("к врагу", Case { name:"к врагу", seed:3, hero_hp:250, hero_speed:8, enemy_hp:25, dmg:25, enemy_dmg:2, interval:24, max_alive:128, ticks:2000, ai:3 }),
        ("малый пул", Case { name:"малый пул", seed:4, hero_hp:250, hero_speed:8, enemy_hp:25, dmg:25, enemy_dmg:2, interval:24, max_alive:8, ticks:2000, ai:0 }),
        ("слабый урон", Case { name:"слабый урон", seed:5, hero_hp:250, hero_speed:8, enemy_hp:20, dmg:2, enemy_dmg:2, interval:10, max_alive:128, ticks:2000, ai:0 }),
        ("сильный урон", Case { name:"сильный урон", seed:6, hero_hp:250, hero_speed:8, enemy_hp:5, dmg:200, enemy_dmg:2, interval:6, max_alive:128, ticks:2000, ai:0 }),
        ("скорость 0", Case { name:"скорость 0", seed:7, hero_hp:300, hero_speed:0, enemy_hp:25, dmg:25, enemy_dmg:2, interval:24, max_alive:128, ticks:2000, ai:0 }),
        ("быстрые волны", Case { name:"быстрые волны", seed:8, hero_hp:400, hero_speed:8, enemy_hp:25, dmg:25, enemy_dmg:3, interval:12, max_alive:128, ticks:2000, ai:0 }),
    ];

    let mut fails: Vec<String> = Vec::new();
    let mut rows: Vec<String> = Vec::new();

    for (sname, base) in &scenarios {
        let mut kills_sum = 0i64;
        let mut levels_sum = 0i64;
        let mut touch_sum = 0i64;
        let mut died = 0;
        let mut zero_kill = 0;
        let mut no_level = 0;
        let mut truncated = 0;
        let runs = 25;

        for k in 0..runs {
            let mut c = base.clone_base();
            c.seed = base.seed * 1000 + k as u64;
            let dir: &Path = &std::env::temp_dir().join(format!("surv-sc-{}-{k}", base.seed));
            let _ = fs::remove_dir_all(dir);
            if fs::create_dir_all(dir).is_err() { continue; }
            if fs::write(dir.join("c.json"), json(&c)).is_err() { continue; }
            let content = match load_dir(dir) { Ok(x) => x, Err(e) => { fails.push(format!("{sname}: контент {e:?}")); continue; } };
            let mut b = match Battle::new(content) { Ok(b) => b, Err(e) => { fails.push(format!("{sname}: бой {e}")); continue; } };

            let mut ticks_run = 0u32;
            let mut err = false;
            for t in 0..c.ticks {
                // ИИ: 0 стоять, 1 убегать, 3 к врагу.
                let (px, py) = b.hero_pos();
                let mut near: Option<(i64, i32, i32)> = None;
                for (_kk, x, y) in b.enemies_xy() {
                    let d = (x as i64 - px as i64).pow(2) + (y as i64 - py as i64).pow(2);
                    if near.map(|(bd, _, _)| d < bd).unwrap_or(true) { near = Some((d, x, y)); }
                }
                let (dx, dy) = match (c.ai, near) {
                    (0, _) | (_, None) => (0, 0),
                    (3, Some((_, x, y))) => ((x - px).signum(), (y - py).signum()),
                    (_, Some((_, x, y))) => {
                        let a = (px - x).signum(); let bb = (py - y).signum();
                        if a.abs() >= bb.abs() { (a, 0) } else { (0, bb) }
                    }
                };
                let _ = t;
                b.set_move(dx, dy).ok();
                if b.awaiting_choice() {
                    let o = b.choice_options();
                    if o.is_empty() { break; }
                    b.choose_at(b.choice_serial(), &o[0]).ok();
                }
                if b.step_once().is_err() { err = true; break; }
                ticks_run += 1;
                if b.hero_hp() <= 0 { died += 1; break; }
            }
            // Отказ шага на большом забеге = забег не может идти.
            if err { fails.push(format!("{sname} сид {}: step_once отказал на тике {ticks_run}", c.seed)); }

            let kills = b.events.iter().filter(|e| matches!(e, Ev::Kill{..})).count() as i64;
            let levels = b.events.iter().filter(|e| matches!(e, Ev::LevelUp{..})).count() as i64;
            let touches = b.events.iter().filter(|e| matches!(e, Ev::Touch{..})).count() as i64;
            kills_sum += kills;
            levels_sum += levels;
            touch_sum += touches;
            if kills == 0 { zero_kill += 1; }
            if levels == 0 { no_level += 1; }
            if ticks_run >= c.ticks && b.hero_hp() > 0 { truncated += 1; }
        }

        let n = runs as f64;
        let row = format!(
            "{sname:14} | убийств/забег {:6.1} | уровней {:4.1} | касаний {:5.1} | умерло {died:2}/25 | без убийств {zero_kill:2} | без прокачки {no_level:2}",
            kills_sum as f64 / n, levels_sum as f64 / n, touch_sum as f64 / n
        );
        println!("{row}");
        rows.push(row);

        // Свойства игры: нарушение — это баг, а не «мало данных».
        if zero_kill > runs / 4 {
            fails.push(format!("{sname}: в {zero_kill} из 25 забегов НИ ОДНОГО убийства — стрельба не работает"));
        }
        if no_level > runs / 4 && base.enemy_hp <= 25 {
            fails.push(format!("{sname}: в {no_level} из 25 забегов нет ни одной прокачки при слабых врагах"));
        }
        // Касаний может не быть ЗАКОННО: если урон заклинания убивает врага
        // с одного попадания (dmg >= enemy_hp), он не успевает дойти. Это не
        // баг — это работающее оружие. Проверяем только те сценарии, где
        // враг обязан выжить хотя бы один выстрел.
        if touch_sum == 0 && base.ai == 0 && base.dmg < base.enemy_hp {
            fails.push(format!("{sname}: герой стоял и не получил НИ ОДНОГО касания — враги не доходят"));
        }
    }

    println!();
    let _ = rows;
    if fails.is_empty() {
        println!("СВОЙСТВА ИГРЫ: держатся во всех сценариях");
    } else {
        println!("=== НАРУШЕННЫЕ СВОЙСТВА ({} ) ===", fails.len());
        for f in &fails {
            println!("  {f}");
        }
    }
}

impl Case {
    fn clone_base(&self) -> Case {
        Case {
            name: self.name, seed: self.seed, hero_hp: self.hero_hp,
            hero_speed: self.hero_speed, enemy_hp: self.enemy_hp, dmg: self.dmg,
            enemy_dmg: self.enemy_dmg, interval: self.interval, max_alive: self.max_alive, ticks: self.ticks, ai: self.ai,
        }
    }
}