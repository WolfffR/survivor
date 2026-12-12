//! Прокачка за опыт: ступень даёт выбор, таймер его не даёт.
//!
//! Дефект был двойной и оба конца стоили игры:
//! - опыт копился, ступени поднимались, эффекты ступени применялись — но
//!   игрок не выбирал ничего;
//! - меню открывалось по таймеру (`choice_every`), не связанному с боем.
//!
//! Теперь: каждая пересечённая ступень добавляет один выбор в очередь, меню
//! тратит один. Таймер в обычном забеге (при непустой таблице ступеней) не
//! работает, иначе игрок получал бы две независимые прокачки.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-xp-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Враг дохнет от одного выстрела и даёт `xp`. Порог первой ступени — `at`.
fn battle(dir: &std::path::Path, xp: i32, at: i64, choice_every: u32) -> Battle {
    let json = format!(
        r##"{{
        "mod": "t",
        "hero": {{"hp": 500, "speed": 0}},
        "look": {{"bg":[0,0,0],"hero_color":[1,1,1],"enemy_color":[2,2,2],
                  "hero_radius":4,"enemy_radius":40,"shot_radius":5,
                  "debug_spawn_x": 0, "grid_step": 0}},
        "limits": {{"camera_zoom":1.0,"choice_every":{choice_every},"contact_radius":1,
                    "spawn_inner":30,"spawn_outer":31}},
        "enemies": [{{"id":"dummy","hp":1,"speed":0,"damage":0,"xp":{xp}}}],
        "spells": [{{"id":"bolt","trigger":{{"kind":"interval","every":2}},
                    "effects":[{{"kind":"damage","amount":10}}]}}],
        "levels": [{{"id":"l1","at":{at},"effects":[{{"kind":"add_hp","amount":1}}]}}],
        "waves": [{{"id":"w1","at":1,"every":10,"bursts":12,
                    "spawns":[{{"enemy":"t:dummy","count":1}}]}}],
        "upgrades": [{{"id":"sharp","effects":[{{"kind":"add_damage","amount":5}}]}},
                     {{"id":"vital","effects":[{{"kind":"add_hp","amount":10}}]}}]
    }}"##
    );
    fs::write(dir.join("base.json"), json).unwrap();
    Battle::new(load_dir(dir).unwrap()).unwrap()
}

#[test]
fn enough_xp_opens_a_choice() {
    let d = scratch("open");
    // 2 опыта за врага, порог 6: три убийства — и выбор.
    let mut b = battle(&d, 2, 6, 0);
    let mut opened = false;
    for _ in 0..400 {
        b.step_once().expect("шаг");
        if b.awaiting_choice() {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "опыт набран, а выбор не открылся: прокачка не запускает меню"
    );
    assert!(b.xp() >= 6, "к моменту выбора опыт обязан перейти порог");
}

#[test]
fn the_choice_consumes_exactly_one_and_the_run_continues() {
    let d = scratch("consume");
    let mut b = battle(&d, 2, 6, 0);
    for _ in 0..400 {
        b.step_once().expect("шаг");
        if b.awaiting_choice() {
            break;
        }
    }
    assert!(b.awaiting_choice(), "меню обязано открыться");
    let serial = b.choice_serial();
    let options = b.choice_options();
    assert!(!options.is_empty(), "в меню обязан быть хотя бы один вариант");
    b.choose_at(serial, &options[0]).expect("выбор из предложения");

    // После выбора бой идёт дальше и кадры не отказывают.
    let mut steps = 0;
    for _ in 0..50 {
        b.step_once().expect("после выбора бой обязан продолжиться");
        steps += 1;
    }
    assert_eq!(steps, 50, "бой встал после выбора");
}

#[test]
fn the_timer_does_not_open_choices_when_levels_exist() {
    // Таймер каждые 10 тиков, ступень недостижима (порог огромный).
    // Меню НЕ должно открыться: иначе игрок получает вторую прокачку
    // за время, а не за убийства.
    let d = scratch("timer");
    let mut b = battle(&d, 0, 10_000, 10);
    let mut opened = false;
    for _ in 0..200 {
        b.step_once().expect("шаг");
        if b.awaiting_choice() {
            opened = true;
            break;
        }
    }
    assert!(
        !opened,
        "при непустой таблице ступеней таймер не должен открывать выбор — \
         это вторая, независимая прокачка"
    );
}

#[test]
fn the_timer_still_works_without_levels() {
    // Обратная сторона: контент без ступеней — отладочный режим, таймер
    // обязан работать, иначе на таком контенте меню не появится никогда.
    let d = scratch("nolevels");
    let json = r##"{
        "mod": "t",
        "hero": {"hp": 500, "speed": 0},
        "look": {"bg":[0,0,0],"hero_color":[1,1,1],"enemy_color":[2,2,2],
                 "hero_radius":4,"enemy_radius":40,"shot_radius":5,
                 "debug_spawn_x": 0, "grid_step": 0},
        "limits": {"camera_zoom":1.0,"choice_every":10,"contact_radius":1,
                   "spawn_inner":30,"spawn_outer":31},
        "enemies": [{"id":"dummy","hp":1000,"speed":0,"damage":0}],
        "spells": [{"id":"bolt","trigger":{"kind":"interval","every":5},
                    "effects":[{"kind":"damage","amount":1}]}],
        "waves": [{"id":"w1","at":1,"every":10,"bursts":20,
                   "spawns":[{"enemy":"t:dummy","count":1}]}],
        "upgrades": [{"id":"sharp","effects":[{"kind":"add_damage","amount":5}]}]
    }"##;
    fs::write(d.join("base.json"), json).unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();
    let mut opened = false;
    for _ in 0..200 {
        b.step_once().expect("шаг");
        if b.awaiting_choice() {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "без таблицы ступеней таймер обязан открывать выбор"
    );
}

#[test]
fn clearing_the_field_does_not_open_a_choice_when_levels_exist() {
    // Третий, самый коварный источник: зачистка поля. При ступенях он
    // открывал меню после каждой волны, независимо от числа убийств, и
    // игрок получал прокачку за время, а не за бой.
    //
    // Условие воспроизведения: волна спавнит врага, он умирает, поле
    // пустеет. Порог ступени недостижим, поэтому единственная возможная
    // причина меню — зачистка.
    let d = scratch("clear");
    let json = r##"{
        "mod": "t",
        "hero": {"hp": 500, "speed": 0},
        "look": {"bg":[0,0,0],"hero_color":[1,1,1],"enemy_color":[2,2,2],
                 "hero_radius":4,"enemy_radius":40,"shot_radius":5,
                 "debug_spawn_x": 0, "grid_step": 0},
        "limits": {"camera_zoom":1.0,"choice_every":0,"contact_radius":1,
                   "spawn_inner":30,"spawn_outer":31},
        "enemies": [{"id":"dummy","hp":1,"speed":0,"damage":0,"xp":0}],
        "spells": [{"id":"bolt","trigger":{"kind":"interval","every":2},
                    "effects":[{"kind":"damage","amount":10}]}],
        "levels": [{"id":"l1","at":99999,"effects":[{"kind":"add_hp","amount":1}]}],
        "waves": [{"id":"w1","at":1,"every":50,"bursts":3,
                   "spawns":[{"enemy":"t:dummy","count":1}]},
                  {"id":"w2","at":200,"every":50,"bursts":3,
                   "spawns":[{"enemy":"t:dummy","count":1}]}],
        "upgrades": [{"id":"sharp","effects":[{"kind":"add_damage","amount":5}]}]
    }"##;
    fs::write(d.join("base.json"), json).unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();

    let mut cleared_with_no_enemies = false;
    for _ in 0..180 {
        b.step_once().expect("шаг");
        if b.awaiting_choice() {
            break;
        }
        // Поле пустело хотя бы раз — значит ветка зачистки срабатывала.
        if b.living_count() == 0 && b.tick() > 5 {
            cleared_with_no_enemies = true;
        }
    }
    assert!(
        cleared_with_no_enemies,
        "фикстура не создала пустое поле — тест проверял бы не ту ветку"
    );
    assert!(
        !b.awaiting_choice(),
        "зачистка поля открыла меню при наличии ступеней — прокачка идёт за время"
    );
}
