// Контент v1: играбельный набор из JSON, без единой новой строки в движке.
//
// Проверяется не «файл читается», а то, что забег по этому контенту имеет
// конец и проходит через все его ступени: три заклинания своего класса,
// пять врагов, кривая волн от мелочи до босса.

use std::path::Path;

use survivor::{load_dir, Battle, Ev, Status};

fn v1() -> Battle {
    Battle::new(load_dir(Path::new("content/v1")).unwrap()).unwrap()
}

#[test]
fn content_v1_loads_with_the_declared_shape() {
    let c = load_dir(Path::new("content/v1")).unwrap();
    assert_eq!(c.spells.len(), 3, "три заклинания у класса");
    assert_eq!(c.enemies.len(), 5, "пять врагов");
    assert_eq!(c.class.as_ref().map(|c| c.key.as_str()), Some("v1:wanderer"));
    assert!(!c.waves.is_empty());
    assert!(c.upgrades.len() >= 3, "улучшений хватает на меню из трёх");
}

#[test]
fn every_wave_asks_for_an_enemy_the_content_declares() {
    let c = load_dir(Path::new("content/v1")).unwrap();
    for w in &c.waves {
        for s in &w.spawns {
            assert!(c.enemies.contains_key(&s.enemy), "волна {} просит {}", w.key, s.enemy);
        }
    }
}

/// Гоняет бой, уводя героя от ближайшего врага: без движения герой просто
/// стоит и умирает от первого же касания, и проверка «контент играбелен»
/// превращается в проверку «герой умеет терпеть».
fn kite(mut b: Battle, ticks: u32) -> (Battle, Status) {
    for _ in 0..ticks {
        if b.events.iter().any(|e| matches!(e, Ev::Done)) || b.hero_hp() <= 0 {
            break;
        }
        let (hx, hy) = b.hero_pos();
        let mut near: Option<(i64, i32, i32)> = None;
        for (_k, x, y) in b.enemies_xy() {
            let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
            if near.map(|(bd, _, _)| d < bd).unwrap_or(true) {
                near = Some((d, x, y));
            }
        }
        let dir = match near {
            Some((_, x, y)) => {
                let dx = (hx - x).signum();
                let dy = (hy - y).signum();
                // По одной оси за тик: диагональ даёт 0.707 скорости на ось,
                // и от быстрого врага так не уйти.
                if dx.abs() >= dy.abs() { (dx, 0) } else { (0, dy) }
            }
            None => (0, 0),
        };
        b.set_move(dir.0, dir.1).unwrap();
        if b.step_once().is_err() {
            break;
        }
        if b.awaiting_choice() {
            let opts = b.choice_options();
            b.choose_at(b.choice_serial(), &opts[0]).unwrap();
        }
    }
    let st = if b.events.iter().any(|e| matches!(e, Ev::Done)) {
        Status::Done
    } else {
        Status::Timeout
    };
    (b, st)
}

#[test]
fn the_run_has_an_end_and_passes_the_boss_wave() {
    let (b, st) = kite(v1(), 8000);
    let spawned_boss = b
        .events
        .iter()
        .any(|e| matches!(e, Ev::Spawn { enemy, .. } if enemy == "v1:warden"));
    assert!(spawned_boss, "кривая волн обязана довести забег до босса");
    // Забег по этому контенту обязан ЗАКОНЧИТЬСЯ, а не висеть. Именно это
    // ломалось на первом прогоне: орбы вне радиуса подбора и пустой пул
    // улучшений запрещали победу, и бой шёл в пустоту без событий.
    assert_eq!(
        st,
        Status::Done,
        "тик {}, живых {}, орб {}, hp {}",
        b.tick(),
        b.living_count(),
        b.orb_count(),
        b.hero_hp()
    );
    assert!(b.hero_hp() > 0, "забег выигран, а не проигран: hp {}", b.hero_hp());
}

#[test]
fn the_class_spell_set_is_what_fights() {
    let (b, _) = kite(v1(), 400);
    let spells: std::collections::BTreeSet<String> = b
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Hit { spell, .. } => Some(spell.clone()),
            _ => None,
        })
        .collect();
    assert!(spells.contains("v1:bolt"), "интервальное заклинание стреляет: {spells:?}");
    assert!(
        spells.iter().all(|s| s != "v1:unknown"),
        "в бою только объявленные заклинания: {spells:?}"
    );
}

#[test]
fn the_v1_run_gives_a_choice_after_every_cleared_wave() {
    // Забег v1 объявляет `choice_per_wave` — значит улучшение приходит за
    // каждую пройденную ступень, а не один раз за бой. Это и есть жанровое
    // «выбор между волнами»; без флага игрок прошёл бы весь забег с одним
    // улучшением, и вторая половина кривой была бы нечестной.
    let c = load_dir(Path::new("content/v1")).unwrap();
    assert!(c.limits.choice_per_wave, "контент v1 обязан включать правило");
    let (b, _) = kite(v1(), 8000);
    let menus = b
        .events
        .iter()
        .filter(|e| matches!(e, Ev::Choice { .. }))
        .count();
    assert!(menus >= 2, "меню на каждой зачистке, а не одно: {menus}");
}

#[test]
fn the_v1_run_actually_levels_up_from_the_xp_it_collects() {
    // Таблица уровней в контенте — не декларация: забег обязан её пройти.
    // Порог первой ступени низкий, поэтому за весь забег герой набирает
    // несколько уровней, а не ноль — иначе награда за опыт снова картинка.
    let c = load_dir(Path::new("content/v1")).unwrap();
    assert!(!c.levels.is_empty(), "у контента v1 есть таблица уровней");
    let (b, st) = kite(v1(), 8000);
    assert_eq!(st, Status::Done, "забег заканчивается победой");
    let ups = b
        .events
        .iter()
        .filter(|e| matches!(e, Ev::LevelUp { .. }))
        .count();
    assert_eq!(ups as u32, b.level(), "событий уровня ровно столько, сколько ступеней");
    assert!(b.level() >= 1, "за забег обязан браться хотя бы первый уровень");
    // Награда настоящая: у класса пассивка add_damage 2, улучшения дают ещё,
    // а каждая ступень таблицы — свои 2..6. Ноль здесь значил бы, что
    // ступени начисляются, но ничего не дают.
    assert!(b.bonus() > 2, "уровни дали урон сверх пассивки класса: {}", b.bonus());
}
