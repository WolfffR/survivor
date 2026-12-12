//! Летящий снаряд: урон только при попадании.
//!
//! Критерий готово (тимлид Opus, оба ответа сошлись): в тик выстрела снаряд
//! виден у героя и урона нет; на середине полёта урона ещё нет; на тике
//! касания — ровно один удар, снаряд исчезает; не долетел — снаряд умирает
//! по ttl, урона нет вовсе.
//!
//! Почему интервал большой: первый выстрел интервального заклинания идёт на
//! тике, равном `every` (при создании `next = every`). Интервал 3 стрелял бы
//! очередью, и «ровно один удар» стало бы непроверяемым — тест ловил бы
//! эффект очереди, а не полёта.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-proj-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Контент: герой стоит в (0,0), один враг в x=60, одно заклинание со снарядом.
///
/// `debug_spawn_x` задаёт позицию врага точно: кольцо спавна в этих тестах —
/// лишняя переменная. `contact_radius: 1` убирает контактный урон, чтобы hp
/// менялся ТОЛЬКО от снаряда — иначе тест не отличит одно от другого.
fn battle(
    dir: &std::path::Path,
    speed: i32,
    ttl: u32,
    every: u32,
    enemy_speed: i32,
) -> Battle {
    let json = format!(
        r##"{{
        "mod": "t",
        "hero": {{"hp": 100, "speed": 0}},
        "look": {{"bg":[0,0,0],"hero_color":[1,1,1],"enemy_color":[2,2,2],
                  "hero_radius":4,"enemy_radius":4,"shot_radius":1,
                  "debug_spawn_x": 60, "grid_step": 0}},
        "limits": {{"camera_zoom":1.0,"choice_every":0,"contact_radius":1}},
        "enemies": [{{"id":"dummy","hp":100,"speed":{enemy_speed},"damage":0}}],
        "spells": [{{"id":"bolt","trigger":{{"kind":"interval","every":{every}}},
                    "projectile":{{"speed":{speed},"ttl":{ttl}}},
                    "effects":[{{"kind":"damage","amount":10}}]}}],
        "waves": [{{"id":"w1","at":1,"every":1,"bursts":1,
                    "spawns":[{{"enemy":"t:dummy","count":1}}]}}],
        "upgrades": []
    }}"##
    );
    fs::write(dir.join("base.json"), json).unwrap();
    Battle::new(load_dir(dir).unwrap()).unwrap()
}

fn enemy_hp(b: &Battle) -> Option<i32> {
    // `living` отдаёт (ключ, hp, скорость, множитель, до_тика). HP — ВТОРЫМ.
    b.living().first().map(|e| e.1)
}

#[test]
fn a_projectile_flies_then_hits_exactly_once() {
    // every=60: первый выстрел на тике 60, следующий на 120 — за прогон
    // ровно один снаряд. Скорость 10, цель на 60: полёт ~6 тиков.
    let d = scratch("fly");
    let mut b = battle(&d, 10, 500, 60, 0);

    for _ in 0..59 {
        b.step_once().expect("шаг");
    }
    assert_eq!(b.projectile_count(), 0, "до выстрела снарядов быть не должно");
    assert_eq!(enemy_hp(&b), Some(100), "до выстрела урона быть не может");

    // Тик 60: снаряд рождается у героя. Урона ещё нет.
    b.step_once().expect("шаг");
    assert_eq!(b.tick(), 60);
    assert_eq!(
        b.projectile_count(),
        1,
        "на тике выстрела снаряд обязан появиться в мире"
    );
    assert_eq!(
        enemy_hp(&b),
        Some(100),
        "в тик выстрела урон не проходит — снаряд в начале пути"
    );
    let birth = b.projectiles_xy();
    assert_eq!(
        birth,
        vec![(0, 0)],
        "снаряд рождается у героя, а не у цели: {birth:?}"
    );

    // Середина полёта: сдвинулся, урона нет.
    for _ in 0..3 {
        b.step_once().expect("шаг");
    }
    let mid = b.projectiles_xy();
    assert_eq!(mid.len(), 1, "снаряд обязан ещё лететь");
    assert!(
        mid[0].0 > 0 && mid[0].0 < 60,
        "на середине пути снаряд между героем и целью: {mid:?}"
    );
    assert_eq!(enemy_hp(&b), Some(100), "на середине полёта урона нет");

    // Долёт: ровно один удар и снаряд исчез.
    for _ in 0..15 {
        b.step_once().expect("шаг");
        if b.projectile_count() == 0 {
            break;
        }
    }
    assert_eq!(
        b.projectile_count(),
        0,
        "после попадания снаряд обязан исчезнуть"
    );
    assert_eq!(
        enemy_hp(&b),
        Some(90),
        "урон 10 обязан пройти ровно один раз"
    );

    // До второго выстрела (тик 120) попаданий больше нет.
    for _ in 0..30 {
        b.step_once().expect("шаг");
    }
    assert_eq!(enemy_hp(&b), Some(90), "второго удара быть не должно");
}

#[test]
fn a_projectile_that_cannot_reach_dies_by_ttl() {
    // Скорость 1, ttl 3, цель на 60: снаряд проходит ~3 единицы и умирает.
    // Интервал 20 больше ttl намеренно: если стрелять чаще, чем снаряд живёт,
    // в мире ВСЕГДА будет хотя бы один — и проверка «не копятся» ничего не
    // значит. Последний выстрел на тике 40, он умирает на 43, смотрим на 45.
    let d = scratch("ttl");
    let mut b = battle(&d, 1, 3, 20, 0);
    for _ in 0..45 {
        b.step_once().expect("шаг");
    }
    assert_eq!(enemy_hp(&b), Some(100), "не долетел — урона быть не может");
    assert_eq!(
        b.projectile_count(),
        0,
        "снаряды обязаны умирать по ttl, а не копиться в мире"
    );
}

#[test]
fn a_projectile_never_hits_the_one_who_fired_it() {
    // Дефект, найденный первым прогоном: герой тоже в Pos+Hp и стоит ровно
    // на дуле, поэтому снаряд наносил урон СТРЕЛКУ на первом тике и не летел
    // вовсе. Тест держит это закрытым.
    let d = scratch("self");
    let mut b = battle(&d, 10, 500, 5, 0);
    let hp_before = b.hero_hp();
    for _ in 0..80 {
        b.step_once().expect("шаг");
    }
    assert_eq!(
        b.hero_hp(),
        hp_before,
        "герой не должен получать урон от собственных снарядов"
    );
}
