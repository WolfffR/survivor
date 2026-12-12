// Кривая волн: волна из JSON приходит порциями по расписанию, а не одним залпом.
//
// Три вещи, без которых «бюджет волны приходит по тикам» — только обещание:
// 1) порция выходит ровно на своём тике (не раньше, не позже);
// 2) бюджет за весь поток ровно тот, что объявлен в JSON, и ни один враг
//    не спавнится дважды (отметка срабатывания, а не повторное условие);
// 3) победа — это конец ПОТОКА, а не первая порция: бой не объявляется
//    выигранным, пока последняя порция не вышла и поле не опустело.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Ev, Status};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-waves-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn battle(name: &str, body: &str) -> Battle {
    let d = scratch(name);
    fs::write(d.join("c.json"), body).unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

fn battle_err(name: &str, body: &str) -> String {
    let d = scratch(name);
    fs::write(d.join("c.json"), body).unwrap();
    load_dir(&d).unwrap_err().to_string()
}

/// Прогон по одному шагу с записью числа живых после каждого тика.
/// Так видно, на каком тике пришла порция.
fn alive_after_each_tick(b: &mut Battle, ticks: u32) -> Vec<usize> {
    let mut out = Vec::new();
    for _ in 0..ticks {
        b.step_once().unwrap();
        out.push(b.living_count());
    }
    out
}

const SLOW: &str = r#"{"id":"slime","hp":100000,"speed":0}"#;

#[test]
fn a_stream_wave_comes_in_bursts_on_its_own_ticks() {
    let mut b = battle(
        "bursts",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "enemies":[{SLOW}],
                "waves":[{{"id":"w1","at":2,"every":3,"bursts":3,
                           "spawns":[{{"enemy":"core:slime","count":2}}]}}]}}"#
        ),
    );
    let alive = alive_after_each_tick(&mut b, 12);
    // Порции на тиках 2, 5, 8 — по два врага.
    assert_eq!(alive[0], 0, "тик 1: потока ещё нет");
    assert_eq!(alive[1], 2, "тик 2: первая порция");
    assert_eq!(alive[2], 2, "тик 3: между порциями ничего не происходит");
    assert_eq!(alive[4], 4, "тик 5: вторая порция");
    assert_eq!(alive[7], 6, "тик 8: третья порция");
    assert_eq!(alive[11], 6, "тик 12: поток кончился, новых врагов нет");
}

#[test]
fn a_stream_wave_spawns_its_budget_exactly_once() {
    // Ловушка, в которую уже попадали на волне с `at`: без отметки
    // «порция вышла» условие `tick >= at` истинно каждый тик, и поток
    // превращается в фонтан. Здесь бюджет обязан совпасть ровно.
    let mut b = battle(
        "budget",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "enemies":[{SLOW}],
                "waves":[{{"id":"w1","at":1,"every":2,"bursts":4,
                           "spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    b.run(40, None).unwrap();
    let spawned = b.events.iter().filter(|e| matches!(e, Ev::Spawn { .. })).count();
    assert_eq!(spawned, 4, "четыре порции по одному врагу — ровно 4 спавна");
    assert_eq!(b.living_count(), 4, "все четыре живы и никто не задвоился");
}

#[test]
fn a_wave_without_every_still_comes_in_one_burst() {
    // Поле опциональное: нет `every` — прежнее поведение, один залп.
    // Двадцать уже сданных тестов опираются на это, и оно не должно меняться.
    let mut b = battle(
        "single",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "enemies":[{SLOW}],
                "waves":[{{"id":"w1","at":3,
                           "spawns":[{{"enemy":"core:slime","count":3}}]}}]}}"#
        ),
    );
    let alive = alive_after_each_tick(&mut b, 10);
    assert_eq!(alive[1], 0, "тик 2: рано");
    assert_eq!(alive[2], 3, "тик 3: весь залп сразу");
    assert_eq!(alive[9], 3, "тик 10: больше никто не приходит");
}

#[test]
fn a_pause_does_not_eat_the_wave_budget() {
    // Пауза тик не двигает — значит поток и не должен «проскочить» свои порции.
    // Снимаем паузу и получаем ровно ту порцию, которая была следующей,
    // а не пачку пропущенных и не потерянный бюджет.
    let mut b = battle(
        "pause",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "enemies":[{SLOW}],
                "waves":[{{"id":"w1","at":1,"every":5,"bursts":3,
                           "spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    b.run(1, None).unwrap();
    assert_eq!(b.living_count(), 1, "тик 1: первая порция");
    b.set_paused(true);
    for _ in 0..30 {
        b.step_once().unwrap();
    }
    assert_eq!(b.tick(), 1, "на паузе тик стоит");
    assert_eq!(b.living_count(), 1, "на паузе поток стоит");
    b.set_paused(false);
    b.run(6, None).unwrap();
    assert_eq!(b.tick(), 6, "после паузы бой идёт с того же номера");
    assert_eq!(b.living_count(), 2, "тик 6: ровно вторая порция, без пачки");
    b.run(60, None).unwrap();
    assert_eq!(b.living_count(), 3, "третья порция — и ни одной сверх бюджета");
}

#[test]
fn the_battle_is_won_only_after_the_last_burst() {
    // Победа на расписании — конец потока, а не пустое поле между порциями.
    // Врагов убивает собственная пушка, поэтому поле между порциями честно чисто.
    let mut b = battle(
        "win",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "enemies":[{{"id":"slime","hp":10,"speed":0}}],
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1}},
                            "effects":[{{"kind":"damage","amount":1000}}]}}],
                "waves":[{{"id":"w1","at":1,"every":4,"bursts":3,
                           "spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    // Тик 2: первая порция уже убита, впереди ещё две — это не победа.
    b.run(2, None).unwrap();
    assert_eq!(b.living_count(), 0, "поле чисто перед второй порцией");
    assert_ne!(
        b.run(3, None).unwrap(),
        Status::Done,
        "поле пусто, но поток не кончился — победы нет"
    );
    let status = b.run(80, None).unwrap();
    assert_eq!(status, Status::Done, "все порции вышли и поле чисто — победа");
    let spawned = b.events.iter().filter(|e| matches!(e, Ev::Spawn { .. })).count();
    assert_eq!(spawned, 3, "победили ровно после трёх порций, не после первой");
}

#[test]
fn a_stream_without_at_is_rejected_with_its_key() {
    let err = battle_err(
        "no-at",
        &format!(
            r#"{{"mod":"core","enemies":[{SLOW}],
                "waves":[{{"id":"w1","every":3,"bursts":2,
                           "spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    assert!(err.contains("every требует at"), "{err}");
    assert!(err.contains("core:w1"), "ошибка обязана назвать волну: {err}");
}

#[test]
fn bursts_without_every_is_rejected_with_its_key() {
    let err = battle_err(
        "no-every",
        &format!(
            r#"{{"mod":"core","enemies":[{SLOW}],
                "waves":[{{"id":"w1","at":1,"bursts":2,
                           "spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    assert!(err.contains("bursts требует every"), "{err}");
    assert!(err.contains("core:w1"), "{err}");
}

#[test]
fn every_zero_and_bursts_zero_are_rejected() {
    let every = battle_err(
        "every-0",
        &format!(
            r#"{{"mod":"core","enemies":[{SLOW}],
                "waves":[{{"id":"w1","at":1,"every":0,"bursts":2,
                           "spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    assert!(every.contains("every должен быть > 0"), "{every}");

    let bursts = battle_err(
        "bursts-0",
        &format!(
            r#"{{"mod":"core","enemies":[{SLOW}],
                "waves":[{{"id":"w1","at":1,"every":1,"bursts":0,
                           "spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    assert!(bursts.contains("bursts должен быть > 0"), "{bursts}");
}

#[test]
fn two_streams_overlap_in_time_and_do_not_wait_for_each_other() {
    // Волны на расписании не ждут зачистки: поток w2 идёт параллельно w1.
    let mut b = battle(
        "overlap",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "enemies":[{{"id":"slime","hp":100000,"speed":0}},
                           {{"id":"bat","hp":100000,"speed":0}}],
                "waves":[{{"id":"w1","at":1,"every":2,"bursts":2,
                           "spawns":[{{"enemy":"core:slime","count":1}}]}},
                         {{"id":"w2","at":2,"every":2,"bursts":2,
                           "spawns":[{{"enemy":"core:bat","count":1}}]}}]}}"#
        ),
    );
    b.run(10, None).unwrap();
    let slimes = b.events.iter().filter(|e| matches!(e, Ev::Spawn { enemy, .. } if enemy == "core:slime")).count();
    let bats = b.events.iter().filter(|e| matches!(e, Ev::Spawn { enemy, .. } if enemy == "core:bat")).count();
    assert_eq!((slimes, bats), (2, 2), "обе волны отработали свой бюджет, не дожидаясь зачистки");
}

#[test]
fn a_stream_beyond_the_alive_pool_waits_instead_of_killing_the_run() {
    // Пул фиксированного размера: живых не больше предела, НО поток из 5 порций
    // по 2 при пределе 4 не убивает бой. Раньше это был `Err` «пул не растёт»,
    // и на живом контенте (4 волны, 545 врагов, предел 128) забег умирал
    // навсегда на тике 3135 — в логе телефона `drawArgb код 6`, после которого
    // Java-цикл вставал. Теперь лишние враги ждут в `spawn_queue` и выходят
    // по мере зачистки: иначе последние порции терялись без следа.
    let d = scratch("pool");
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","limits":{{"max_alive":4}},"hero":{{"hp":100000,"speed":0}},
                "enemies":[{SLOW}],
                "waves":[{{"id":"w1","at":1,"every":1,"bursts":5,
                           "spawns":[{{"enemy":"core:slime","count":2}}]}}]}}"#
        ),
    )
    .unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();
    // Бой обязан ЕХАТЬ, а не падать; предел пула соблюдается на каждом тике.
    // Враги неубиваемые (hp 100000, speed 0), поэтому пул освобождаем вручную —
    // проверяется именно доспавн из очереди, а не урон.
    for _ in 0..60 {
        b.step_once().expect("переполнение пула не должно ронять бой");
        assert!(
            b.living_count() <= 4,
            "живых {} больше предела 4 — контракт пула нарушен",
            b.living_count()
        );
        b.kill_all_for_tests();
    }
    // Никто не потерян: весь поток рано или поздно вышел на арену.
    let spawned = b
        .events
        .iter()
        .filter(|e| matches!(e, Ev::Spawn { .. }))
        .count();
    assert_eq!(spawned, 10, "весь поток обязан выйти, потеряно {}", 10 - spawned);
}