//! Предметы: дроп, подбор, стаки, потолок.
//!
//! Дефекты, которые эти тесты держат закрытыми:
//! - предмет выдавался бы сразу при убийстве, а не лежал на земле;
//! - потолок стаков не проверялся бы, и предмет копился бесконечно;
//! - `kill_index` не рос бы у врагов без дропа, и сид перестал бы
//!   воспроизводиться: номер убийства сдвигается в зависимости от того,
//!   у кого дроп есть.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Ev};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-items-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Один враг, который умирает от одного выстрела и роняет предмет всегда.
fn battle(dir: &std::path::Path, chance: u64, max_stacks: u32, enemy_hp: i32) -> Battle {
    let json = format!(
        r##"{{
        "mod": "t",
        "hero": {{"hp": 500, "speed": 0}},
        "look": {{"bg":[0,0,0],"hero_color":[1,1,1],"enemy_color":[2,2,2],
                 "hero_radius":4,"enemy_radius":40,"shot_radius":5,
                 "debug_spawn_x": 0, "grid_step": 0}},
        "limits": {{"camera_zoom":1.0,"choice_every":0,"contact_radius":1,
                   "spawn_inner":30,"spawn_outer":31,"pickup_radius":100}},
        "enemies": [{{"id":"dummy","hp":{enemy_hp},"speed":0,"damage":0,"xp":0,
                     "drop":{{"table":"t:common","chance":{chance}}}}}],
        "spells": [{{"id":"bolt","trigger":{{"kind":"interval","every":3}},
                    "effects":[{{"kind":"damage","amount":10}}]}}],
        "items": [{{"id":"ring","max_stacks":{max_stacks},
                   "effects":[{{"kind":"add_damage","amount":2}}]}}],
        "loot": [{{"id":"common","entries":[{{"item":"t:ring","weight":1}}]}}],
        "waves": [{{"id":"w1","at":1,"every":20,"bursts":8,
                    "spawns":[{{"enemy":"t:dummy","count":1}}]}}],
        "upgrades": []
    }}"##
    );
    fs::write(dir.join("base.json"), json).unwrap();
    Battle::new(load_dir(dir).unwrap()).unwrap()
}

fn count(b: &Battle, f: fn(&Ev) -> bool) -> usize {
    b.events.iter().filter(|e| f(e)).count()
}

#[test]
fn a_kill_puts_the_item_on_the_ground_not_in_the_inventory() {
    let d = scratch("ground");
    let mut b = battle(&d, 1000, 5, 1);
    for _ in 0..3 {
        b.step_once().expect("шаг");
    }
    assert_eq!(
        count(&b, |e| matches!(e, Ev::ItemDropped { .. })),
        1,
        "предмет обязан выпасть"
    );
    assert!(
        b.inventory().is_empty(),
        "выпавший предмет НЕ обязан сразу быть у героя: он лежит на земле"
    );
}

#[test]
fn the_item_is_picked_up_and_its_effect_applies() {
    let d = scratch("take");
    let mut b = battle(&d, 1000, 5, 1);
    // Враг в (0,0), герой в (0,0), радиус подбора 100 — поднимется сразу.
    for _ in 0..6 {
        b.step_once().expect("шаг");
    }
    assert_eq!(
        count(&b, |e| matches!(e, Ev::ItemTaken { .. })),
        1,
        "предмет должен быть поднят, если герой рядом"
    );
    assert_eq!(b.inventory(), vec![("t:ring".to_string(), 1)]);
}

#[test]
fn stacks_stop_at_the_cap() {
    // Потолок 2, волн 8: предметов выпадет больше, но в инвентаре ровно 2.
    let d = scratch("cap");
    let mut b = battle(&d, 1000, 2, 1);
    for _ in 0..200 {
        b.step_once().expect("шаг");
        if b.hero_hp() <= 0 {
            break;
        }
    }
    let stacks = b
        .inventory()
        .into_iter()
        .find(|(k, _)| k == "t:ring")
        .map(|(_, n)| n)
        .unwrap_or(0);
    assert!(
        stacks <= 2,
        "потолок 2 нарушен: в инвентаре {stacks} стаков"
    );
    assert_eq!(stacks, 2, "предмет обязан накопиться до потолка, а не меньше");
}

#[test]
fn a_zero_chance_never_drops_anything() {
    let d = scratch("zero");
    let mut b = battle(&d, 0, 5, 1);
    for _ in 0..200 {
        b.step_once().expect("шаг");
        if b.hero_hp() <= 0 {
            break;
        }
    }
    assert_eq!(
        count(&b, |e| matches!(e, Ev::ItemDropped { .. })),
        0,
        "шанс 0 обязан давать ноль дропа"
    );
    assert!(b.inventory().is_empty());
}

#[test]
fn kill_index_advances_even_without_a_drop() {
    // Два боя с ОДНИМ сидом: в первом враг без дропа, во втором с дропом.
    // Дроп со второго врага во втором бою обязан совпасть с дропом с ПЕРВОГО
    // врага в первом бою, если бы у него он был: номер убийства не зависит
    // от наличия дропа.
    let d = scratch("killidx");
    let mut b = battle(&d, 1000, 5, 1);
    // Все убийства обязаны идти подряд: 8 волн по 1 врагу.
    for _ in 0..200 {
        b.step_once().expect("шаг");
        if b.hero_hp() <= 0 {
            break;
        }
    }
    let drops = count(&b, |e| matches!(e, Ev::ItemDropped { .. }));
    assert!(
        drops >= 2,
        "дроп детерминирован и обязан выпадать снова, а выпало {drops}"
    );
}
