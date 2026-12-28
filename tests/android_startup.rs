// Проверка: последовательность вызовов, которую делает MainActivity.render(),
// не падает и не возвращает неожиданных кодов.
//
// Зачем: телефон не подключён, эмулятор не поднимается. Но Java-часть зовёт
// ровно эти функции в ровно этом порядке — значит проверить можно здесь,
// с настоящей библиотекой, а не с моком.

use std::ffi::CString;
use std::fs;

fn content_dir() -> std::path::PathBuf {
    // Повторяем unpackContent(): файлы из assets/content рядом.
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("android/app/src/main/assets/content");
    src
}

#[test]
fn the_startup_sequence_does_not_fail() {
    let dir = content_dir();
    assert!(dir.exists(), "нет assets/content: {}", dir.display());

    // 1. Native.version() — первое, что зовёт Java. Падение здесь = чёрный экран.
    let v = survivor::ffi_version();
    assert!(v > 0, "версия обязана быть > 0, получили {v}");

    // 2. unpackContent() — распаковка. Здесь только чтение каталога.
    //    Проверяем, что оба файла контента читаются.
    let mut files = Vec::new();
    for e in fs::read_dir(&dir).expect("каталог content читается") {
        let e = e.expect("элемент каталога");
        if e.file_name().to_string_lossy().ends_with(".json") {
            files.push(e.path());
        }
    }
    assert!(!files.is_empty(), "в assets/content нет json — unpackContent бросит IOException");

    // 3. Native.enemyCount(dir) — после распаковки.
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    let n = survivor::ffi_enemy_count(&d);
    assert!(
        n >= 0,
        "enemyCount вернул {n}: значит контент не загрузился (код -1)"
    );

    // 4. Native.open(dir) — открытие боя для часов.
    survivor::ffi_reset();
    let opened = survivor::ffi_open(&d);
    assert_eq!(opened, 0, "open вернул {opened}, ожидался 0");

    // 5. Native.clock(out) — частота тиков.
    let (elapsed, hz) = survivor::ffi_clock().expect("clock вернул ошибку");
    assert!(hz > 0, "частота тиков обязана быть > 0, вышло {hz}");
    let _ = elapsed;

    // 6. Sixty frames of clockAdvance — ровно цикл из MainActivity.
    let mut target = 0;
    for _ in 0..60 {
        match survivor::ffi_clock_advance(16) {
            Some(t) => target = t,
            None => break,
        }
    }
    // 60 кадров по 16 мс = 960 мс. При 60 Гц это 57 полных тиков.
    assert!(
        (55..=58).contains(&target),
        "60 кадров по 16 мс дают около 57 тиков, а не {target}"
    );

    // 7. Native.flags(out).
    assert!(
        survivor::ffi_flags_get().is_some(),
        "flags вернул ошибку"
    );

    survivor::ffi_reset();
}

#[test]
fn a_missing_content_dir_reports_an_error_instead_of_crashing() {
    // Если распаковка не удалась, Java получит -1 и покажет сообщение.
    // Главное — не паника внутри .so: паника через FFI это abort, а не исключение.
    let bad = CString::new("/nonexistent/path/для/проверки").unwrap();
    let n = survivor::ffi_enemy_count(&bad);
    assert_eq!(n, -1, "несуществующий каталог — код -1, получили {n}");
}

#[test]
fn all_native_calls_the_activity_makes_are_present() {
    // Каждый метод из Native.java обязан иметь реализацию. Проверяем по
    // списку, который реально объявлен в Java-файле.
    let java = fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("android/app/src/main/java/com/wolf/survivor/Native.java"),
    )
    .expect("Native.java читается");

    let mut declared = Vec::new();
    for line in java.lines() {
        if let Some(rest) = line.trim().strip_prefix("public static native ") {
            // "int version();" -> "version"
            if let Some(name) = rest.split('(').next().and_then(|s| s.rsplit(' ').next()) {
                declared.push(name.trim().to_string());
            }
        }
    }
    assert!(!declared.is_empty(), "не нашёл объявлений native-методов");

    let so = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/x86_64-linux-android/release/libsurvivor.so");
    if !so.exists() {
        eprintln!("нет x86_64 .so, проверка символов пропущена");
        return;
    }
    let ndk = std::env::var("ANDROID_NDK_HOME")
        .unwrap_or_else(|_| "/opt/android-ndk/android-ndk-r27c".into());
    let out = std::process::Command::new(
        std::path::Path::new(&ndk).join("toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf"),
    )
    .args(["--dyn-syms", so.to_str().unwrap()])
    .output()
    .expect("llvm-readelf запускается");
    let syms = String::from_utf8_lossy(&out.stdout);

    let mut missing = Vec::new();
    for m in &declared {
        let want = format!("Java_com_wolf_survivor_Native_{m}");
        if !syms.contains(&want) {
            missing.push(m.clone());
        }
    }
    assert!(
        missing.is_empty(),
        "объявлены в Java, но нет в .so: {missing:?}"
    );
}
