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

// --- Загрузка сейва: прогресс, а не начало забега -------------------------
//
// Сейв до этого умел только писаться. `Battle::new` всегда начинал забег с
// нуля: спавнил первую волну и не знал, что она давно пройдена. Здесь
// проверяется обратное — бой продолжается с того места, откуда записан.

/// Арена по расписанию: волна `a` выходит на тике 5 и заканчивается, волна `b`
/// ждёт далеко впереди. Герой стоит, заклинание бьёт по интервалу в 24 тика.
/// Возвращает каталог вместе с боем: загрузка обязана взять ТОТ ЖЕ контент.
fn timed(name: &str) -> (std::path::PathBuf, Battle) {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","seed":0,"hero":{"hp":100,"speed":0},
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":24},
                       "effects":[{"kind":"damage","amount":1}]}],
            "enemies":[{"id":"dummy","hp":100000,"speed":0,"damage":0}],
            "waves":[{"id":"a","at":5,"spawns":[{"enemy":"core:dummy","count":1}]},
                     {"id":"b","at":9000,"spawns":[{"enemy":"core:dummy","count":1}]}]}"#,
    )
    .unwrap();
    let b = Battle::new(load_dir(&d).unwrap()).unwrap();
    (d, b)
}

/// Убить всех и дать `reap` собрать трупы: поле пусто, бой ждёт следующей порции.
fn clear_the_field(b: &mut Battle) {
    b.kill_all_for_tests();
    b.step_once().unwrap();
    assert_eq!(b.living_count(), 0, "поле обязано опустеть");
}

fn spawns_over(b: &mut Battle, ticks: u32) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..ticks {
        b.step_once().unwrap();
        for e in &b.events {
            if let survivor::Ev::Spawn { wave, enemy } = e {
                out.push(format!("{wave}:{enemy}"));
            }
        }
        b.events.clear();
    }
    out
}

#[test]
fn a_resumed_battle_carries_on_from_the_saved_tick() {
    let (dir, mut b) = timed("resume-pos");
    b.run(120, None).unwrap();
    let save = Save::from_battle(&b);

    let resumed = Battle::resume(load_dir(&dir).unwrap(), &save.snapshot())
        .expect("бой поднимается из своего же сейва");
    assert_eq!(resumed.tick(), save.tick, "тик из сейва, а не ноль");
    assert_eq!(resumed.hero_pos(), (save.hero_x, save.hero_y));
    assert_eq!(resumed.hero_hp(), save.hero_hp);
    assert_eq!(resumed.bonus(), save.bonus);
    assert_eq!(resumed.wave_progress(), b.wave_progress(), "прогресс волн тот же");
    assert_eq!(resumed.spell_schedule(), b.spell_schedule(), "расписание заклинаний то же");
    assert_eq!(resumed.choice_serial(), b.choice_serial());
}

#[test]
fn a_passed_wave_does_not_come_back_after_a_load() {
    // Ключевое свойство сейва. `Battle::new` на этом же контенте и тике спавнит
    // волну `a` заново (`at` давно позади, `fired` в нуле) — забег играется дважды.
    let (dir, mut b) = timed("no-respawn");
    b.run(60, None).unwrap();
    clear_the_field(&mut b);
    let save = Save::from_battle(&b);
    assert_eq!(save.fired[0], 1, "волна `a` уже вышла");

    let mut resumed = Battle::resume(load_dir(&dir).unwrap(), &save.snapshot()).unwrap();
    // Сейв снят на пустом поле — и загрузка не имеет права его населить.
    // Проверка на самих событиях загрузки ловит спавн, случившийся ВНУТРИ
    // `from_save` (пока `fired` ещё в нуле); шаг за шагом его уже не видно.
    let during_load: Vec<String> = resumed
        .events
        .iter()
        .filter_map(|e| match e {
            survivor::Ev::Spawn { wave, enemy } => Some(format!("{wave}:{enemy}")),
            _ => None,
        })
        .collect();
    assert!(
        during_load.is_empty(),
        "загрузка сама спавнит прошедшую волну: {during_load:?}"
    );
    assert_eq!(resumed.living_count(), 0, "сейв снят на пустом поле — оно и остаётся пустым");
    let after = spawns_over(&mut resumed, 120);
    assert!(
        after.is_empty(),
        "после загрузки прошедшая волна не спавнится снова: {after:?}"
    );
    assert_eq!(
        resumed.wave_progress().2,
        save.spawned_so_far,
        "счётчик вышедших врагов восстанавливается, а не начинается с нуля"
    );

    // Контроль: тот же контент без сейва на том же тике спавн даёт. Без него
    // «событий нет» могло бы значить, что их вообще не бывает.
    let mut fresh = Battle::new(load_dir(&dir).unwrap()).unwrap();
    let control = spawns_over(&mut fresh, 120);
    assert!(
        !control.is_empty(),
        "контроль: без сейва волна спавнится — иначе тест ничего не различает"
    );
}

#[test]
fn a_resumed_interval_spell_waits_for_its_slot_instead_of_firing_at_once() {
    let (dir, mut b) = timed("resume-spell");
    b.run(100, None).unwrap();
    let save = Save::from_battle(&b);
    let next = save
        .spells
        .iter()
        .find(|(k, _)| k == "core:bolt")
        .map(|(_, n)| *n)
        .expect("у интервального заклинания есть расписание");
    assert!(next > save.tick, "слот выстрела впереди: {next} при тике {}", save.tick);

    let resumed = Battle::resume(load_dir(&dir).unwrap(), &save.snapshot()).unwrap();
    assert_eq!(
        resumed.spell_schedule().iter().find(|(k, _)| k == "core:bolt").map(|(_, n)| *n),
        Some(next),
        "загруженный бой помнит, когда стрелять, а не стреляет сразу"
    );

    // Схема без расписания дала бы `next = every`, то есть выстрел на первом
    // же шаге. Проверяем именно восстановление, а не «поле непустое».
    let fresh = Battle::new(load_dir(&dir).unwrap()).unwrap();
    assert_eq!(
        fresh.spell_schedule().iter().find(|(k, _)| k == "core:bolt").map(|(_, n)| *n),
        Some(24),
        "контроль: старт забега ставит выстрел на 24-й тик"
    );
}

#[test]
fn a_save_that_remembers_more_waves_than_the_content_does_not_load() {
    let d = scratch("fewer-waves");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":5,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let content = load_dir(&d).unwrap();
    let mut save = Save::from_battle(&Battle::new(load_dir(&d).unwrap()).unwrap());
    save.fired = vec![1, 1, 1];
    save.wave_index = 1;
    let err = match Battle::resume(content.clone(), &save.snapshot()) {
        Ok(_) => panic!("волн в сейве больше, чем в контенте, — должен быть отказ"),
        Err(e) => e,
    };
    assert!(err.to_string().contains("волн"), "ошибка говорит про волны: {err}");

    save.fired = vec![1];
    save.wave_index = 0;
    assert!(Battle::resume(content, &save.snapshot()).is_ok(), "согласованный сейв поднимается");
}

#[test]
fn a_save_that_names_a_spell_the_content_lost_does_not_load() {
    let (dir, mut b) = timed("lost-spell");
    b.run(10, None).unwrap();
    let mut save = Save::from_battle(&b);
    save.spells.push(("core:ghost".into(), 5));
    let err = match Battle::resume(load_dir(&dir).unwrap(), &save.snapshot()) {
        Ok(_) => panic!("заклинания из сейва нет в контенте — должен быть отказ"),
        Err(e) => e,
    };
    let text = err.to_string();
    assert!(text.contains("core:ghost"), "ошибка называет ключ: {text}");
}

#[test]
fn a_save_from_an_older_schema_still_loads_at_the_start_of_the_run() {
    // Схема 1 не знала о прогрессе волн. Такой сейв — не битый: читаем его,
    // но начинаем забег с начала, потому что больше про него ничего не известно.
    let text = r#"{"schema":1,"mods":[],"tick":55,
                   "hero":{"x":10,"y":20,"hp":70},"bonus":3,"choice_serial":0}"#;
    let s = Save::parse(text, "old.json").expect("сейв схемы 1 читается");
    assert_eq!(s.tick, 55);
    assert_eq!(s.wave_index, 0);
    assert!(s.fired.is_empty(), "про порции волн схема 1 ничего не говорит");
    assert!(s.spells.is_empty());
    assert_eq!(s.hero_hp, 70);
}

#[test]
fn a_resumed_clear_based_battle_advances_to_the_next_wave_not_the_previous_one() {
    // В бою по зачистке номер волны — это всё состояние: `advance()` берёт
    // следующий по счёту. Не восстановить его значит после загрузки снова
    // спавнить уже пройденную волну. Волны различимы ключом врага, иначе
    // сравнение не покажет, какую из них подняли.
    let d = scratch("clear-waves");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"one","hp":5,"speed":0},{"id":"two","hp":5,"speed":0},
                       {"id":"three","hp":5,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:one","count":1}]},
                     {"id":"w2","spawns":[{"enemy":"core:two","count":1}]},
                     {"id":"w3","spawns":[{"enemy":"core:three","count":1}]}]}"#,
    )
    .unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();
    assert_eq!(b.wave_progress().0, 0, "старт на первой волне");
    // Зачищаем первую: бой шагает на вторую и сразу её спавнит.
    b.kill_all_for_tests();
    b.step_once().unwrap();
    assert_eq!(b.wave_progress().0, 1, "после зачистки бой на второй волне");
    let save = Save::from_battle(&b);
    assert_eq!(save.wave_index, 1, "сейв запоминает, что вторая волна уже в бою");

    // Мир боя в сейв не пишется, поэтому загруженный бой стоит на второй волне
    // с пустым полем. Первый же шаг — это зачистка: дальше идёт ТРЕТЬЯ волна.
    let mut resumed = Battle::resume(load_dir(&d).unwrap(), &save.snapshot()).unwrap();
    assert_eq!(resumed.wave_progress().0, 1, "номер волны из сейва, а не ноль");
    assert_eq!(resumed.living_count(), 0, "врагов сейв не хранит");
    resumed.step_once().unwrap();
    let spawned: Vec<String> = resumed
        .events
        .iter()
        .filter_map(|e| match e {
            survivor::Ev::Spawn { enemy, .. } => Some(enemy.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        spawned,
        vec!["core:three".to_string()],
        "идёт третья волна, а не вторая заново"
    );
}

#[test]
fn a_resumed_battle_takes_its_hero_from_the_save_not_from_the_content() {
    // У героя в контенте 100 hp и 0 бонуса. Если загрузка их не ставит,
    // забег «лечится» сам: игрок выжил с 30 hp, загрузил сейв — и снова 100.
    // Числа взяты заведомо отличными от контента, иначе тест проходит на
    // сломанном коде (так и было с первой версией на одинаковом hp).
    let (dir, mut b) = timed("hero-from-save");
    b.run(10, None).unwrap();
    let mut save = Save::from_battle(&b);
    save.hero_hp = 37;
    save.hero_x = 1234;
    save.hero_y = -5678;
    save.bonus = 9;

    let resumed = Battle::resume(load_dir(&dir).unwrap(), &save.snapshot()).unwrap();
    assert_eq!(resumed.hero_hp(), 37, "hp из сейва, а не из контента (100)");
    assert_eq!(resumed.hero_pos(), (1234, -5678), "позиция героя из сейва");
    assert_eq!(resumed.bonus(), 9, "бонус урона из сейва");
}
