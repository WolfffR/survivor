// Уровень героя от опыта: порог — данные, награда — эффект из реестра.
//
// До этой механики опыт был ТОЛЬКО событием: `Ev::Pickup` уходил наружу и
// нигде не накапливался. Орбы подбирались, а прогресса за ними не было —
// игрок собирал опыт в пустоту.
//
// Проверяется не «поле прочиталось», а поведение боя:
// 1) порог наступает ровно тогда, когда опыт его перекрыл, и не раньше;
// 2) награда ступени — из реестра эффектов, а не из ветки в движке;
// 3) одна крупная пачка опыта законно поднимает сразу две ступени;
// 4) без таблицы `levels` бой играет как раньше, а опыт копится впустую;
// 5) кривая, заданная наполовину (пороги не растут, порог <= 0), — отказ
//    загрузчика с именем ступени: это опечатка в моде, а не гибкость;
// 6) прогресс переживает сейв, а ступень выше таблицы — отказ, а не обрезка.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Ev, Save, SAVE_SCHEMA};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-levels-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn battle(name: &str, body: &str) -> Battle {
    let d = scratch(name);
    fs::write(d.join("c.json"), body).unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

fn levels_events(b: &Battle) -> Vec<u32> {
    b.events
        .iter()
        .filter_map(|e| match e {
            Ev::LevelUp { level, .. } => Some(*level),
            _ => None,
        })
        .collect()
}

/// Арена, на которой опыт приходит пачкой: враги убиты разом, их орбы лежат
/// в радиусе подбора и собираются в ОДНОМ тике одной суммой. Иначе опыт
/// приходил бы по единице и «сразу две ступени» было бы не выразить.
fn batch_arena(name: &str, levels: &str, enemies: u32) -> Battle {
    let body = format!(
        r#"{{"mod":"core","seed":3,"hero":{{"hp":100,"speed":0}},
            "limits":{{"pickup_radius":200000,"spawn_inner":30000,"spawn_outer":40000}},
            {levels}
            "enemies":[{{"id":"slime","hp":5,"speed":0,"damage":0}}],
            "waves":[{{"id":"w1","at":1,"spawns":[{{"enemy":"core:slime","count":{enemies}}}]}}]}}"#
    );
    battle(name, &body)
}

#[test]
fn a_threshold_arrives_exactly_when_the_xp_covers_it() {
    // Два порога, чтобы видеть не «сработало», а «сработало на своём месте»:
    // один враг = одна орба = один опыт.
    let mut b = battle(
        "steps",
        r#"{"mod":"core","seed":3,"hero":{"hp":100,"speed":0},
            "limits":{"pickup_radius":200000,"spawn_inner":30000,"spawn_outer":40000},
            "levels":[{"at":2,"effects":[{"kind":"add_damage","amount":5}]},
                      {"at":4,"effects":[{"kind":"add_damage","amount":7}]}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"damage","amount":50}]}],
            "enemies":[{"id":"slime","hp":5,"speed":0,"damage":0}],
            "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:slime","count":6}]}]}"#,
    );
    b.run(30, None).unwrap();
    // Награды обеих ступеней применились ровно по разу: 5 + 7.
    assert_eq!(b.xp(), 6, "убито шесть, опыт — шесть");
    assert_eq!(b.level(), 2, "перекрыты оба порога, и только они");
    assert_eq!(b.bonus(), 12, "награда — сумма эффектов таблицы");
    assert_eq!(levels_events(&b), vec![1, 2], "по одному событию на ступень");
}

#[test]
fn one_big_pickup_lifts_two_levels_at_once() {
    // Регрессия на цикл вместо `if`: пачка опыта вчетверо больше шага между
    // порогами обязана дать ОБЕ награды, а не первую попавшуюся. Раньше опыт
    // приходил по единице, и потеря второй ступени была не видна.
    let mut b = batch_arena(
        "two-at-once",
        r#""levels":[{"at":1,"effects":[{"kind":"add_damage","amount":5}]},
                     {"at":3,"effects":[{"kind":"add_damage","amount":7}]}],"#,
        4,
    );
    b.step_once().unwrap(); // спавн порции на тике 1
    assert_eq!(b.living_count(), 4, "четыре врага вышли одной порцией");
    b.kill_all_for_tests();
    b.step_once().unwrap(); // reap -> четыре орбы -> один подбор на сумму 4
    assert_eq!(b.xp(), 4, "опыт пришёл одной пачкой");
    assert_eq!(b.level(), 2, "четыре опыта перекрывают пороги 1 и 3");
    assert_eq!(b.bonus(), 12, "обе награды выданы, вторая не потеряна");
    assert_eq!(levels_events(&b), vec![1, 2], "события по порядку ступеней");
}

#[test]
fn without_a_level_table_the_battle_plays_as_before() {
    // Опциональность: старые `content/*.json` играют ровно как играли, а опыт
    // копится впустую — это прежнее поведение, а не регресс.
    let mut b = batch_arena("no-table", "", 3);
    b.step_once().unwrap();
    b.kill_all_for_tests();
    b.step_once().unwrap();
    assert!(b.xp() > 0, "опыт накапливается и без таблицы");
    assert_eq!(b.level(), 0, "ступеней нет — уровень не растёт");
    assert!(levels_events(&b).is_empty(), "и событий уровня нет");
    assert_eq!(b.bonus(), 0, "награды неоткуда взять — бонус прежний");
}

#[test]
fn thresholds_that_do_not_grow_are_rejected_with_their_step() {
    // Ступень, которая не выше предыдущей, не наступит никогда: это опечатка
    // в моде. Тихо пропустить её значит спрятать награду от игрока.
    let d = scratch("bad-thresholds");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","levels":[{"at":5,"effects":[{"kind":"add_damage","amount":1}]},
                                   {"at":5,"effects":[{"kind":"add_damage","amount":2}]}]}"#,
    )
    .unwrap();
    let err = load_dir(&d).unwrap_err().to_string();
    assert!(err.contains("levels #1"), "ошибка называет ступень: {err}");
    assert!(err.contains("5"), "и оба числа: {err}");
}

#[test]
fn a_non_positive_threshold_is_rejected() {
    let d = scratch("zero-threshold");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","levels":[{"at":0,"effects":[{"kind":"add_damage","amount":1}]}]}"#,
    )
    .unwrap();
    let err = load_dir(&d).unwrap_err().to_string();
    assert!(err.contains("levels #0") && err.contains("> 0"), "{err}");
}

#[test]
fn a_level_without_effects_is_rejected_not_silently_empty() {
    let d = scratch("no-effects");
    fs::write(d.join("c.json"), r#"{"mod":"core","levels":[{"at":3}]}"#).unwrap();
    let err = load_dir(&d).unwrap_err().to_string();
    assert!(err.contains("нет effects"), "{err}");
}

#[test]
fn a_foreign_effect_in_a_level_is_rejected_with_the_step_name() {
    // Награда идёт через общий реестр, а не через ветку движка: незнакомый
    // эффект обязан падать на загрузке, а не в бою.
    let d = scratch("bad-effect");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","levels":[{"at":3,"effects":[{"kind":"teleport","amount":1}]}]}"#,
    )
    .unwrap();
    let err = load_dir(&d).unwrap_err().to_string();
    assert!(err.contains("levels #0") && err.contains("teleport"), "{err}");
}

#[test]
fn experience_and_level_survive_a_save() {
    let mut b = batch_arena(
        "save",
        r#""levels":[{"at":1,"effects":[{"kind":"add_damage","amount":5}]},
                     {"at":3,"effects":[{"kind":"add_damage","amount":7}]}],"#,
        4,
    );
    b.step_once().unwrap();
    b.kill_all_for_tests();
    b.step_once().unwrap();
    let s = Save::from_battle(&b);
    assert_eq!((s.xp, s.level), (4, 2), "прогресс попал в сейв");
    let back = Save::parse(&s.to_json(), "<память>").unwrap();
    assert_eq!((back.xp, back.level), (4, 2), "и пережил json");
    assert_eq!(back.schema, SAVE_SCHEMA);
}

#[test]
fn a_level_beyond_the_table_is_refused_not_trimmed() {
    // Сейв от контента, где ступеней было больше. Обрезать молча — значит
    // отобрать уже полученные награды и не сказать об этом.
    let d = scratch("too-high");
    let body = r#"{"mod":"core","seed":3,"hero":{"hp":100,"speed":0},
        "limits":{"pickup_radius":200000,"spawn_inner":30000,"spawn_outer":40000},
        "levels":[{"at":1,"effects":[{"kind":"add_damage","amount":5}]}],
        "enemies":[{"id":"slime","hp":5,"speed":0,"damage":0}],
        "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:slime","count":1}]}]}"#;
    fs::write(d.join("c.json"), body).unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();
    b.step_once().unwrap();
    let mut s = Save::from_battle(&b);
    s.level = 5;
    let err = match Battle::resume(load_dir(&d).unwrap(), &s.snapshot()) {
        Ok(_) => panic!("ступень выше таблицы — отказ, а не обрезка"),
        Err(e) => e,
    };
    let text = err.to_string();
    assert!(text.contains("save.level"), "ошибка называет причину: {text}");
    assert!(text.contains('5'), "и номер ступени из сейва: {text}");
}

#[test]
fn the_resumed_battle_keeps_the_level_it_had() {
    let d = scratch("resume");
    let body = r#"{"mod":"core","seed":3,"hero":{"hp":100,"speed":0},
        "limits":{"pickup_radius":200000,"spawn_inner":30000,"spawn_outer":40000},
        "levels":[{"at":1,"effects":[{"kind":"add_damage","amount":5}]},
                  {"at":3,"effects":[{"kind":"add_damage","amount":7}]}],
        "enemies":[{"id":"slime","hp":5,"speed":0,"damage":0}],
        "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:slime","count":4}]}]}"#;
    fs::write(d.join("c.json"), body).unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();
    b.step_once().unwrap();
    b.kill_all_for_tests();
    b.step_once().unwrap();
    let s = Save::from_battle(&b);
    let back = Battle::resume(load_dir(Path::new(&d)).unwrap(), &s.snapshot()).unwrap();
    assert_eq!(back.xp(), b.xp(), "опыт восстановлен");
    assert_eq!(back.level(), b.level(), "ступень восстановлена");
    assert_eq!(
        back.bonus(),
        b.bonus(),
        "награды не выдаются второй раз: бонус равен сейву, а не контенту"
    );
}
