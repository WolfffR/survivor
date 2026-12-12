// Куда стреляет автоатака, когда герой уехал.
//
// `nearest_living()` считал расстояние до героя от НАЧАЛА КООРДИНАТ:
// `pos.x² + pos.y²`. Пока герой стоит на (0,0), это верно. Как только он
// поехал — выстрел уходит в врага, ближайшего к центру мира, а не к игроку.
//
// Правило из скилла: как только герой поехал, любая проверка «рядом»
// считается от его позиции.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Ev};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-target-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// `seed: 0` — фиксированная раскладка: враги встают в `(80000, n*5000)`,
/// где `n` — номер врага в волне. Два разных врага в одной волне дают ровно
/// две известные точки: `core:anchor` в (80000, 0) и `core:far` в (80000, 5000).
/// Ключи РАЗНЫЕ — иначе сравнение «в кого попали» ничего не различает и тест
/// зеленеет на сломанном коде (на этом первая версия и попалась).
/// Тогда «ближайший к (0,0)» — anchor, а «ближайший к герою на y=50000» — far.
fn two_fixed_targets(name: &str) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":5000},
            "limits":{"contact_radius":1,"pickup_radius":1},
            "enemies":[{"id":"anchor","hp":1000,"speed":0},
                       {"id":"far","hp":1000,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:anchor","count":1},
                                        {"enemy":"core:far","count":1}]}]}"#,
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

#[test]
fn the_shot_goes_to_the_enemy_nearest_the_hero_not_the_world_origin() {
    let mut b = two_fixed_targets("hero-moved");
    let mut pos = b.enemies_xy();
    assert_eq!(pos.len(), 2, "две цели на поле: {pos:?}");
    pos.sort_by_key(|(_, _, y)| *y);
    let (near_origin, _, _) = pos[0].clone(); // y = 0
    let (near_hero, _, _) = pos[1].clone(); // y = 5000

    // Герой уходит по +y далеко за обе цели: ближе к нему теперь вторая.
    for _ in 0..20 {
        b.set_move(0, 1).unwrap();
        b.step_once().unwrap();
    }
    let (_, hy) = b.hero_pos();
    assert!(hy > 5000, "герой обязан уехать за обе цели: y = {hy}");

    b.events.clear();
    b.step_once().unwrap();
    let hit = b
        .events
        .iter()
        .find_map(|e| match e {
            Ev::Hit { target, .. } => Some(target.clone()),
            _ => None,
        })
        .expect("выстрел обязан быть");
    assert_eq!(
        hit, near_hero,
        "герой на y={hy}: рядом {near_hero}, у начала координат {near_origin}, попали в {hit}"
    );
}

#[test]
fn the_shot_still_goes_to_the_nearest_when_the_hero_stands_still() {
    // Обратная сторона: на (0,0) выбор не должен поехать. Если «рядом»
    // начнут считать от чего-то другого (героя плюс смещение, центра кадра),
    // этот тест упадёт.
    let mut b = two_fixed_targets("hero-still");
    let mut pos = b.enemies_xy();
    pos.sort_by_key(|(_, _, y)| *y);
    let (near_origin, _, _) = pos[0].clone();

    b.events.clear();
    b.step_once().unwrap();
    let hit = b
        .events
        .iter()
        .find_map(|e| match e {
            Ev::Hit { target, .. } => Some(target.clone()),
            _ => None,
        })
        .expect("выстрел обязан быть");
    assert_eq!(hit, near_origin, "стоя на месте, стреляем в ближайшего к герою");
}
