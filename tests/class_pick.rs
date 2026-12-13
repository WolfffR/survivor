// Выбор класса игроком: класс объявляется данными, показывается из контента
// и применяется до первого тика.
//
// Что доказываем:
// 1) меню выводится из контента — все объявленные классы, по алфавиту, без
//    второго списка в коде;
// 2) выбранный класс реально определяет забег: статы героя и набор
//    заклинаний — его, а не класса из конфига;
// 3) без выбора играет прежний класс из контента (старые фикстуры целы);
// 4) класс сохраняется в сейв и продолжается им же, а не классом контента;
// 5) ключ, которого нет в контенте, отвергается с кодом 5, а не молча
//    подменяется.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Ev, Save};

fn scratch(name: &str) -> PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-pick-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Два класса с разными статами и разными заклинаниями, плюс класс по
/// умолчанию в `class`. Ключи специально не по алфавиту объявления: порядок
/// меню обязан быть отсортирован, а не «как в файле».
const CONTENT: &str = r#"{"mod":"core","seed":0,"version":"1.0.0",
  "hero":{"hp":100,"speed":5},
  "spells":[
    {"id":"bolt","trigger":{"kind":"interval","every":1},
     "effects":[{"kind":"damage","amount":7}]},
    {"id":"spark","trigger":{"kind":"interval","every":1},
     "effects":[{"kind":"damage","amount":3}]}
  ],
  "classes":[
    {"id":"zed","hp":250,"speed":40,"spells":["core:bolt"],
     "passives":[{"kind":"add_damage","amount":1}]},
    {"id":"alpha","hp":70,"speed":90,"spells":["core:spark"],
     "passives":[{"kind":"add_damage","amount":9}]},
    {"id":"mid","hp":120,"speed":60},
    {"id":"bravo","hp":90,"speed":70},
    {"id":"charlie","hp":60,"speed":110}
  ],
  "class":"core:zed",
  "enemies":[{"id":"slime","hp":100000,"speed":0}],
  "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]
}"#;

fn content() -> PathBuf {
    let d = scratch("c");
    fs::write(d.join("c.json"), CONTENT).unwrap();
    d
}

fn hits(b: &Battle) -> Vec<i32> {
    b.events
        .iter()
        .filter_map(|e| match e {
            Ev::Hit { damage, .. } => Some(*damage),
            _ => None,
        })
        .collect()
}

#[test]
fn the_menu_lists_every_declared_class_sorted_by_key() {
    // «Покажи классы из существующего списка» — значит список из контента,
    // а не второй литерал в коде. Сортировка обязательна: иначе порядок
    // зависит от обхода HashMap и меню прыгает между запусками.
    let c = load_dir(&content()).unwrap();
    // Пять классов, а не два: при двух вероятность случайно совпасть с
    // алфавитом — один шанс из двух, и мутация «не сортировать» проходила.
    let keys: Vec<&str> = c.classes.iter().map(|k| k.key.as_str()).collect();
    assert_eq!(
        keys,
        vec!["core:alpha", "core:bravo", "core:charlie", "core:mid", "core:zed"],
        "меню из контента, по алфавиту"
    );
}

#[test]
fn the_chosen_class_defines_stats_and_spells_of_the_run() {
    // Главное свойство: выбор меняет ЗАБЕГ, а не картинку. Статы от класса,
    // заклинание — из его набора, пассивка — его. Проверяем оба класса одним
    // тестом, иначе легко доказать «работает» на одном.
    let base = load_dir(&content()).unwrap();

    let mut zed = Battle::new(base.clone().with_class("core:zed").unwrap()).unwrap();
    assert_eq!(zed.class_key(), Some("core:zed"));
    assert_eq!((zed.hero_hp(), zed.hero_speed()), (250, 40), "статы класса zed");
    assert_eq!(zed.bonus(), 1, "пассивка zed");
    zed.run(3, None).unwrap();
    let zed_hits = hits(&zed);
    assert!(!zed_hits.is_empty(), "бой обязан состояться");
    assert!(zed_hits.iter().all(|d| *d == 8), "zed кастует bolt 7 + пассивка 1: {zed_hits:?}");

    let mut alpha = Battle::new(base.with_class("core:alpha").unwrap()).unwrap();
    assert_eq!(alpha.class_key(), Some("core:alpha"));
    assert_eq!((alpha.hero_hp(), alpha.hero_speed()), (70, 90), "статы класса alpha");
    assert_eq!(alpha.bonus(), 9, "пассивка alpha");
    alpha.run(3, None).unwrap();
    let alpha_hits = hits(&alpha);
    assert!(!alpha_hits.is_empty(), "бой обязан состояться");
    assert!(
        alpha_hits.iter().all(|d| *d == 12),
        "alpha кастует spark 3 + пассивка 9: {alpha_hits:?}"
    );
}

#[test]
fn without_a_pick_the_run_plays_the_class_from_the_content() {
    // Прежнее поведение — контракт: контент объявляет класс, игрок не трогал
    // меню, забег играет объявленный. Иначе выбор класса молча переехал бы
    // на все сданные фикстуры.
    let b = Battle::new(load_dir(&content()).unwrap()).unwrap();
    assert_eq!(b.class_key(), Some("core:zed"));
    assert_eq!((b.hero_hp(), b.hero_speed()), (250, 40));
}

#[test]
fn a_second_pick_is_counted_from_the_base_not_from_the_previous_class() {
    // Статы обязаны считаться от базы контента. Если класс накладывается на
    // уже переопределённые статы, второй выбор даёт смесь (`hp` одного,
    // `speed` другого) или ничего не меняет — и это не видно ни в одном
    // тесте, где класс выбирают один раз.
    let base = load_dir(&content()).unwrap();
    let zed = base.clone().with_class("core:zed").unwrap();
    let alpha = zed.with_class("core:alpha").unwrap();
    assert_eq!(base.stats_for(alpha.class.as_ref()), (70, 90));
    // И обратно: класс без hp/speed наследует базу, а не предыдущий класс.
    let mut c = base.with_class("core:alpha").unwrap();
    c.class.as_mut().unwrap().hp = None;
    c.class.as_mut().unwrap().speed = None;
    assert_eq!(c.stats_for(c.class.as_ref()), (100, 5), "нет полей — база контента");
}

#[test]
fn a_class_that_leads_nowhere_is_refused_not_swapped_for_the_old_one() {
    // Игрок только что ткнул в класс в меню. Молча играть прежним — соврать
    // ему: внешне забег начался, а герой чужой.
    let err = load_dir(&content())
        .unwrap()
        .with_class("core:ghost")
        .unwrap_err()
        .to_string();
    assert!(err.contains("core:ghost"), "ошибка называет ключ: {err}");
}

#[test]
fn the_picked_class_survives_the_save_and_the_resume() {
    // Сейв без класса продолжал бы забег «стеклянного» героя «странником»:
    // другие статы, другое заклинание, и ни одного признака подмены.
    let mut b = Battle::new(load_dir(&content()).unwrap().with_class("core:alpha").unwrap()).unwrap();
    b.run(5, None).unwrap();
    let save = Save::from_battle(&b);
    assert_eq!(save.class.as_deref(), Some("core:alpha"), "класс записан в сейв");

    let text = save.to_json();
    let back = Save::parse(&text, "mem.json").unwrap();
    let resumed = Battle::resume(load_dir(&content()).unwrap(), &back.snapshot()).unwrap();
    assert_eq!(resumed.class_key(), Some("core:alpha"), "продолжение тем же классом");
    assert_eq!((resumed.hero_hp(), resumed.hero_speed()), (70, 90), "и его статы");
    assert_eq!(resumed.bonus(), 9, "пассивка класса не начислилась второй раз? — она в сейве");
}

#[test]
fn a_save_from_a_class_the_content_lost_is_refused() {
    // Класс из сейва, которого больше нет в контенте: продолжать нечем.
    // Бой не собирается, и это отказ, а не тихий старт другим классом.
    let mut b = Battle::new(load_dir(&content()).unwrap()).unwrap();
    b.run(2, None).unwrap();
    let mut save = Save::from_battle(&b);
    save.class = Some("core:vanished".into());
    let err = match Battle::resume(load_dir(&content()).unwrap(), &save.snapshot()) {
        Ok(_) => panic!("бой не имеет права собраться чужим классом"),
        Err(e) => e,
    };
    assert!(err.detail.contains("класса из сейва"), "{}", err.detail);
    assert!(err.key.contains("core:vanished"), "{}", err.key);
}
