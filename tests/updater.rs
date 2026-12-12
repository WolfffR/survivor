// Разбор версии из тега релиза и проверка, что обновление вообще возможно.
//
// Логика в Java, но правило одно и хрупкое: tag "v0.63" -> 63. Если ошибёшься,
// приложение либо не увидит обновление, либо предложит то же самое по кругу.
// Проверяем на хосте ту же арифметику, что делает Updater.parseVersion.

fn parse_version(tag: &str) -> i32 {
    // Копия правила из Updater.parseVersion: берём число после последней точки.
    match tag.rfind('.') {
        Some(dot) => tag[dot + 1..].trim().parse().unwrap_or(0),
        None => 0,
    }
}

#[test]
fn tag_maps_to_version_code() {
    assert_eq!(parse_version("v0.63"), 63);
    assert_eq!(parse_version("v0.1"), 1);
    assert_eq!(parse_version("v0.128"), 128);
    assert_eq!(parse_version("0.7"), 7);
}

#[test]
fn a_broken_tag_gives_zero_not_a_panic() {
    // 0 значит "не смог прочитать" — приложение не предложит обновление
    // и не сломается. Это лучше, чем исключение в фоновом потоке.
    assert_eq!(parse_version(""), 0);
    assert_eq!(parse_version("latest"), 0);
    assert_eq!(parse_version("v0.абв"), 0);
    assert_eq!(parse_version("v0."), 0);
}

#[test]
fn newer_only_when_strictly_greater() {
    // Та же версия — обновления нет, иначе приложение предложит ставить
    // само себя бесконечно.
    for (current, latest, expect) in [
        (63, 63, false),
        (63, 64, true),
        (64, 63, false),
        (1, 2, true),
        (0, 1, true),
    ] {
        assert_eq!(
            latest > current,
            expect,
            "current={current} latest={latest}: ожидалось {expect}"
        );
    }
}

#[test]
fn the_manifest_declares_what_updating_needs() {
    // Без интернета проверка не работает, без провайдера не откроется
    // установщик, без разрешения на установку Android не даст ставить APK.
    let manifest = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("android/app/src/main/AndroidManifest.xml"),
    )
    .expect("манифест читается");

    assert!(
        manifest.contains("android.permission.INTERNET"),
        "нет INTERNET: проверка обновлений не сможет обратиться к GitHub"
    );
    assert!(
        manifest.contains("ApkProvider"),
        "нет ApkProvider: установщик не получит файл (file:// запрещён с Android 7)"
    );
    assert!(
        manifest.contains("com.wolf.survivor.updates"),
        "authorities провайдера обязан совпадать с тем, что строит Updater"
    );
}

#[test]
fn the_updater_uses_the_same_authority_as_the_manifest() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("android/app/src/main/java/com/wolf/survivor/Updater.java"),
    )
    .expect("Updater.java читается");
    assert!(
        src.contains("\".updates/\"") || src.contains(".updates/"),
        "Updater обязан собирать content:// с тем же суффиксом authorities"
    );
    // Постоянная ссылка на последний релиз должна быть в коде, иначе
    // кнопка будет качать не то.
    assert!(
        src.contains("releases/latest") || src.contains("api.github.com"),
        "в Updater нет адреса GitHub"
    );
}

#[test]
fn the_install_path_does_not_call_itself() {
    // Кнопка «работала через раз»: installOnMain звал сам себя через
    // InstallTask и бесконечно клал задачи в очередь главного потока.
    // Проверяем по исходнику, что метода, который зовёт себя, больше нет.
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("android/app/src/main/java/com/wolf/survivor/Updater.java"),
    )
    .expect("Updater.java читается");

    // Вырезаем тело openInstallerNow и проверяем, что внутри НЕТ post(InstallTask).
    let marker = "void openInstallerNow(";
    let start = src.find(marker).expect("нет openInstallerNow");
    let rest = &src[start..];
    let end = rest.find("\n    void ").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        !body.contains("new InstallTask"),
        "openInstallerNow снова ставит InstallTask в очередь — это рекурсия:\n{body}"
    );
    assert!(
        body.contains("launchInstaller"),
        "openInstallerNow обязан звать launchInstaller"
    );
}

#[test]
fn the_on_screen_version_comes_from_the_apk_not_from_rust() {
    // На экране было "v1" при установленной 0.65: бралась Native.version(),
    // то есть VERSION_CODE внутри библиотеки. Версия обязана читаться
    // из PackageInfo — это единственный источник, знающий про APK.
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("android/app/src/main/java/com/wolf/survivor/GameView.java"),
    )
    .expect("GameView.java читается");

    assert!(
        src.contains("getPackageInfo"),
        "версия для экрана обязана браться из PackageInfo (манифеста APK)"
    );
    assert!(
        !src.contains("\"v\" + Native.version()"),
        "версия не должна браться из Native.version(): это VERSION_CODE библиотеки"
    );
}

#[test]
fn the_manifest_is_portrait() {
    let m = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("android/app/src/main/AndroidManifest.xml"),
    )
    .expect("манифест читается");
    assert!(
        m.contains("android:screenOrientation=\"portrait\""),
        "приложение обязано быть вертикальным"
    );
    assert!(
        !m.contains("android:screenOrientation=\"landscape\""),
        "остался landscape"
    );
}
