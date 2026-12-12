// Сейв прогресса: атомарная запись и проверка модов.
//
// Проверяется не «функция вернула Ok», а то, что случится с файлом на диске:
// старый сейв цел при сбое записи, временный файл не остаётся, сейв без
// своего мода не загружается и называет мод по имени.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Save, ModRef, SAVE_SCHEMA};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-save-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn arena(name: &str, mods: &str) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":7,"hero":{{"hp":100,"speed":10}},
                {mods}
                "enemies":[{{"id":"slime","hp":30,"speed":0}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

#[test]
fn a_save_round_trips_through_json() {
    let mut b = arena("round", r#""version":"1.2","#);
    b.step_once().unwrap();
    let s = Save::from_battle(&b);
    let back = Save::parse(&s.to_json(), "<память>").expect("свой же json читается");
    assert_eq!(back, s, "сейв обязан пережить запись и чтение без потерь");
    assert_eq!(back.schema, SAVE_SCHEMA);
}

#[test]
fn a_save_carries_mod_keys_and_versions_not_indices() {
    // Пять модов в файлах, чей порядок ОБРАТЕН алфавиту. Если сейв берёт порядок
    // обхода HashMap, ответ меняется от запуска к запуску — поэтому одна загрузка
    // ничего не доказывает и тест делает десять.
    let d = scratch("mods");
    for (i, (id, ver)) in [("mii", "9"), ("mee", "7"), ("mcc", "5"), ("maa", "3")]
        .iter()
        .enumerate()
    {
        fs::write(
            d.join(format!("{i}.json")),
            format!(
                r#"{{"mod":"{id}","version":"{ver}","enemies":[{{"id":"s","hp":5,"speed":0}}],
                    "waves":[{{"id":"w{i}","spawns":[{{"enemy":"{id}:s","count":1}}]}}]}}"#
            ),
        )
        .unwrap();
    }
    let expect = ["maa", "mcc", "mee", "mii"];
    for run in 0..10 {
        let content = load_dir(&d).unwrap();
        let ids: Vec<&str> = content.mods.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, expect, "прогон {run}: моды по алфавиту, не в порядке обхода");
    }

    let content = load_dir(&d).unwrap();
    let b = Battle::new(load_dir(&d).unwrap()).unwrap();
    let s = Save::from_battle_with_mods(&b, &content);
    assert_eq!(s.mods, content.mods, "в сейв уходят ключи и версии модов");
    let parsed = Save::parse(&s.to_json(), "t").unwrap();
    assert_eq!(parsed.mods, content.mods, "версии переживают запись и чтение");
}

#[test]
fn a_save_without_its_mod_is_rejected_and_names_it() {
    let content = load_dir(std::path::Path::new("content/base")).unwrap();
    let battle = Battle::new(load_dir(std::path::Path::new("content/base")).unwrap()).unwrap();
    let s = Save {
        schema: SAVE_SCHEMA,
        mods: vec![ModRef { id: "ghost".into(), version: "1".into() }],
        ..Save::from_battle(&battle)
    };
    let err = s.check_mods(&content).expect_err("мода нет — сейв не грузится");
    assert!(err.to_string().contains("ghost"), "ошибка обязана называть мод: {err}");
}

#[test]
fn a_save_from_another_mod_version_is_rejected() {
    let content = load_dir(std::path::Path::new("content/base")).unwrap();
    let mut s = Save::from_battle(&Battle::new(load_dir(std::path::Path::new("content/base")).unwrap()).unwrap());
    s.mods = vec![ModRef { id: "base".into(), version: "999".into() }];
    let err = s.check_mods(&content).expect_err("версия другая — отказ");
    let text = err.to_string();
    assert!(text.contains("base") && text.contains("999"), "обе версии в тексте: {text}");
}

#[test]
fn a_save_from_a_future_schema_is_rejected() {
    let s = Save {
        schema: 99,
        mods: Vec::new(),
        ..Save::from_battle(&Battle::new(load_dir(std::path::Path::new("content/base")).unwrap()).unwrap())
    };
    let err = Save::parse(&s.to_json(), "future.json").expect_err("сейв из будущего не читаем");
    assert!(err.to_string().contains("99"), "версия сейва названа: {err}");
}

#[test]
fn a_failed_write_keeps_the_previous_save_intact() {
    let dir = scratch("atomic");
    let path = dir.join("save.json");

    let mut b = arena("atomic-b", "");
    let first = Save::from_battle(&b);
    first.write_atomic(&path).expect("первый сейв записан");
    let before = fs::read_to_string(&path).unwrap();

    // Ломаем запись: на месте временного файла лежит каталог, File::create падает.
    fs::create_dir(dir.join(".save.json.tmp")).unwrap();

    b.step_once().unwrap();
    let second = Save::from_battle(&b);
    assert_ne!(second.tick, first.tick, "состояние правда другое");
    second.write_atomic(&path).expect_err("запись обязана провалиться");

    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(
        after, before,
        "при сбое записи старый сейв обязан остаться нетронутым, а не обрезаться"
    );
    assert!(
        !dir.join("save.json.new").exists(),
        "никаких полуфайлов рядом с настоящим сейвом"
    );
}

#[test]
fn a_successful_write_leaves_no_temp_and_replaces_the_old_file() {
    let dir = scratch("replace");
    let path = dir.join("save.json");
    let mut b = arena("replace-b", "");
    Save::from_battle(&b).write_atomic(&path).unwrap();
    b.step_once().unwrap();
    b.step_once().unwrap();
    let s = Save::from_battle(&b);
    s.write_atomic(&path).unwrap();

    let back = Save::load(&path).unwrap();
    assert_eq!(back, s, "в файле последний сейв, а не первый");
    let left: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .filter(|n| n.contains("tmp"))
        .collect();
    assert!(left.is_empty(), "временных файлов после успеха нет: {left:?}");
}

#[test]
fn writing_a_save_does_not_change_the_battle() {
    let mut b = arena("readonly", "");
    b.step_once().unwrap();
    let before = (b.tick(), b.hero_pos(), b.hero_hp(), b.living_count(), b.bonus());
    let s = Save::from_battle(&b);
    let dir = scratch("readonly-dir");
    s.write_atomic(&dir.join("save.json")).unwrap();
    let after = (b.tick(), b.hero_pos(), b.hero_hp(), b.living_count(), b.bonus());
    assert_eq!(before, after, "сейв читает бой, а не двигает его");
}

#[test]
fn two_versions_of_one_mod_in_the_content_do_not_load() {
    let d = scratch("dup-version");
    fs::write(
        d.join("a.json"),
        r#"{"mod":"m","version":"1","enemies":[{"id":"a","hp":1,"speed":0}],
            "waves":[{"id":"w","spawns":[{"enemy":"m:a","count":1}]}]}"#,
    )
    .unwrap();
    fs::write(
        d.join("b.json"),
        r#"{"mod":"m","version":"2","enemies":[{"id":"b","hp":1,"speed":0}]}"#,
    )
    .unwrap();
    let err = load_dir(&d).expect_err("две версии одного мода — отказ загрузки");
    let text = err.to_string();
    assert!(text.contains('m'), "мод назван: {text}");
}
