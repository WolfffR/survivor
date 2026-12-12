// Класс как данные: стартовые статы, набор заклинаний, пассивки.
//
// Требование плана (пункт 5): класс — строка контента, а не ветка в движке,
// и число классов не ограничено. Проверяемое свойство: один и тот же бинарь
// на другом JSON играет другой класс без пересборки, а класс, заданный
// наполовину (битая ссылка, hp <= 0), отвергается загрузчиком с именем.
//
// Второе, не менее важное: старый контент без классов обязан играть ровно
// как раньше — иначе новый шаг роняет все сданные фикстуры.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use std::process::Command;

use survivor::{load_dir, Battle, Ev};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-class-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn battle(name: &str, body: &str) -> Battle {
    let d = scratch(name);
    fs::write(d.join("c.json"), body).unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

fn load_err(name: &str, body: &str) -> String {
    let d = scratch(name);
    fs::write(d.join("c.json"), body).unwrap();
    load_dir(&d).unwrap_err().to_string()
}

const SLIME: &str = r#"{"id":"slime","hp":100000,"speed":0}"#;

/// Два интервальных заклинания с разным уроном: по событиям видно, какое
/// из них реально живёт в бою.
const TWO_SPELLS: &str = r#"
    "spells":[
      {"id":"bolt","trigger":{"kind":"interval","every":1},
       "effects":[{"kind":"damage","amount":7}]},
      {"id":"spark","trigger":{"kind":"interval","every":1},
       "effects":[{"kind":"damage","amount":3}]}
    ],
"#;

#[test]
fn class_stats_beat_the_hero_block() {
    // Класс задаёт забег, `hero` — общий дефолт мира. Класс главнее:
    // иначе выбор класса ничего не меняет, кроме картинки.
    let b = battle(
        "stats",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":5}},
                "classes":[{{"id":"tank","hp":250,"speed":40}}],
                "class":"core:tank",
                "enemies":[{SLIME}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    assert_eq!(b.hero_hp(), 250, "hp класса, а не из hero");
    assert_eq!(b.hero_speed(), 40, "speed класса, а не из hero");
    assert_eq!(b.class_key(), Some("core:tank"));
}

#[test]
fn class_without_hero_block_still_defines_a_playable_hero() {
    // Ни `hero`, ни дефолта не должно хватать, чтобы класс не работал.
    let b = battle(
        "no-hero",
        &format!(
            r#"{{"mod":"core",
                "classes":[{{"id":"runner","hp":33,"speed":77}}],
                "class":"core:runner",
                "enemies":[{SLIME}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    assert_eq!((b.hero_hp(), b.hero_speed()), (33, 77));
}

#[test]
fn class_spell_list_narrows_what_the_battle_casts() {
    // Стартовый набор — это правило игры, а не подсказка: заклинание вне
    // набора в бою не живёт вовсе, хотя в контенте оно есть.
    let only_bolt = battle(
        "narrow",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                {TWO_SPELLS}
                "classes":[{{"id":"mage","spells":["core:bolt"]}}],
                "class":"core:mage",
                "enemies":[{SLIME}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    let mut b = only_bolt;
    b.run(6, None).unwrap();
    let hits: Vec<i32> = b
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Hit { damage, .. } => Some(*damage),
            _ => None,
        })
        .collect();
    assert!(!hits.is_empty(), "бой обязан состояться, иначе тест пустой");
    assert!(
        hits.iter().all(|d| *d == 7),
        "класс с одним core:bolt не должен кастовать core:spark: {hits:?}"
    );
}

#[test]
fn class_without_spell_list_keeps_every_content_spell() {
    // Обратная сторона: пустой набор — не «ничего», а прежнее поведение.
    let mut b = battle(
        "all-spells",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                {TWO_SPELLS}
                "classes":[{{"id":"all","hp":120}}],
                "class":"core:all",
                "enemies":[{SLIME}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    b.run(6, None).unwrap();
    let damages: std::collections::BTreeSet<i32> = b
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Hit { damage, .. } => Some(*damage),
            _ => None,
        })
        .collect();
    assert!(
        damages.contains(&7) && damages.contains(&3),
        "без списка класс играет все заклинания контента, а не один: {damages:?}"
    );
}

#[test]
fn content_without_class_plays_exactly_as_before() {
    // Старые `content/*.json` не знают про классы и не должны потрогать шаг.
    let mut b = battle(
        "legacy",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":5}},
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1}},
                            "effects":[{{"kind":"damage","amount":7}}]}}],
                "enemies":[{SLIME}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    assert_eq!(b.class_key(), None);
    assert_eq!((b.hero_hp(), b.hero_speed()), (100, 5));
    b.run(4, None).unwrap();
    assert!(
        b.events.iter().any(|e| matches!(e, Ev::Hit { damage, .. } if *damage == 7)),
        "заклинание из контента без класса обязано стрелять"
    );
}

#[test]
fn class_passives_are_applied_before_the_first_spawn() {
    // Пассивка — тот же реестр эффектов, применённый к герою на старте.
    // Проверяем ДО первого тика: если пассивка применяется позже, первый
    // удар пойдёт без бонуса, и игрок этого не увидит — кроме цифры урона.
    let mut b = battle(
        "passive",
        &format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "classes":[{{"id":"sharper","passives":[{{"kind":"add_damage","amount":5}}]}}],
                "class":"core:sharper",
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1}},
                            "effects":[{{"kind":"damage","amount":10}}]}}],
                "enemies":[{SLIME}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    );
    assert_eq!(b.bonus(), 5, "пассивка обязана быть на герое до первого тика");
    b.step_once().unwrap();
    let first = b
        .events
        .iter()
        .find_map(|e| match e {
            Ev::Hit { damage, .. } => Some(*damage),
            _ => None,
        })
        .expect("первый тик обязан дать попадание");
    assert_eq!(first, 15, "первый же удар идёт с бонусом пассивки");
}

#[test]
fn a_missing_class_key_is_rejected_with_its_name() {
    let err = load_err(
        "bad-class",
        r#"{"mod":"core","classes":[{"id":"tank","hp":200}],"class":"core:paladin"}"#,
    );
    assert!(err.contains("core:paladin"), "{err}");
    assert!(err.contains("class"), "{err}");
}

#[test]
fn a_class_spell_ref_that_leads_nowhere_is_rejected() {
    let err = load_err(
        "bad-spell-ref",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "classes":[{"id":"tank","spells":["core:nope"]}],
            "class":"core:tank"}"#,
    );
    assert!(err.contains("core:nope"), "{err}");
    assert!(err.contains("core:tank"), "{err}");
}

#[test]
fn a_class_with_nonpositive_hp_is_rejected_with_its_field() {
    let err = load_err(
        "bad-hp",
        r#"{"mod":"core","classes":[{"id":"dead","hp":0}]}"#,
    );
    assert!(err.contains("hp"), "{err}");
    assert!(err.contains("core:dead"), "{err}");
}

#[test]
fn two_classes_with_one_key_do_not_load() {
    let err = load_err(
        "dup-class",
        r#"{"mod":"core","classes":[{"id":"tank","hp":200},{"id":"tank","hp":300}]}"#,
    );
    assert!(err.contains("дубль ключа"), "{err}");
    assert!(err.contains("core:tank"), "{err}");
}

#[test]
fn a_second_class_pick_is_rejected_instead_of_silently_overriding() {
    // Два мода выбрали класс — это конфликт, а не «последний выиграл»:
    // иначе от порядка загрузки зависит, каким героем играет забег.
    let d = scratch("two-picks");
    fs::write(
        d.join("a.json"),
        r#"{"mod":"core","classes":[{"id":"one","hp":10}],"class":"core:one"}"#,
    )
    .unwrap();
    fs::write(
        d.join("b.json"),
        r#"{"mod":"core","classes":[{"id":"two","hp":20}],"class":"core:two"}"#,
    )
    .unwrap();
    let err = load_dir(&d).unwrap_err().to_string();
    assert!(err.contains("class"), "{err}");
}

#[test]
fn the_same_binary_plays_another_class_from_another_json() {
    // Доказательство «меняется без пересборки» на уровне артефакта: один и
    // тот же бинарь, два каталога контента, разница только в выбранном классе.
    // Класс задаёт стартовый набор заклинаний, поэтому в логе боя видно
    // РАЗНЫЕ имена: core:bolt у мага и core:spark у стрелка. Если бы класс
    // был зашит в код, оба прогона дали бы одно и то же.
    let bin = std::env::var("CARGO_BIN_EXE_survivor").expect("нет бинарника теста");
    let run = |name: &str, class: &str| -> String {
        let d = scratch(name);
        fs::write(
            d.join("c.json"),
            format!(
                r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                    "spells":[
                      {{"id":"bolt","trigger":{{"kind":"interval","every":1}},
                        "effects":[{{"kind":"damage","amount":7}}]}},
                      {{"id":"spark","trigger":{{"kind":"interval","every":1}},
                        "effects":[{{"kind":"damage","amount":3}}]}}],
                    "classes":[
                      {{"id":"mage","spells":["core:bolt"]}},
                      {{"id":"archer","spells":["core:spark"]}}],
                    "class":"core:{class}",
                    "enemies":[{{"id":"slime","hp":100000,"speed":0}}],
                    "waves":[{{"id":"w1","at":1,"spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
            ),
        )
        .unwrap();
        let out = Command::new(&bin)
            .args(["--content", d.to_str().unwrap(), "--ticks", "4"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let mage = run("bin-mage", "mage");
    let archer = run("bin-archer", "archer");
    assert!(mage.contains("core:bolt попал"), "маг кастует своё: {mage}");
    assert!(!mage.contains("core:spark"), "у мага нет чужого заклинания: {mage}");
    assert!(archer.contains("core:spark попал"), "стрелок кастует своё: {archer}");
    assert!(!archer.contains("core:bolt"), "у стрелка нет чужого заклинания: {archer}");
}
