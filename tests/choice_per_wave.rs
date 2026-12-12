// «Выбор между волнами» — жанровое правило, а не одно меню за забег.
//
// В коде жило `chose`, которое после первого выбора не сбрасывалось никогда:
// игрок видел меню один раз за бой, а дальше волны шли одна за другой без
// единого улучшения. Для фикстур это было удобно (не надо кормить `pick`),
// поэтому прежнее поведение остаётся дефолтом, а правило включается полем
// контента `limits.choice_per_wave`.
//
// Проверяемое свойство: при включённом флаге выбор открывается на КАЖДОЙ
// зачистке и не открывается повторно на той же волне (иначе меню висит, а
// игрок не может пройти бой).

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Ev};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-cpw-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Три волны по одному слабому врагу: три зачистки, три паузы.
fn arena(name: &str, limits: &str) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "limits":{limits},
                "enemies":[{{"id":"weak","hp":5,"speed":0}}],
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1}},
                            "effects":[{{"kind":"damage","amount":5}}]}}],
                "upgrades":[{{"id":"sharp","effects":[{{"kind":"add_damage","amount":1}}]}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:weak","count":1}}]}},
                         {{"id":"w2","spawns":[{{"enemy":"core:weak","count":1}}]}},
                         {{"id":"w3","spawns":[{{"enemy":"core:weak","count":1}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

/// Прогон с автоматическим выбором: первая же предложенная опция. Считает,
/// сколько раз меню реально открывалось.
fn play(mut b: Battle) -> (Battle, usize) {
    let mut menus = 0;
    for _ in 0..200 {
        if b.awaiting_choice() {
            menus += 1;
            let key = b.choice_options()[0].clone();
            b.choose_at(b.choice_serial(), &key).unwrap();
        }
        if b.events.iter().any(|e| matches!(e, Ev::Done)) {
            break;
        }
        b.step_once().unwrap();
    }
    (b, menus)
}

#[test]
fn by_default_the_choice_still_opens_once_per_battle() {
    // Прежнее поведение не должно поехать: старые тесты кормят ровно один
    // `pick` и на втором меню упали бы.
    let (b, menus) = play(arena("default", "{}"));
    assert_eq!(menus, 1, "без флага меню одно за бой");
    assert!(b.events.iter().any(|e| matches!(e, Ev::Done)), "бой доигран до конца");
}

#[test]
fn with_the_flag_the_choice_opens_after_every_cleared_wave() {
    let (b, menus) = play(arena("per-wave", r#"{"choice_per_wave":true}"#));
    // Три волны: меню после первой и после второй. После третьей бой уже
    // выигран, выбора там не требуется.
    assert_eq!(menus, 2, "меню на каждой зачистке, а не одно за бой");
    assert!(b.events.iter().any(|e| matches!(e, Ev::Done)), "бой всё равно доигран");
    assert_eq!(b.bonus(), 2, "оба выбора применились: бонус 1 + 1");
}

#[test]
fn the_same_wave_does_not_open_the_choice_twice() {
    // Волна 1 зачищена, меню открыто. Игрок ещё не выбрал, а бой шагает —
    // повторной зачистки нет, но и второго меню той же волны быть не должно:
    // иначе `choice_serial` растёт, а показанные варианты меняются под пальцем.
    let mut b = arena("twice", r#"{"choice_per_wave":true}"#);
    for _ in 0..10 {
        if b.awaiting_choice() {
            break;
        }
        b.step_once().unwrap();
    }
    assert!(b.awaiting_choice(), "первое меню открылось");
    let serial = b.choice_serial();
    let options = b.choice_options();
    // На паузе шаг не двигает тик, но мы вызываем его, чтобы поймать «меню
    // перерисовалось»: serial и варианты обязаны стоять на месте.
    for _ in 0..3 {
        let _ = b.step_once();
    }
    assert_eq!(b.choice_serial(), serial, "номер предложения не растёт, пока оно открыто");
    assert_eq!(b.choice_options(), options, "варианты не переразыгрываются");
}

#[test]
fn a_non_boolean_flag_is_rejected_with_its_field() {
    let d = scratch("bad-flag");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","limits":{"choice_per_wave":1},
            "waves":[{"id":"w","spawns":[{"enemy":"core:s","count":1}]}],
            "enemies":[{"id":"s","hp":1,"speed":0}]}"#,
    )
    .unwrap();
    let err = load_dir(&d).unwrap_err().to_string();
    assert!(err.contains("choice_per_wave"), "{err}");
}

#[test]
fn on_a_timed_battle_the_same_pause_does_not_re_offer_after_the_pick() {
    // Самый опасный случай правила: бой по расписанию. Порции идут редко,
    // поле пусто долго. Если пометку «на этой паузе уже спрашивали» не
    // ставить, сразу после выбора `check_time_done` снова видит пустое поле
    // и открывает новое меню — и так каждый тик. Игрок получает бесконечную
    // ленту улучшений, а `choice_serial` растёт без пауз в бою.
    let d = scratch("timed");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"choice_per_wave":true},
            "enemies":[{"id":"weak","hp":5,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"damage","amount":5}]}],
            "upgrades":[{"id":"sharp","effects":[{"kind":"add_damage","amount":1}]},
                        {"id":"keen","effects":[{"kind":"add_damage","amount":2}]}],
            "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:weak","count":1}]},
                     {"id":"w2","at":500,"spawns":[{"enemy":"core:weak","count":1}]}]}"#,
    )
    .unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();

    // доводим до первого меню (волна вышла и убита)
    for _ in 0..20 {
        if b.awaiting_choice() {
            break;
        }
        b.step_once().unwrap();
    }
    assert!(b.awaiting_choice(), "первое меню открылось");
    let serial_before = b.choice_serial();
    let key = b.choice_options()[0].clone();
    b.choose_at(serial_before, &key).unwrap();

    // поле пусто, вторая волна только на 500-м тике: меню не должно
    // открываться заново на той же паузе
    for _ in 0..50 {
        b.step_once().unwrap();
        assert!(
            !b.awaiting_choice(),
            "на той же паузе предложение повторно не открывается (тик {})",
            b.tick()
        );
    }
    assert_eq!(b.choice_serial(), serial_before, "номер предложения не растёт в паузе");
}
