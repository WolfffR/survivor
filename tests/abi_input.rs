// Контракт ввода через C-ABI: без него телефон показывает мёртвую картинку.
// Проверяем не «функция вернула 0», а что состояние боя реально изменилось.
//
// ВАЖНО: C-ABI держит бой в глобальной статике (как и в приложении — оно
// тоже одно). Поэтому тесты этого файла обязаны идти последовательно:
// параллельный запуск ловит чужое состояние и падает случайно.
// Запуск: cargo test --test abi_input -- --test-threads=1

use std::ffi::{CStr, CString};
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-input-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn write_arena(dir: &std::path::Path, speed: i32) {
    fs::write(
        dir.join("c.json"),
        format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":{speed}}},
                "enemies":[{{"id":"slime","hp":1,"speed":0}}],
                "upgrades":[{{"id":"sharp","effects":[{{"kind":"add_damage","amount":5}}]}},
                            {{"id":"wide","effects":[{{"kind":"add_damage","amount":2}}]}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}},
                         {{"id":"w2","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
        ),
    )
    .unwrap();
}

/// Состояние: [tick, hp, x, y, alive, pending]
fn state() -> [i32; 7] {
    let mut out = [0i32; 7];
    let code = survivor::ffi_state(&mut out);
    assert_eq!(code, 0, "состояние читается");
    out
}

#[test]
fn moving_the_hero_through_the_abi_changes_its_position() {
    let dir = scratch("move");
    write_arena(&dir, 100);
    survivor::ffi_reset();
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&d), 0, "бой открылся");

    let before = state();
    assert_eq!(before[2], 0, "герой стартует в нуле по x");
    assert_eq!(before[3], 0, "герой стартует в нуле по y");

    // вправо
    assert_eq!(survivor::ffi_set_move(1, 0), 0);
    assert_eq!(survivor::ffi_tick_to(5), 0);
    let after = state();
    assert_eq!(after[2], 500, "пять тиков по 100 = 500 по x");
    assert_eq!(after[3], 0, "по y не сдвинулся");

    // стоп
    assert_eq!(survivor::ffi_set_move(0, 0), 0);
    assert_eq!(survivor::ffi_tick_to(9), 0);
    assert_eq!(state()[2], 500, "после стопа не двигается");
}

#[test]
fn diagonal_move_is_not_faster_than_axial() {
    let dir_a = scratch("diag-a");
    write_arena(&dir_a, 100);
    survivor::ffi_reset();
    let da = CString::new(dir_a.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&da), 0);
    survivor::ffi_set_move(1, 1);
    survivor::ffi_tick_to(1);
    let diag = state();

    let dir_b = scratch("diag-b");
    write_arena(&dir_b, 100);
    survivor::ffi_reset();
    let db = CString::new(dir_b.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&db), 0);
    survivor::ffi_set_move(1, 0);
    survivor::ffi_tick_to(1);
    let axial = state();

    assert_eq!(axial[2], 100, "по оси ровно скорость");
    // диагональ: 100 * 7071/10000 = 70
    assert_eq!(diag[2], 70, "диагональ нормирована");
    assert_eq!(diag[3], 70, "по обеим осям одинаково");
}

#[test]
fn direction_outside_unit_range_is_refused() {
    let dir = scratch("bad-dir");
    write_arena(&dir, 100);
    survivor::ffi_reset();
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&d), 0);
    assert_eq!(survivor::ffi_set_move(2, 0), 10, "2 недопустимо");
    assert_eq!(survivor::ffi_set_move(0, -3), 10, "-3 недопустимо");
    // после отказа движение не включилось
    survivor::ffi_tick_to(3);
    assert_eq!(state()[2], 0, "отказ не должен включать движение");
}

#[test]
fn choice_options_appear_only_when_the_wave_is_cleared() {
    let dir = scratch("choice");
    // Скорость 1: контент обязан быть играбельным (0 теперь отвергается),
    // но на проверку выбора улучшения это не влияет.
    write_arena(&dir, 1);
    survivor::ffi_reset();
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&d), 0);

    let mut buf = vec![0u8; 256];
    let n = survivor::ffi_choice_options(&mut buf, ',');
    assert_eq!(n, 0, "пока волна жива, выбора нет");

    // убиваем врага и доводим до зачистки
    assert_eq!(survivor::ffi_kill_all(), 0);
    survivor::ffi_tick_to(2);

    let n = survivor::ffi_choice_options(&mut buf, ',');
    assert!(n > 0, "после зачистки выбор открылся");
    let text = CStr::from_bytes_until_nul(&buf).unwrap().to_str().unwrap();
    assert!(text.contains("sharp"), "в выборе есть sharp: {text}");
    assert!(text.contains("wide"), "в выборе есть wide: {text}");
    assert_eq!(state()[5], 1, "флаг pending поднят");
}

#[test]
fn choosing_through_the_abi_raises_damage_bonus() {
    let dir = scratch("pick");
    write_arena(&dir, 1);
    survivor::ffi_reset();
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&d), 0);

    survivor::ffi_kill_all();
    survivor::ffi_tick_to(2);
    assert_eq!(state()[5], 1, "выбор открыт");

    let key = CString::new("core:sharp").unwrap();
    assert_eq!(survivor::ffi_choose(&key), 0, "выбор принят");
    assert_eq!(state()[5], 0, "после выбора флаг снят");
    assert_eq!(survivor::ffi_bonus(), 5, "sharp дал +5 урона");
}

#[test]
fn choosing_an_unknown_key_is_refused_without_side_effects() {
    let dir = scratch("bad-pick");
    write_arena(&dir, 1);
    survivor::ffi_reset();
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&d), 0);
    survivor::ffi_kill_all();
    survivor::ffi_tick_to(2);

    let bad = CString::new("core:нет-такого").unwrap();
    assert_eq!(survivor::ffi_choose(&bad), 11, "неизвестный ключ отвергнут");
    assert_eq!(survivor::ffi_bonus(), 0, "бонус не изменился");
    assert_eq!(state()[5], 1, "выбор остался открыт — можно выбрать снова");
}

#[test]
fn input_without_an_open_battle_reports_its_own_code() {
    survivor::ffi_reset();
    assert_eq!(survivor::ffi_set_move(1, 0), 9, "нет боя — код 9");
    let k = CString::new("core:sharp").unwrap();
    assert_eq!(survivor::ffi_choose(&k), 9, "нет боя — код 9");
    let mut out = [0i32; 7];
    assert_eq!(survivor::ffi_state(&mut out), 9, "нет боя — код 9");
}

/// Сейв и загрузка через C-ABI: то, чем пользуется приложение. Проверяется
/// не «код 0», а то, что бой после загрузки стоит на записанном тике и поле
/// пустое, а не населено заново первой волной.
#[test]
fn a_save_written_through_the_abi_comes_back_at_the_same_tick() {
    let dir = scratch("save-abi");
    write_arena(&dir, 100); // герой едет
    survivor::ffi_reset();
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_open(&d), 0, "бой открылся");
    survivor::ffi_set_move(1, 0);
    assert_eq!(survivor::ffi_tick_to(3), 0);
    let before = state();
    assert_eq!(before[0], 3, "тик 3");
    assert!(before[2] > 0, "герой реально уехал — иначе сейв ничего не проверяет");

    let save_path = dir.join("run.save");
    let p = CString::new(save_path.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_save(&p, &d), 0, "сейв записан");
    assert!(save_path.exists(), "файл сейва на диске");

    // Новый бой с нуля, чтобы загрузка действительно что-то поменяла.
    survivor::ffi_reset();
    assert_eq!(survivor::ffi_open(&d), 0);
    survivor::ffi_tick_to(1);
    assert_eq!(state()[0], 1, "контроль: свежий бой на первом тике");

    assert_eq!(survivor::ffi_load(&p, &d), 0, "сейв поднялся");
    let after = state();
    assert_eq!(after[0], before[0], "тик из сейва, а не ноль");
    assert_eq!(after[2], before[2], "позиция героя из сейва");
}

#[test]
fn a_save_from_another_content_set_is_refused_with_its_own_code() {
    let dir = scratch("save-mod");
    write_arena(&dir, 100);
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    survivor::ffi_reset();
    assert_eq!(survivor::ffi_open(&d), 0);
    let save_path = dir.join("run.save");
    let p = CString::new(save_path.to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_save(&p, &d), 0);

    // Другой контент: тот же мод, другая версия — сейв не его.
    let other = scratch("save-mod-other");
    fs::write(
        other.join("c.json"),
        r#"{"mod":"core","version":"2","hero":{"hp":100,"speed":100},
            "enemies":[{"id":"slime","hp":1,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let o = CString::new(other.to_str().unwrap()).unwrap();
    assert_eq!(
        survivor::ffi_load(&p, &o),
        17,
        "сейв от другого набора контента — свой код, а не «начать заново»"
    );

    // А без файла — 16, и это отдельный код: «не читается» ≠ «чужой».
    let missing = CString::new(dir.join("nope.save").to_str().unwrap()).unwrap();
    assert_eq!(survivor::ffi_load(&missing, &d), 16, "нет файла — код 16");
}

#[test]
fn progress_comes_through_the_abi_and_lies_inside_the_battle() {
    // Приложению нужно видеть уровень и опыт, а не только hp: без этого
    // награда ступени не рисуется на HUD, и игрок не знает, что получил.
    let dir = scratch("progress");
    fs::write(
        dir.join("c.json"),
        r#"{"mod":"core","seed":3,"hero":{"hp":100,"speed":1},
            "limits":{"pickup_radius":200000,"spawn_inner":30000,"spawn_outer":40000},
            "levels":[{"at":1,"effects":[{"kind":"add_damage","amount":5}]},
                      {"at":3,"effects":[{"kind":"add_damage","amount":7}]}],
            "enemies":[{"id":"slime","hp":5,"speed":0,"damage":0}],
            "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:slime","count":4}]}]}"#,
    )
    .unwrap();
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    survivor::ffi_reset();
    assert_eq!(survivor::ffi_open(&d), 0);

    assert_eq!(
        survivor::ffi_progress(),
        Some((0, 0)),
        "на старте ни опыта, ни ступеней"
    );

    // Порция выходит на тике 1: до него врагов нет, и killAll убил бы пустоту.
    survivor::ffi_tick_to(1);
    survivor::ffi_kill_all();
    survivor::ffi_tick_to(3);
    assert_eq!(
        survivor::ffi_progress(),
        Some((2, 4)),
        "четыре опыта перекрыли обе ступени — это видно через C-ABI"
    );
    assert_eq!(survivor::ffi_bonus(), 12, "и награды применились к бою");

    // Опыт отдаётся двумя половинами: склеенные обратно они дают ровно то,
    // что накоплено. Обрезок до i32 соврал бы молча на большом счётчике.
    let mut raw = [0i32; 3];
    assert_eq!(survivor::ffi_progress_into(&mut raw, 3), 0);
    let xp = ((raw[2] as u32 as u64) << 32) | (raw[1] as u32 as u64);
    assert_eq!((raw[0], xp), (2, 4), "уровень и опыт в одной раскладке");
}

#[test]
fn progress_refuses_a_short_buffer_instead_of_writing_past_it() {
    survivor::ffi_reset();
    let mut small = [0i32; 2];
    assert_eq!(
        survivor::ffi_progress_into(&mut small, 2),
        2,
        "буфер короче трёх чисел — отказ, а не запись за границей"
    );
    assert_eq!(
        survivor::ffi_progress(),
        None,
        "боя нет — прогресса нет, и это отдельный ответ, а не нули"
    );
}
