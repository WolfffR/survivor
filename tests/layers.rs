//! Границы слоёв из ARCHITECTURE.md — проверяются исходником, а не обещанием.
//!
//! Раздел «Слои»: «Граница жёсткая. Нижний слой не знает о верхнем».
//! Порядок снизу вверх: sim → content → mods → present → app.
//!
//! Зачем тест: Rust не ругается на циклические зависимости между модулями
//! внутри крейта. `sim` может `use crate::save`, и это скомпилируется —
//! нарушение видно только тому, кто прочитал документ. Здесь оно падает.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Разрешённые зависимости каждого модуля. Если модуль начинает тянуть
/// что-то не из списка — это смена слоя, а не деталь реализации.
const ALLOWED: &[(&str, &[&str])] = &[
    // clock и rng — примитивы без зависимостей, им можно всё.
    ("clock", &[]),
    ("rng", &[]),
    // content: одни таблицы. items — таблицы предметов, лежат на том же слое.
    ("content", &["items", "rng"]),
    ("items", &["content", "rng"]),
    // sim — бой. Ниже него только таблицы и примитивы. Никакого save/render/ffi.
    ("sim", &["content", "items", "rng"]),
    // save — прикладной слой: пишет и читает состояние боя.
    ("save", &["content", "items", "sim", "rng"]),
    // render читает снимок мира, сам в sim не пишет.
    ("render", &["content", "sim", "ffi"]),
    // ffi — внешняя граница для Android.
    ("ffi", &["clock", "content", "render", "save", "sim", "items"]),
    ("jni", &["ffi"]),
];

/// Реальные модули крейта: по файлу `src/<имя>.rs` на каждый.
fn known_modules() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(src_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(stem) = name.strip_suffix(".rs") {
                out.insert(stem.to_string());
            }
        }
    }
    out
}

fn src_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Все `crate::<имя>` внутри файла — реальные зависимости модуля.
fn imports_of(module: &str) -> BTreeSet<String> {
    let path = src_dir().join(format!("{module}.rs"));
    let Ok(text) = fs::read_to_string(&path) else {
        return BTreeSet::new();
    };
    let mut found = BTreeSet::new();
    for line in text.lines() {
        // Комментарии не считаем: в doc-комментариях модули упоминаются
        // по смыслу, а не как зависимость.
        let code = line.trim_start();
        if code.starts_with("//") {
            continue;
        }
        let mut rest = code;
        while let Some(at) = rest.find("crate::") {
            rest = &rest[at + "crate::".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            // `crate::VERSION_CODE` — константа, не модуль. Считаем
            // зависимостью только имена, для которых есть файл модуля.
            if !name.is_empty() && known_modules().contains(&name) {
                found.insert(name);
            }
        }
    }
    found
}

#[test]
fn lower_layers_do_not_depend_on_upper() {
    let mut violations = Vec::new();
    for (module, allowed) in ALLOWED {
        let allowed: BTreeSet<String> = allowed.iter().map(|s| s.to_string()).collect();
        for dep in imports_of(module) {
            if dep == *module {
                continue;
            }
            if !allowed.contains(&dep) {
                violations.push(format!(
                    "{module} → {dep}: слой {module} не должен знать о {dep} \
                     (ARCHITECTURE.md, «Слои»)"
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "нарушены границы слоёв:\n{}",
        violations.join("\n")
    );
}

#[test]
fn sim_has_no_io_and_no_android() {
    // «sim — бой. Фиксированный тик, без IO, без файлов, без Android».
    let text = fs::read_to_string(src_dir().join("sim.rs")).expect("sim.rs не читается");
    let mut found = Vec::new();
    for (needle, what) in [
        ("std::fs", "файловый ввод-вывод"),
        ("std::io", "ввод-вывод"),
        ("jni_sys", "Android JNI"),
        ("crate::ffi", "внешняя граница"),
        ("crate::render", "рендер"),
    ] {
        // Ищем в коде, а не в комментариях.
        let in_code = text
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .any(|l| l.contains(needle));
        if in_code {
            found.push(format!("sim.rs содержит {needle} ({what})"));
        }
    }
    assert!(
        found.is_empty(),
        "sim обязан быть чистым слоем боя:\n{}",
        found.join("\n")
    );
}

#[test]
fn content_does_not_depend_on_sim_or_save() {
    // Таблицы не знают о бое и сейвах: иначе контент нельзя загрузить без
    // запущенного мира, а мод не поставить без всего приложения.
    let deps = imports_of("content");
    for forbidden in ["sim", "save", "render", "ffi", "jni"] {
        assert!(
            !deps.contains(forbidden),
            "content → {forbidden}: таблицы должны быть самостоятельными"
        );
    }
}
