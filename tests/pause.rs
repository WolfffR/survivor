// Два флага паузы — и они НЕ связаны.
//
// 1) Блок ввода не останавливает бой: экран меню забирает касания, волна идёт.
// 2) Пауза сима не копится в очередь тиков: снял паузу — бой с того же номера,
//    а не догоняет пропущенное пачкой.
// 3) Потеря фокуса сбрасывает зажатый стик, иначе герой идёт сам без пальца.

use std::ffi::CString;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-pause-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Герой со скоростью 100, один медленный враг, две волны. `waves_at`
/// задаёт расписание, чтобы бой не заканчивался за пару тиков сам.
fn battle(name: &str, schedule: &str) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":100}},
                "enemies":[{{"id":"slime","hp":1000,"speed":0}}],
                "waves":[{{"id":"w1"{schedule},"spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

#[test]
fn pause_stops_ticks_and_does_not_bank_them() {
    let mut b = battle("bank", "");
    for _ in 0..3 {
        b.step_once().unwrap();
    }
    assert_eq!(b.tick(), 3, "три шага — тик 3");

    b.set_paused(true);
    for _ in 0..50 {
        b.step_once().unwrap();
    }
    assert_eq!(b.tick(), 3, "на паузе тик не идёт");

    b.set_paused(false);
    b.step_once().unwrap();
    assert_eq!(
        b.tick(),
        4,
        "после паузы бой идёт с того же места: пропущенные тики не догоняются"
    );
}

#[test]
fn paused_run_reports_paused_instead_of_timeout() {
    let mut b = battle("status", "");
    b.set_paused(true);
    let status = b.run(100, None).unwrap();
    assert_eq!(status, survivor::Status::Paused, "прогон на паузе — Paused");
    assert_eq!(b.tick(), 0, "ни одного тика не прошло");
}

#[test]
fn blocked_input_does_not_stop_the_battle() {
    let mut b = battle("input", "");
    b.set_input_blocked(true);
    assert!(b.set_move(1, 0).is_err(), "ввод закрыт — команда отвергнута");

    b.step_once().unwrap();
    b.step_once().unwrap();
    assert_eq!(b.tick(), 2, "бой идёт при заблокированном вводе");

    b.set_input_blocked(false);
    b.set_move(1, 0).unwrap();
    b.step_once().unwrap();
    assert_eq!(b.hero_pos().0, 100, "ввод открылся — герой поехал");
}

#[test]
fn pause_does_not_block_input_and_the_other_way_round() {
    // Это и есть «два флага, и они не связаны»: одно не подменяет другое.
    let mut b = battle("indep", "");
    b.set_paused(true);
    assert!(b.set_move(1, 0).is_ok(), "пауза не закрывает ввод");
    assert!(!b.input_blocked(), "пауза не поднимает флаг ввода");

    b.set_paused(false);
    b.set_input_blocked(true);
    assert!(!b.paused(), "блок ввода не ставит паузу");
    assert!(b.set_move(0, 1).is_err(), "ввод закрыт");
}

#[test]
fn focus_lost_releases_the_stick_and_keeps_the_hero_still() {
    let mut b = battle("focus", "");
    b.set_move(1, 0).unwrap();
    for _ in 0..5 {
        b.step_once().unwrap();
    }
    let before = b.hero_pos();
    assert_eq!(before.0, 500, "герой доехал до 500");

    b.focus_lost();
    for _ in 0..5 {
        b.step_once().unwrap();
    }
    assert_eq!(b.hero_pos(), before, "сброшенный стик не двигает героя");
    assert!(b.input_blocked(), "пока фокуса нет, ввод закрыт");

    b.focus_gained();
    b.step_once().unwrap();
    assert_eq!(
        b.hero_pos(),
        before,
        "возврат фокуса не восстанавливает направление — палец давно отпущен"
    );
    b.set_move(0, 1).unwrap();
    b.step_once().unwrap();
    assert_eq!(b.hero_pos().1, before.1 + 100, "после возврата фокуса ввод работает");
}

// --- тот же контракт через C-ABI: приложение зовёт именно эти функции ---

fn open_abi(name: &str) -> CString {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":100},
            "enemies":[{"id":"slime","hp":1000,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    survivor::ffi_reset();
    let c = CString::new(d.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&c), 0, "бой открылся");
    CString::new(d.join("c.json").to_str().unwrap()).unwrap()
}

#[test]
fn flags_are_exposed_to_the_app_and_move_is_refused_with_its_own_code() {
    let _keep = open_abi("abi");
    assert_eq!(survivor::ffi_flags_get(), Some((false, false)), "сначала оба флага сняты");

    assert_eq!(survivor::ffi_set_paused(true), 0);
    assert_eq!(survivor::ffi_flags_get(), Some((true, false)), "пауза видна приложению");

    // Бой на паузе, ввод при этом открыт — отдельный код 10 не должен вылезти.
    assert_eq!(survivor::ffi_set_move(1, 0), 0, "пауза не закрывает ввод");

    assert_eq!(survivor::ffi_set_paused(false), 0);
    assert_eq!(survivor::ffi_set_input_blocked(true), 0);
    assert_eq!(
        survivor::ffi_set_move(1, 0),
        14,
        "заблокированный ввод — свой код 14, а не 10 (ошибка направления)"
    );

    assert_eq!(survivor::ffi_focus(false), 0);
    assert_eq!(survivor::ffi_flags_get(), Some((false, true)), "фокус потерян — ввод закрыт");
    assert_eq!(survivor::ffi_focus(true), 0);
    assert_eq!(survivor::ffi_flags_get(), Some((false, false)), "фокус вернулся — ввод открыт");
    assert_eq!(survivor::ffi_set_move(1, 0), 0, "ввод снова работает");
}

#[test]
fn abi_pause_does_not_advance_the_tick() {
    let _keep = open_abi("abi-tick");
    assert_eq!(survivor::ffi_tick_to(3), 0);
    let mut st = [0i32; 7];
    survival_state(&mut st);
    assert_eq!(st[0], 3, "три тика прошли");

    survivor::ffi_set_paused(true);
    assert_eq!(survivor::ffi_tick_to(50), 0, "прогон на паузе не ошибка");
    survival_state(&mut st);
    assert_eq!(st[0], 3, "пауза не пропустила ни одного тика");

    survivor::ffi_set_paused(false);
    assert_eq!(survivor::ffi_tick_to(5), 0);
    survival_state(&mut st);
    assert_eq!(st[0], 5, "сняли паузу — тик пошёл с того же места, без догона");
}

fn survival_state(out: &mut [i32; 7]) {
    assert_eq!(survivor::ffi_state(out), 0, "состояние читается");
}
