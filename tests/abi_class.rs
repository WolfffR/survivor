// Выбор класса через C-ABI — то, что реально зовёт Java.
//
// ВАЖНО: этот файл делит глобальный `static BATTLE` с остальными тестами
// C-ABI, поэтому гоняется с `--test-threads=1` (см. шапку abi_input.rs).
// Параллельный прогон ловит чужое состояние и падает СЛУЧАЙНО.

use std::ffi::CString;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{ffi_class_options, ffi_current_class, ffi_open_with_class, ffi_reset, ffi_state};

fn scratch(name: &str) -> PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-abicls-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

const CONTENT: &str = r#"{"mod":"core","seed":0,"version":"1.0.0",
  "hero":{"hp":100,"speed":5},
  "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},
             "effects":[{"kind":"damage","amount":7}]}],
  "classes":[{"id":"tank","hp":250,"speed":40},{"id":"glass","hp":70,"speed":90},
             {"id":"amulet","hp":1,"speed":1},{"id":"brick","hp":300,"speed":3}],
  "class":"core:tank",
  "enemies":[{"id":"slime","hp":100000,"speed":0}],
  "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]
}"#;

fn dir() -> PathBuf {
    let d = scratch("c");
    fs::write(d.join("c.json"), CONTENT).unwrap();
    d
}

#[test]
fn the_menu_comes_from_the_content_through_the_abi() {
    // UI показывает меню ДО старта боя, поэтому список классов обязан
    // читаться без открытия боя. Порядок — по ключу, не по файлу.
    let d = dir();
    let c = CString::new(d.to_str().unwrap()).unwrap();
    let list = ffi_class_options(&c, ',').expect("список обязан прочитаться");
    assert_eq!(
        list, "core:amulet,core:brick,core:glass,core:tank",
        "меню из контента, по алфавиту"
    );
}

#[test]
fn opening_with_a_class_sets_it_and_its_stats_for_the_run() {
    let d = dir();
    let c = CString::new(d.to_str().unwrap()).unwrap();
    let pick = CString::new("core:glass").unwrap();
    ffi_reset();
    assert_eq!(ffi_open_with_class(&c, &pick), 0, "бой открылся выбранным классом");
    assert_eq!(ffi_current_class().as_deref(), Some("core:glass"), "класс боя — выбранный");
    let mut st = [0i32; 7];
    assert_eq!(ffi_state(&mut st), 0);
    assert_eq!(st[1], 70, "hp класса glass, а не tank из контента до первого тика");
    ffi_reset();
}

#[test]
fn an_empty_key_keeps_the_class_the_content_declares() {
    // Приложение может не показывать меню (старый экран) — тогда играет
    // объявленный класс, а не «никакой».
    let d = dir();
    let c = CString::new(d.to_str().unwrap()).unwrap();
    let none = CString::new("").unwrap();
    ffi_reset();
    assert_eq!(ffi_open_with_class(&c, &none), 0);
    assert_eq!(ffi_current_class().as_deref(), Some("core:tank"));
    ffi_reset();
}

#[test]
fn a_class_the_content_does_not_declare_is_refused_with_code_5() {
    // Свой код: 5, а не общий 4 (контент не прочитался). По 4 приложение
    // пошло бы искать битый json, а беда в том, что класс исчез из мода.
    let d = dir();
    let c = CString::new(d.to_str().unwrap()).unwrap();
    let ghost = CString::new("core:ghost").unwrap();
    ffi_reset();
    assert_eq!(ffi_open_with_class(&c, &ghost), 5);
    ffi_reset();
}
