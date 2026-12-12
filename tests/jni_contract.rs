// JNI-контракт: каждый `native`-метод Native.java обязан иметь мост
// `Java_com_wolf_survivor_Native_<метод>` в src/jni.rs.
//
// Зачем: `survivor_*` — это C-ABI, а Java объявляет JNI-методы. Раньше `.so`
// экспортировала только C-ABI: System.loadLibrary проходил, а первый же вызов
// на телефоне падал UnsatisfiedLinkError. APK при этом собиралась,
// подписывалась и выглядела живой.
//
// Проверка идёт по ИСХОДНИКУ, а не по target/debug/libsurvivor.so: cargo test
// не пересобирает cdylib под этот тест, и первая версия теста читала устаревший
// артефакт — мутация «убрать мост» проходила зелёной. Артефакт проверяется
// только если он свежее исходника; окончательная проверка экспорта для arm64 —
// в build_android.sh (`JNI: N символов из M строк с native`), и та падает
// кодом 8, если символа нет.

use std::path::Path;
use std::process::Command;
use std::time::SystemTime;

const JAVA: &str = "android/app/src/main/java/com/wolf/survivor/Native.java";
const BRIDGE: &str = "src/jni.rs";
const SO: &str = "target/debug/libsurvivor.so";

fn native_methods() -> Vec<String> {
    let text = std::fs::read_to_string(JAVA).expect("Native.java читается");
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with("public static native") {
            continue;
        }
        let name: String = line
            .split('(')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .last()
            .unwrap_or("")
            .to_string();
        assert!(!name.is_empty(), "не разобрал объявление: {line}");
        out.push(name);
    }
    out
}

fn bridge_source() -> String {
    std::fs::read_to_string(BRIDGE).expect("src/jni.rs читается")
}

fn has_bridge(source: &str, method: &str) -> bool {
    // Именно объявление экспортируемой функции: `#[no_mangle] pub extern
    // "system" fn Java_..._<метод>(`. Комментарий или вызов не считаются.
    let want = format!("fn Java_com_wolf_survivor_Native_{method}(");
    source.lines().any(|l| {
        let l = l.trim();
        !l.starts_with("//") && l.contains("extern") && l.contains(&want)
    })
}

#[test]
fn every_native_method_has_its_jni_bridge() {
    let methods = native_methods();
    assert!(
        methods.len() >= 20,
        "ожидалось не меньше 20 native-методов, нашли {}: {methods:?}",
        methods.len()
    );
    let src = bridge_source();
    let missing: Vec<&String> = methods
        .iter()
        .filter(|m| !has_bridge(&src, m))
        .collect();
    assert!(
        missing.is_empty(),
        "в {BRIDGE} нет JNI-моста для {missing:?} — на телефоне будет UnsatisfiedLinkError"
    );
}

#[test]
fn no_bridge_without_a_java_method() {
    // Обратная сторона: мост под метод, которого нет в Java, — опечатка
    // в имени или забытое объявление. Оба случая надо видеть.
    let methods = native_methods();
    let src = bridge_source();
    let mut orphans = Vec::new();
    for line in src.lines() {
        let line = line.trim();
        if !line.contains("fn Java_com_wolf_survivor_Native_") || line.starts_with("//") {
            continue;
        }
        let after = line
            .split("fn Java_com_wolf_survivor_Native_")
            .nth(1)
            .unwrap_or("");
        let name: String = after.chars().take_while(|c| *c != '(').collect();
        if !methods.iter().any(|m| m == &name) {
            orphans.push(name);
        }
    }
    assert!(orphans.is_empty(), "мост без метода в Java: {orphans:?}");
}

/// Если артефакт свежее исходника — сверяем и его: символ обязан быть
/// реально экспортирован. Устаревший .so не проверяем: он ничего не доказывает.
#[test]
fn a_fresh_artifact_exports_every_bridge() {
    let fresh = match (
        std::fs::metadata(SO).and_then(|m| m.modified()),
        std::fs::metadata(BRIDGE).and_then(|m| m.modified()),
    ) {
        (Ok(so), Ok(src)) => so > src && so > SystemTime::now() - std::time::Duration::from_secs(600),
        _ => false,
    };
    if !fresh {
        eprintln!("пропуск: {SO} не свежее {BRIDGE}, сверять нечего");
        return;
    }
    let out = Command::new("nm")
        .args(["-D", "--defined-only", SO])
        .output()
        .expect("nm запускается");
    let text = String::from_utf8_lossy(&out.stdout);
    let exported: Vec<&str> = text
        .lines()
        .filter_map(|l| l.split_whitespace().last())
        .filter(|s| s.starts_with("Java_com_wolf_survivor_Native_"))
        .collect();
    assert!(
        exported.len() >= native_methods().len(),
        "в {SO} экспортировано {} JNI-символов при {} методах",
        exported.len(),
        native_methods().len()
    );
}
