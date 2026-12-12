// Игровой цикл: последовательность, которую делает GameView.run(), не падает
// и даёт непустые кадры.
//
// Телефон дал: native ok, контент грузится, 60 Гц. Теперь проверяем то,
// что делает цикл каждый кадр: setMove -> clockAdvance -> draw -> framePtr.

use std::ffi::CString;
use std::path::PathBuf;

fn content() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("android/app/src/main/assets/content")
}

fn open() -> CString {
    let d = content();
    let c = CString::new(d.to_str().unwrap()).unwrap();
    survivor::ffi_reset();
    assert_eq!(survivor::ffi_open(&c), 0, "бой открылся");
    c
}

#[test]
fn the_frame_loop_produces_pixels() {
    let _d = open();
    let (w, h) = (180u32, 320u32);

    // 1. Ввод как состояние.
    assert_eq!(survivor::ffi_set_move(1, 0), 0, "направление принято");

    // 2. Часы: 30 кадров по 16 мс.
    let mut tick = 0;
    for _ in 0..30 {
        match survivor::ffi_clock_advance(16) {
            Some(t) => tick = t,
            None => panic!("clockAdvance отказал"),
        }
    }
    assert!(tick > 0, "за 30 кадров обязан пройти хоть один тик, вышло {tick}");

    // 3. Кадр в буфер библиотеки.
    assert_eq!(survivor::ffi_draw(tick, w, h), 0, "кадр нарисован");

    // 4. Указатель и длина.
    let (ptr, len) = survivor::ffi_frame_ptr();
    assert!(ptr != 0, "указатель на кадр не нулевой");
    assert_eq!(len, w * h * 3, "длина кадра = w*h*3 байта RGB8");

    // 5. В кадре есть не только фон: герой или враг должны оставить пиксели.
    let px = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    let mut colors = std::collections::HashSet::new();
    for chunk in px.chunks_exact(3) {
        colors.insert((chunk[0], chunk[1], chunk[2]));
    }
    assert!(
        colors.len() >= 2,
        "в кадре обязан быть не только фон, а цветов: {}",
        colors.len()
    );
}

#[test]
fn the_hero_moves_when_input_is_held() {
    let _d = open();
    let mut out = [0i32; 7];
    assert_eq!(survivor::ffi_state(&mut out), 0);
    let x0 = out[2];

    survivor::ffi_set_move(1, 0);
    let mut tick = 0;
    for _ in 0..30 {
        if let Some(t) = survivor::ffi_clock_advance(16) {
            tick = t;
        }
    }
    // Шагает бой draw (он зовёт run), а не сами часы: часы только считают тик.
    assert_eq!(survivor::ffi_draw(tick, 180, 320), 0, "бой дошагал до тика");
    let mut after = [0i32; 7];
    assert_eq!(survivor::ffi_state(&mut after), 0);
    assert!(
        after[2] > x0,
        "герой обязан сдвинуться вправо: было {x0}, стало {}",
        after[2]
    );

    // отпустили — стоит
    survivor::ffi_set_move(0, 0);
    let mut tick2 = 0;
    for _ in 0..30 {
        if let Some(t) = survivor::ffi_clock_advance(16) {
            tick2 = t;
        }
    }
    assert_eq!(survivor::ffi_draw(tick2, 180, 320), 0);
    let mut stop = [0i32; 7];
    assert_eq!(survivor::ffi_state(&mut stop), 0);
    assert_eq!(stop[2], after[2], "после отпускания не двигается");
}

#[test]
fn a_bad_size_is_reported_not_panicking() {
    let _d = open();
    // Нулевой размер: кадр не должен ронять библиотеку через FFI.
    let code = survivor::ffi_draw(1, 0, 0);
    assert_ne!(code, -1, "код возврата, а не паника");
}

#[test]
fn frames_are_deterministic_for_the_same_tick() {
    let _d = open();
    let (w, h) = (120u32, 200u32);
    survivor::ffi_set_move(1, 1);
    let mut tick = 0;
    for _ in 0..20 {
        if let Some(t) = survivor::ffi_clock_advance(16) {
            tick = t;
        }
    }

    assert_eq!(survivor::ffi_draw(tick, w, h), 0);
    let (p1, l1) = survivor::ffi_frame_ptr();
    let first: Vec<u8> =
        unsafe { std::slice::from_raw_parts(p1 as *const u8, l1 as usize) }.to_vec();

    assert_eq!(survivor::ffi_draw(tick, w, h), 0);
    let (p2, l2) = survivor::ffi_frame_ptr();
    let second: Vec<u8> =
        unsafe { std::slice::from_raw_parts(p2 as *const u8, l2 as usize) }.to_vec();

    assert_eq!(first, second, "тот же тик — тот же кадр");
}
