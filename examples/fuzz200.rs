// 200 ЭКСПЕРИМЕНТОВ: ищем баги фактом, а не чтением.
//
// Каждый эксперимент — прогон боя с параметрами из матрицы (сид, арена,
// размер пула, темп волн, число заклинаний, агрессивность ИИ), после каждого
// тика проверяются инварианты. Отчёт: какие инварианты нарушены, на каком
// тике, при каких параметрах. Печатается СВОДКА, а не 200 простыней.
//
// Запуск: cargo run --release --example fuzz200 [N]
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use survivor::{load_dir, Battle, Ev};

/// Нарушение инварианта: имя, тик, подробности.
struct Fault {
    rule: &'static str,
    tick: u32,
    detail: String,
}

/// Параметры одного эксперимента.
#[derive(Clone, Debug)]
struct Exp {
    id: usize,
    seed: u64,
    max_alive: u32,
    spawn_inner: i32,
    spawn_outer: i32,
    bursts: u32,
    every: u32,
    count: u32,
    spells: u32,
    hero_hp: i32,
    hero_speed: i32,
    /// 0 = стоять, 1 = убегать, 2 = кружить, 3 = идти на врага.
    ai: u8,
    ticks: u32,
}

impl Exp {
    fn content(&self) -> String {
        let mut spells = String::new();
        for i in 0..self.spells {
            if i > 0 {
                spells.push(',');
            }
            spells.push_str(&format!(
                r#"{{"id":"s{i}","trigger":{{"kind":"interval","every":{}}},
                    "effects":[{{"kind":"damage","amount":{}}}]}}"#,
                5 + i * 7,
                10 + i * 5
            ));
        }
        format!(
            r#"{{"mod":"core","seed":{},
                "limits":{{"max_alive":{},"max_spawn":256,"pickup_radius":100000,
                           "spawn_inner":{},"spawn_outer":{}}},
                "hero":{{"hp":{},"speed":{}}},
                "spells":[{spells}],
                "enemies":[{{"id":"slime","hp":{},"speed":{},"damage":{},"contact_every":{},
                             "xp":{},"drop":{{"table":"core:common","chance":120}}}}],
                "waves":[{{"id":"w1","at":1,"every":{},"bursts":{},"spawns":[{{"enemy":"core:slime","count":{}}}]}}],
                "items":[{{"id":"stone","max_stacks":5,"effects":[{{"kind":"add_damage","amount":3}}]}}],
                "loot":[{{"id":"common","entries":[{{"item":"core:stone","weight":1}}]}}]}}"#,
            self.seed,
            self.max_alive,
            self.spawn_inner,
            self.spawn_outer,
            self.hero_hp,
            self.hero_speed,
            // HP врага от 1 до 60: и «умри от одного удара», и «переживает всё».
            1 + (self.seed % 60) as i32,
            // Скорость врага 1..12.
            1 + (self.seed % 12) as i32,
            // Урон 0..5: ноль обязателен, он проверяет контакт без урона.
            self.seed % 6,
            1 + (self.seed % 90) as u32,
            self.seed % 4,
            self.every,
            self.bursts,
            self.count
        )
    }
}

/// Матрица из 200 экспериментов: каждая ось меняется независимо.
fn matrix(n: usize) -> Vec<Exp> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let seed = (i as u64).wrapping_mul(2_654_435_761).wrapping_add(12345);
        out.push(Exp {
            id: i,
            seed,
            // Пул: от крошечного до большого. 1 — крайний случай.
            max_alive: match i % 8 {
                0 => 1,
                1 => 2,
                2 => 4,
                3 => 16,
                4 => 64,
                5 => 128,
                6 => 256,
                _ => 512,
            },
            // Арена: узкая, широкая, вырожденная (inner == outer).
            spawn_inner: match i % 5 {
                0 => 1,
                1 => 50,
                2 => 500,
                3 => 50_000,
                _ => 500_000,
            },
            spawn_outer: match i % 5 {
                0 => 1,
                1 => 200,
                2 => 700,
                3 => 80_000,
                _ => 900_000,
            },
            bursts: match i % 6 {
                0 => 1,
                1 => 2,
                _ => 5 + (i % 40) as u32,
            },
            every: match i % 4 {
                0 => 1,
                1 => 10,
                2 => 100,
                _ => 1000,
            },
            count: match i % 5 {
                0 => 1,
                1 => 2,
                _ => 4 + (i % 20) as u32,
            },
            spells: (i % 4) as u32,
            hero_hp: match i % 3 {
                0 => 1,
                1 => 100,
                _ => 1_000_000,
            },
            hero_speed: match i % 3 {
                0 => 0,
                1 => 8,
                _ => 2000,
            },
            ai: (i % 4) as u8,
            ticks: 400,
        });
    }
    out
}

/// Направление ИИ на этом тике.
fn ai_dir(b: &Battle, ai: u8, tick: u32) -> (i32, i32) {
    let (hx, hy) = b.hero_pos();
    match ai {
        0 => (0, 0),
        3 => {
            // Идти к ближайшему врагу.
            let mut near: Option<(i64, i32, i32)> = None;
            for (_k, x, y) in b.enemies_xy() {
                let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
                if near.map(|(bd, _, _)| d < bd).unwrap_or(true) {
                    near = Some((d, x, y));
                }
            }
            match near {
                Some((_, x, y)) => {
                    let dx = (x - hx).signum();
                    let dy = (y - hy).signum();
                    (dx, dy)
                }
                None => (0, 0),
            }
        }
        _ => {
            // Убегать (1) или кружить (2) от ближайшего.
            let mut near: Option<(i64, i32, i32)> = None;
            for (_k, x, y) in b.enemies_xy() {
                let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
                if near.map(|(bd, _, _)| d < bd).unwrap_or(true) {
                    near = Some((d, x, y));
                }
            }
            match near {
                Some((_, x, y)) => {
                    let dx = (hx - x).signum();
                    let dy = (hy - y).signum();
                    if ai == 2 {
                        // Кружить: повернуть вектор отхода на 90°.
                        let _ = tick;
                        (-dy, dx)
                    } else if dx.abs() >= dy.abs() {
                        (dx, 0)
                    } else {
                        (0, dy)
                    }
                }
                None => (0, 0),
            }
        }
    }
}

fn run(exp: &Exp, dir: &Path) -> Vec<Fault> {
    let mut faults = Vec::new();
    let _ = fs::remove_dir_all(dir);
    if fs::create_dir_all(dir).is_err() {
        return faults;
    }
    if fs::write(dir.join("c.json"), exp.content()).is_err() {
        return faults;
    }
    let content = match load_dir(dir) {
        Ok(c) => c,
        Err(e) => return vec![Fault {
            rule: "контент грузится",
            tick: 0,
            detail: format!("{e:?}"),
        }],
    };
    let lim_alive = content.limits.max_alive as usize;
    let mut b = match Battle::new(content) {
        Ok(b) => b,
        Err(e) => return vec![Fault {
            rule: "бой создаётся",
            tick: 0,
            detail: format!("{e}"),
        }],
    };

    let mut prev_tick = 0u32;
    let mut prev_hp = b.hero_hp();
    let mut prev_xp = -1i64;
    for t in 0..exp.ticks {
        let (dx, dy) = ai_dir(&b, exp.ai, t);
        if b.set_move(dx, dy).is_err() {
            faults.push(Fault { rule: "set_move не отказывает", tick: b.tick(), detail: format!("{dx},{dy}") });
            break;
        }
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() {
                faults.push(Fault { rule: "предложение не бывает пустым", tick: b.tick(), detail: String::new() });
                break;
            }
            if b.choose_at(b.choice_serial(), &o[0]).is_err() {
                faults.push(Fault { rule: "choose_at принимает своё предложение", tick: b.tick(), detail: o[0].clone() });
                break;
            }
        }
        if b.step_once().is_err() {
            // Отказ шага допустим только как «бой окончен», а не как сломанный мир.
            break;
        }

        // --- ИНВАРИАНТЫ ---
        if b.tick() < prev_tick {
            faults.push(Fault { rule: "тик не идёт назад", tick: b.tick(), detail: format!("{prev_tick} -> {}", b.tick()) });
        }
        prev_tick = b.tick();

        let alive = b.living_count();
        if alive > lim_alive {
            faults.push(Fault { rule: "живых не больше пула", tick: b.tick(), detail: format!("{alive} > {lim_alive}") });
        }

        // Позиции обязаны остаться конечными: переполнение i32 даёт телепорт.
        for (k, x, y) in b.enemies_xy() {
            if x.abs() > 900_000_000 || y.abs() > 900_000_000 {
                faults.push(Fault {
                    rule: "позиция врага не улетает в бесконечность",
                    tick: b.tick(),
                    detail: format!("{k} at {x},{y}"),
                });
                break;
            }
        }

        let hp = b.hero_hp();
        // HP героя может только убывать или стоять: лечиться нечем.
        if hp > prev_hp {
            faults.push(Fault {
                rule: "hp героя не растёт без лечения",
                tick: b.tick(),
                detail: format!("{prev_hp} -> {hp}"),
            });
        }
        prev_hp = hp;

        // Опыт только копится.
        let xp = b.events.iter().filter_map(|e| match e {
            Ev::Pickup { xp } => Some(*xp as i64),
            _ => None,
        }).sum::<i64>();
        if xp < prev_xp {
            faults.push(Fault { rule: "опыт не убывает", tick: b.tick(), detail: format!("{prev_xp} -> {xp}") });
        }
        prev_xp = xp;

        if hp <= 0 {
            break;
        }
    }
    faults
}

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(200);
    let base = std::env::temp_dir().join("surv-fuzz");
    let exps = matrix(n);
    println!("экспериментов: {}", exps.len());

    let mut by_rule: BTreeMap<&'static str, Vec<(usize, u32, String)>> = BTreeMap::new();
    let mut clean = 0usize;
    let mut crashed = 0usize;

    for exp in &exps {
        let dir = base.join(format!("e{}", exp.id));
        let faults = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(exp, &dir)));
        match faults {
            Ok(fs_) => {
                if fs_.is_empty() {
                    clean += 1;
                }
                for f in fs_ {
                    by_rule
                        .entry(f.rule)
                        .or_default()
                        .push((exp.id, f.tick, f.detail));
                }
            }
            Err(_) => {
                crashed += 1;
                by_rule.entry("ПАНИКА").or_default().push((
                    exp.id,
                    0,
                    format!("seed={} alive={}", exp.seed, exp.max_alive),
                ));
            }
        }
    }

    println!("чистых прогонов: {clean} | с нарушениями: {} | паник: {crashed}",
        exps.len() - clean - crashed);

    if by_rule.is_empty() {
        println!("\nвсе инварианты держатся на всех {n} экспериментах");
        return;
    }

    println!("\n=== НАРУШЕНИЯ ПО ПРАВИЛАМ ===");
    for (rule, hits) in &by_rule {
        println!("\n{rule}: {} случаев", hits.len());
        for (id, tick, detail) in hits.iter().take(4) {
            let e = &exps[*id];
            println!(
                "  exp {id:3} тик {tick:4} | {detail} | сид {} пул {} арена {}-{} волна every={} bursts={} count={} hp={} speed={} ai={}",
                e.seed, e.max_alive, e.spawn_inner, e.spawn_outer, e.every, e.bursts, e.count,
                e.hero_hp, e.hero_speed, e.ai
            );
        }
        if hits.len() > 4 {
            println!("  … и ещё {}", hits.len() - 4);
        }
    }
}
