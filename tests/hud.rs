//! HUD: экран получает hp, потолок, опыт, порог и уровень.
//!
//! Дефект был в том, что старый `state` отдавал 7 чисел БЕЗ максимума hp и
//! без порога опыта. Полоса здоровья без знаменателя не рисуется, полоса
//! опыта — тоже, уровень не показывается вовсе. Игра выглядела как «кружок
//! в пустоте», и владелец справедливо назвал её неиграбельной.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-hud-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn battle(dir: &std::path::Path) -> Battle {
    let json = r##"{
        "mod": "t",
        "hero": {"hp": 100, "speed": 0},
        "look": {"bg":[0,0,0],"hero_color":[1,1,1],"enemy_color":[2,2,2],
                 "hero_radius":4,"enemy_radius":40,"shot_radius":5,
                 "debug_spawn_x": 0, "grid_step": 0},
        "limits": {"camera_zoom":1.0,"choice_every":0,"contact_radius":1,
                   "spawn_inner":30,"spawn_outer":31},
        "enemies": [{"id":"dummy","hp":1,"speed":0,"damage":0,"xp":5}],
        "spells": [{"id":"bolt","trigger":{"kind":"interval","every":5},
                    "effects":[{"kind":"damage","amount":1}]}],
        "levels": [{"id":"l1","at":5,"effects":[{"kind":"add_hp","amount":20}]},
                   {"id":"l2","at":100,"effects":[{"kind":"add_hp","amount":20}]}],
        "waves": [{"id":"w1","at":1,"every":10,"bursts":30,
                   "spawns":[{"enemy":"t:dummy","count":1}]}],
        "upgrades": [{"id":"sharp","effects":[{"kind":"add_damage","amount":5}]}]
    }"##;
    fs::write(dir.join("base.json"), json).unwrap();
    Battle::new(load_dir(dir).unwrap()).unwrap()
}

#[test]
fn hud_reports_hp_against_a_maximum() {
    let d = scratch("max");
    let b = battle(&d);
    let (hp, hp_max, _, _, _) = b.hud();
    assert_eq!(hp, 100, "стартовый hp из контента");
    assert_eq!(hp_max, 100, "потолок равен стартовому hp");
    assert!(
        hp_max >= hp,
        "потолок не может быть меньше текущего hp: {hp} при потолке {hp_max}"
    );
}

#[test]
fn hud_reports_the_next_level_threshold() {
    let d = scratch("next");
    let b = battle(&d);
    let (_, _, xp, xp_next, level) = b.hud();
    assert_eq!(level, 0, "старт с нулевой ступени");
    assert_eq!(xp, 0, "опыта в начале нет");
    assert_eq!(xp_next, 5, "порог первой ступени из контента");
    assert!(
        xp_next > xp,
        "порог обязан быть впереди накопленного, иначе полоса опыта пустая"
    );
}

#[test]
fn a_health_upgrade_raises_the_maximum_not_just_the_current_hp() {
    // «Здоровье +20» в жанре значит больше ЗАПАСА. Раньше `add_hp` поднимал
    // только текущий hp, и на полном здоровье улучшение было бесполезно —
    // а игрок берёт его именно на полном.
    let d = scratch("ups");
    let mut b = battle(&d);
    let (_, max_before, _, _, _) = b.hud();
    // Набираем опыт до первой ступени.
    for _ in 0..100 {
        b.step_once().expect("шаг");
        if b.level() >= 1 {
            break;
        }
    }
    assert_eq!(b.level(), 1, "первая ступень обязана взяться от опыта за убийства");
    let (hp, max_after, _, _, _) = b.hud();
    assert_eq!(
        max_after,
        max_before + 20,
        "потолок обязан вырасти на величину улучшения"
    );
    assert!(
        hp <= max_after,
        "текущий hp не может превышать потолок: {hp} при {max_after}"
    );
}

#[test]
fn the_hud_never_reports_a_zero_denominator() {
    // Полоса делит на максимум и на порог. Ноль там — деление на ноль в
    // отрисовке, то есть серый экран вместо HUD.
    let d = scratch("zero");
    let b = battle(&d);
    let (_, hp_max, _, xp_next, _) = b.hud();
    assert!(hp_max > 0, "потолок hp не может быть нулём");
    assert!(xp_next > 0 || b.level() > 0, "порог опыта не может быть нулём на старте");
}
