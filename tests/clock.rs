// Игровое время: тик по СУММЕ миллисекунд, а не по числу кадров.
//
// Дефект, который это закрывает: приложение зовёт run_to(абсолютный тик), а
// перевод «прошло столько-то мс → столько-то тиков» при наивной реализации
// округляет КАЖДЫЙ кадр. При 60 FPS кадр 16 мс — это 0.96 тика, и после
// округления вниз тик не сдвигается НИКОГДА; при 30 FPS 33 мс — 1.98 тика, и
// бой идёт вдвое быстрее. Один сид, одинаковый ввод — и разный бой на разных
// телефонах. Поэтому проверяемое свойство здесь одно: 10 игровых секунд при
// 30, 60, 144 и рваном FPS дают ОДИН тик и ОДИН мир.

use std::ffi::CString;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, SimClock};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-clock-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Арена, которая обязана дойти до касания: герой стоит, враг идёт. Без
/// реального боя тест сравнивал бы пустоту — ошибка, которую я уже дважды
/// допускал в других тестах этого проекта.
fn arena(name: &str, extra_limits: &str) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":7,"hero":{{"hp":100000,"speed":0}},
                "limits":{{"max_alive":64,"pickup_radius":0{extra_limits}}},
                "enemies":[{{"id":"slime","hp":100000,"speed":8,"damage":5}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":2}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

/// Один и тот же забег, но темп кадров разный. `frames` — длительности кадров
/// в мс. Возвращает (тик, hp героя, позиция героя, живых, бонус).
fn run_frames(name: &str, frames: &[u32]) -> (u32, i32, i32, i32, usize, i32) {
    let mut battle = arena(name, "");
    let mut clock = SimClock::new(battle.tick_hz());
    for ms in frames {
        let target = clock.advance(*ms);
        if target > battle.tick() {
            battle.run(target, None).unwrap();
        }
    }
    let (x, y) = battle.hero_pos();
    (
        battle.tick(),
        battle.hero_hp(),
        x,
        y,
        battle.living_count(),
        battle.bonus(),
    )
}

/// Длительности кадров, которые в СУММЕ дают ровно `seconds` секунд.
///
/// `1000/fps` целым не выражается (30 FPS — это 33.33 мс), и 300 кадров по
/// 33 мс дают 9.9 с, а не 10: тест тогда мерил бы свою же арифметику, а не
/// часы. Поэтому граница каждого кадра считается от общего времени, а кадр —
/// разность соседних границ: остаток от деления не теряется ни на одном кадре.
fn frames_of(fps: u32, seconds: u32) -> Vec<u32> {
    let frames = fps * seconds;
    let mut out = Vec::with_capacity(frames as usize);
    let mut prev = 0u64;
    for k in 1..=frames {
        let boundary = (k as u64 * 1000) / fps as u64;
        out.push((boundary - prev) as u32);
        prev = boundary;
    }
    out
}

#[test]
fn ten_seconds_are_the_same_tick_at_any_fps() {
    // Ровно то, что назвал тимлид: 10 секунд при 30, 60 и 144 FPS.
    let hz = arena("hz", "").tick_hz();
    assert_eq!(hz, 60, "частота тиков по умолчанию");
    let want = 10 * hz;

    let a = run_frames("fps30", &frames_of(30, 10));
    let b = run_frames("fps60", &frames_of(60, 10));
    let c = run_frames("fps144", &frames_of(144, 10));

    assert_eq!(a.0, want, "30 FPS: 10 секунд — это {want} тиков, а не {}", a.0);
    assert_eq!(b.0, want, "60 FPS: 10 секунд — это {want} тиков");
    assert_eq!(c.0, want, "144 FPS: 10 секунд — это {want} тиков");

    // Тик — это ещё не всё: мир обязан совпасть целиком.
    assert_eq!(a, b, "30 и 60 FPS дали разный мир");
    assert_eq!(b, c, "60 и 144 FPS дали разный мир");

    // И бой обязан был состояться, иначе сравнивать нечего. Касание теперь
    // перекрытие тел (21 единица при радиусах 16+5), поэтому враг идёт
    // со скоростью 8: он обязан ДОЙТИ, а не проскочить окно за один шаг.
    assert!(a.1 < 100000, "герой обязан получить урон, иначе тест пустой");
}

#[test]
fn uneven_frames_lose_no_time() {
    // Рваный темп — реальность телефона: длительности кадров не равны.
    // Сумма та же (10 секунд), поэтому и тик обязан быть тем же.
    let hz = arena("uneven-hz", "").tick_hz();
    let mut frames = Vec::new();
    let mut total = 0u32;
    let pattern = [16u32, 17, 16, 33, 16, 8, 41];
    let mut i = 0;
    // Ровно 10 000 мс суммы: длительности неровные, время — нет.
    while total < 10_000 {
        let ms = pattern[i % pattern.len()].min(10_000 - total);
        frames.push(ms);
        total += ms;
        i += 1;
    }

    let r = run_frames("uneven", &frames);
    assert_eq!(
        r.0,
        10 * hz,
        "рваный темп дал тик {}, а 10 секунд — это {}",
        r.0,
        10 * hz
    );
    assert!(
        frames.len() > 200 && frames.iter().any(|ms| *ms != frames[0]),
        "кадры обязаны быть неровными, иначе тест проверяет ровный случай"
    );
}

#[test]
fn a_long_stall_does_not_play_a_minute_at_once() {
    // Приложение стояло минуту. Догонять её одним кадром — это фриз длиной в
    // минуту. Потолок кадра отбрасывает лишнее время; тест проверяет, что
    // отбрасывается, а не «проглатывается молча в тик».
    let mut clock = SimClock::new(60);
    let tick = clock.advance(60_000);
    assert_eq!(
        tick, 15,
        "кадр 60 с при потолке {} мс даёт 15 тиков, а не 3600: {tick}",
        clock.max_frame_ms()
    );
    assert_eq!(clock.elapsed_ms(), clock.max_frame_ms() as u64);
}

#[test]
fn a_pause_does_not_accumulate_time() {
    // Пауза проверяется по факту состояния боя через C-ABI — тем же путём,
    // которым идёт приложение. Цикл кадра на паузе обязан звать
    // clock_advance, и он не имеет права накопить время.
    let d = scratch("pause");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":100},
            "enemies":[{"id":"slime","hp":1000,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let dir = CString::new(d.to_str().unwrap()).unwrap();

    survivor::ffi_reset();
    assert_eq!(survivor::ffi_open(&dir), 0, "бой открылся");
    assert_eq!(survivor::ffi_set_paused(true), 0);

    // 20 кадров по 16 мс на паузе: тик обязан стоять на нуле.
    for _ in 0..20 {
        let tick = survivor::ffi_clock_advance(16).expect("часы заведены");
        assert_eq!(tick, 0, "на паузе время не копится: {tick} тиков");
    }
    let (ms, hz) = survivor::ffi_clock().unwrap();
    assert_eq!(ms, 0, "на паузе накопленное время не растёт: {ms} мс");
    assert_eq!(hz, 60, "частота из контента");

    // Сняли паузу — идём с того же тика, а не догоняем 19 отброшенных.
    assert_eq!(survivor::ffi_set_paused(false), 0);
    assert_eq!(survivor::ffi_clock_advance(16), Some(0), "первый кадр после паузы");
    assert_eq!(survivor::ffi_clock_advance(16), Some(1), "сумма 32 мс — это тик 1");
    survivor::ffi_reset();
}

#[test]
fn the_clock_starts_from_the_saved_tick_not_from_zero() {
    // После загрузки сейва бой стоит на сотом тике. Часы, начатые с нуля,
    // откатили бы его назад первым же кадром — а run() тик назад не двигает,
    // и бой замер бы молча.
    let mut clock = SimClock::new(60);
    clock.rebase(300);
    assert_eq!(clock.target_tick(), 300, "отсчёт от тика сейва");
    assert_eq!(clock.elapsed_ms(), 0, "время забега до сейва не восстанавливается");
    assert_eq!(clock.advance(100), 306, "через 100 мс — тик 306");
}

#[test]
fn tick_rate_comes_from_content() {
    // Частота — правило игры из JSON, а не константа: 30 тиков в секунду
    // законны, и тогда 10 секунд — это 300 тиков.
    let d = scratch("rate");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},"limits":{"tick_hz":30},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let battle = Battle::new(load_dir(&d).unwrap()).unwrap();
    assert_eq!(battle.tick_hz(), 30);

    // Кадрами, а не одним куском: кадр длиннее потолка догона отбрасывается,
    // и одиночный «кадр 10 с» — это проверка потолка, а не частоты.
    let mut clock = SimClock::new(battle.tick_hz());
    let mut tick = 0;
    for ms in frames_of(60, 10) {
        tick = clock.advance(ms);
    }
    assert_eq!(tick, 300, "30 Гц: 10 секунд — 300 тиков, а не {tick}");
}

#[test]
fn a_zero_tick_rate_is_refused_by_the_loader() {
    // Ноль тиков в секунду — не частота. Часы страхуются `max(1)`, но контент
    // обязан падать: иначе мод с `tick_hz: 0` играет в 1 тик в секунду и никто
    // не понимает почему.
    let d = scratch("zero");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},"limits":{"tick_hz":0},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let e = load_dir(&d).expect_err("tick_hz = 0 обязан не загрузиться");
    let text = format!("{e:?}");
    assert!(text.contains("tick_hz"), "ошибка обязана называть поле: {text}");
}

#[test]
fn a_loaded_battle_keeps_its_clock_at_the_saved_tick() {
    // Проверка того же свойства через C-ABI, но на пути СОХРАНЕНИЕ → загрузка:
    // часы заводит не кто-то снаружи, а сама загрузка боя. Иначе приложение
    // после «продолжить» зовёт clock_advance и получает тик меньше текущего —
    // run() назад не двигает, и бой замирает без единой ошибки.
    let d = scratch("reload");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100000,"speed":1},"limits":{"tick_hz":60},
            "enemies":[{"id":"slime","hp":100000,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let dir = CString::new(d.to_str().unwrap()).unwrap();
    let save = d.join("run.save");
    let save_c = CString::new(save.to_str().unwrap()).unwrap();

    survivor::ffi_reset();
    assert_eq!(survivor::ffi_open(&dir), 0);
    for _ in 0..5 {
        let tick = survivor::ffi_clock_advance(100).unwrap();
        survivor::ffi_tick_to(tick);
    }
    let mut st = [0i32; 7];
    assert_eq!(survivor::ffi_state(&mut st), 0);
    let saved_tick = st[0];
    assert_eq!(saved_tick, 30, "5 кадров по 100 мс при 60 Гц — тик 30");
    assert_eq!(survivor::ffi_save(&save_c, &dir), 0, "сейв записан");

    survivor::ffi_reset();
    assert_eq!(survivor::ffi_load(&save_c, &dir), 0, "сейв загружен");
    let mut st2 = [0i32; 7];
    assert_eq!(survivor::ffi_state(&mut st2), 0);
    assert_eq!(st2[0], saved_tick, "бой продолжается с тика сейва");

    // Кадр после загрузки: время отсчитывается ОТ ТИКА СЕЙВА.
    assert_eq!(
        survivor::ffi_clock_advance(100),
        Some(saved_tick as u32 + 6),
        "через 100 мс после загрузки — тик сейва + 6"
    );
    survivor::ffi_reset();
}
