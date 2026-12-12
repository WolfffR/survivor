// Орбы опыта не должны держать бой.
//
// Дефект нашёлся на контенте v1, а не в голове: орба лежит там, где умер враг,
// и подбирается только в радиусе `pickup_radius`. Если радиус меньше кольца
// спавна (а он там меньше), орба остаётся в мире навсегда. Прежнее условие
// «поле чисто» требовало `orb_count() == 0` И победы, И перехода к следующей
// волне — значит бой, в котором хоть одна орба вне досягаемости, не кончается
// никогда: ни победы, ни выбора, ни следующей волны. Замер: 6000 тиков,
// 26 орб, живых ноль, событий ноль.
//
// Правило: поле «чисто» — это отсутствие врагов. Опыт — награда, а не условие
// продвижения боя.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Ev, Status};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-orbs-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn battle(name: &str, body: &str) -> Battle {
    let d = scratch(name);
    fs::write(d.join("c.json"), body).unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

#[test]
fn an_orb_out_of_reach_does_not_stop_the_victory() {
    // Радиус подбора 1, враг умирает на кольце 30000..45000 — орба недосягаема.
    // Один залп, одна волна: как только враг убит, бой обязан быть выигран.
    let mut b = battle(
        "victory",
        r#"{"mod":"core","seed":9,"hero":{"hp":100,"speed":0},
            "limits":{"pickup_radius":1,"spawn_inner":30000,"spawn_outer":40000},
            "enemies":[{"id":"slime","hp":5,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"damage","amount":5}]}],
            "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let status = b.run(50, None).unwrap();
    assert_eq!(b.living_count(), 0, "враг убит");
    assert_eq!(b.orb_count(), 1, "орба осталась вне радиуса — это и есть условие теста");
    assert!(b.events.iter().any(|e| matches!(e, Ev::Done)), "победа не должна ждать орбу");
    assert_eq!(status, Status::Done);
}

#[test]
fn an_orb_out_of_reach_does_not_block_opening_the_choice() {
    // Второе место, где орба держала бой: между волнами открывается выбор
    // улучшения, и прежнее условие «поле чисто» требовало и `orb_count() == 0`.
    // Недосягаемая орба запрещала выбор — а без выбора бой по зачистке стоит
    // вечно, потому что улучшение приходит только из меню.
    let mut b = battle(
        "choice",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"pickup_radius":1,"spawn_inner":30000,"spawn_outer":40000},
            "enemies":[{"id":"slime","hp":5,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"damage","amount":5}]}],
            "upgrades":[{"id":"sharp","effects":[{"kind":"add_damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]},
                     {"id":"w2","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    for _ in 0..20 {
        if b.awaiting_choice() {
            break;
        }
        b.step_once().unwrap();
    }
    assert!(b.orb_count() > 0, "орба недосягаема — это условие теста");
    assert!(
        b.awaiting_choice(),
        "выбор обязан открыться: врагов нет, а орба — награда, не преграда"
    );
}

#[test]
fn a_reachable_orb_is_still_picked_up_and_counts_as_xp() {
    // Обратная сторона правки: орбы не перестали собираться. Радиус подбора
    // покрывает кольцо — опыт приходит в том же тике, что смерть.
    let mut b = battle(
        "pickup",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"pickup_radius":100000,"spawn_inner":30000,"spawn_outer":40000},
            "enemies":[{"id":"slime","hp":5,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"damage","amount":5}]}],
            "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    b.run(20, None).unwrap();
    assert!(b.orb_count() == 0, "орба в радиусе подобрана");
    assert!(
        b.events.iter().any(|e| matches!(e, Ev::Pickup { xp } if *xp == 1)),
        "подбор дал опыт"
    );
}

#[test]
fn a_battle_without_any_upgrade_still_moves_to_the_next_wave() {
    // Соседний случай того же класса: открывать выбор нечего (пул улучшений
    // пуст), а `check_clear` на пустом предложении просто возвращался —
    // и бой по зачистке стоял на первой волне вечно. Выбирать нечего, значит
    // едем дальше, а не ждём невозможного выбора.
    let mut b = battle(
        "no-upgrades",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"pickup_radius":1,"spawn_inner":30000,"spawn_outer":40000},
            "enemies":[{"id":"slime","hp":5,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"damage","amount":5}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]},
                     {"id":"w2","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    b.run(20, None).unwrap();
    assert!(!b.awaiting_choice(), "выбора нет — предложение не открывается");
    assert!(
        b.events.iter().any(|e| matches!(e, Ev::Spawn { wave, .. } if wave == "core:w2")),
        "вторая волна обязана прийти: выбирать нечего, но бой не стоит"
    );
}
