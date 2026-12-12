// Цель для заклинаний внутри одного тика.
//
// Раньше `nearest_living()` звался НА КАЖДОЕ заклинание: O(N) на выстрел.
// При 64 заклинаниях и 10k врагов тик стоил 1643 мкс (`SPELLS=64
// cargo run --release --example prof_spells`). Теперь цель кэшируется на тик
// и пересчитывается только когда она погибла.
//
// Кэш обязан сохранить ровно ту семантику, что была у повторного вызова:
// **убитый враг не получает второе заклинание**. Врага, убитого первым
// заклинанием, `reap()` ещё не убрал (он зовётся позже), поэтому «жив ли»
// нужно проверять явно — иначе второе заклинание бьёт труп, и урон уходит
// в пустоту.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Ev};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-spelltarget-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Две цели в известных точках (`seed: 0` — фиксированная раскладка):
/// `core:near` в (80000, 0), `core:far` в (80000, 5000).
/// Ближняя умирает от первого удара (hp 10 при уроне 10), дальняя — нет.
/// `contact_radius: 1` держит контактный урон в стороне: враги стоят далеко.
fn two_targets(name: &str, near_hp: i32, second_spell_damage: i32) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "limits":{{"contact_radius":1,"pickup_radius":1}},
                "enemies":[{{"id":"near","hp":{near_hp},"speed":0}},
                           {{"id":"far","hp":1000,"speed":0}}],
                "spells":[
                  {{"id":"first","trigger":{{"kind":"interval","every":1}},
                    "effects":[{{"kind":"damage","amount":10}}]}},
                  {{"id":"second","trigger":{{"kind":"interval","every":1}},
                    "effects":[{{"kind":"damage","amount":{second_spell_damage}}}]}}
                ],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:near","count":1}},
                                             {{"enemy":"core:far","count":1}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

fn hits(b: &Battle) -> Vec<(String, String, i32)> {
    b.events
        .iter()
        .filter_map(|e| match e {
            Ev::Hit { spell, target, damage, .. } => {
                Some((spell.clone(), target.clone(), *damage))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_second_spell_of_the_tick_hits_the_next_living_enemy_not_the_corpse() {
    let mut b = two_targets("next-living", 10, 7);
    b.events.clear();
    b.step_once().unwrap();

    let got = hits(&b);
    assert_eq!(got.len(), 2, "оба заклинания обязаны выстрелить: {got:?}");
    let killed = got
        .iter()
        .find(|(_, target, _)| target == "core:near")
        .expect("первый удар обязан достать ближнюю цель");
    assert_eq!(killed.2, 10, "ближняя цель получает полный урон первого: {got:?}");
    let second = got
        .iter()
        .find(|(spell, _, _)| spell == "core:second")
        .expect("второе заклинание тоже стреляет");
    assert_eq!(
        second.1, "core:far",
        "первая цель убита — второе заклинание обязано уйти в следующую живую: {got:?}"
    );
}

#[test]
fn both_spells_hit_the_same_enemy_while_it_survives() {
    // Обратная сторона кэша: пока цель жива, повторный проход по миру дал бы
    // ту же цель (позиции внутри тика не меняются). Значит оба удара уходят
    // в одного врага — кэш не имеет права «раздавать» цели по очереди.
    let mut b = two_targets("same-enemy", 100, 1);
    b.events.clear();
    b.step_once().unwrap();

    let got = hits(&b);
    let into_near: Vec<_> = got.iter().filter(|(_, target, _)| target == "core:near").collect();
    assert_eq!(
        into_near.len(),
        2,
        "живая ближняя цель получает оба заклинания: {got:?}"
    );
    assert!(
        got.iter().all(|(_, target, _)| target != "core:far"),
        "дальняя цель не должна достаться, пока ближняя жива: {got:?}"
    );
}

#[test]
fn after_the_target_dies_the_cache_recomputes_inside_the_same_tick() {
    // Три цели: умирает первая, вторая достаётся второму заклинанию, третья —
    // третьему. Так видно, что пересчёт идёт, а не «один раз на тик с промахом».
    let d = scratch("three");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"contact_radius":1,"pickup_radius":1},
            "enemies":[{"id":"a","hp":5,"speed":0},
                       {"id":"b","hp":5,"speed":0},
                       {"id":"c","hp":1000,"speed":0}],
            "spells":[
              {"id":"s1","trigger":{"kind":"interval","every":1},"effects":[{"kind":"damage","amount":5}]},
              {"id":"s2","trigger":{"kind":"interval","every":1},"effects":[{"kind":"damage","amount":5}]},
              {"id":"s3","trigger":{"kind":"interval","every":1},"effects":[{"kind":"damage","amount":5}]}
            ],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:a","count":1},
                                         {"enemy":"core:b","count":1},
                                         {"enemy":"core:c","count":1}]}]}"#,
    )
    .unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();
    b.events.clear();
    b.step_once().unwrap();

    let got = hits(&b);
    let targets: Vec<&str> = got.iter().map(|(_, t, _)| t.as_str()).collect();
    assert_eq!(
        targets,
        vec!["core:a", "core:b", "core:c"],
        "каждое заклинание бьёт ближайшего ЖИВОГО по порядку: {got:?}"
    );
}
