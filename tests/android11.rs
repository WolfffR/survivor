// Совместимость с Android 11 (API 30) и жизненный цикл.
//
// Опус (2 аккаунта, независимо) дал чек-лист. Здесь проверяем ту его часть,
// которую можно проверить статически, а не руками на устройстве.
//
// Главное, что ловится: незакрытые API 31+, отсутствие разрешений, второй
// игровой поток на один Surface, ошибки жизненного цикла.

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn java_files() -> Vec<PathBuf> {
    let dir = root().join("android/app/src/main/java/com/wolf/survivor");
    let mut out = Vec::new();
    for e in fs::read_dir(&dir).expect("каталог java") {
        let p = e.expect("элемент").path();
        if p.extension().map(|x| x == "java").unwrap_or(false) {
            out.push(p);
        }
    }
    out
}

#[test]
fn no_api_31_plus_calls_on_min_sdk_28() {
    // Вызовы API 31+ (Android 12) на Android 11 дадут NoSuchMethodError
    // в рантайме, и приложение упадёт с чёрным экраном. Проверяем те, что
    // реально легко вставить случайно.
    let banned = [
        "getSystemService(LocaleManager",   // API 33
        "registerReceiver(RECEIVER_NOT_EXPORTED", // API 33
        "setPendingIntentBackgroundActivityStartMode", // API 34
        "getAppPredictionServiceModule",    // API 34
    ];
    for f in java_files() {
        let src = fs::read_to_string(&f).unwrap_or_default();
        for b in banned {
            assert!(
                !src.contains(b),
                "{} использует API 31+: {b} — на Android 11 будет краш",
                f.display()
            );
        }
    }
}

#[test]
fn install_permission_is_declared() {
    // Без REQUEST_INSTALL_PACKAGES canRequestPackageInstalls() всегда false:
    // кнопка «Обновить» молча не открывает установщик на Android 8+.
    let m = read("android/app/src/main/AndroidManifest.xml");
    assert!(
        m.contains("android.permission.REQUEST_INSTALL_PACKAGES"),
        "нет REQUEST_INSTALL_PACKAGES: установка обновления не заработает"
    );
}

#[test]
fn internet_is_declared_for_update_check() {
    let m = read("android/app/src/main/AndroidManifest.xml");
    assert!(m.contains("android.permission.INTERNET"));
}

#[test]
fn only_one_loop_thread_can_exist() {
    // Главная причина зависаний: surfaceCreated зовётся повторно (сворачивание,
    // смена конфигурации), а старый поток не успевал выйти за join(500).
    // Два потока рисовали в один Surface и вставали в lockCanvas.
    let src = read("android/app/src/main/java/com/wolf/survivor/GameView.java");

    // Перед запуском потока обязан быть останов старого.
    let start_idx = src.find("\"survivor-loop\"").expect("нет запуска потока");
    let before = &src[..start_idx];
    assert!(
        before.contains("stopLoop()"),
        "поток запускается без stopLoop() — на повторном surfaceCreated будет два цикла"
    );
    // И останов с ожиданием, а не с тайм-аутом-надеждой.
    assert!(
        src.contains("t.join(2000)") || src.contains("thread.join(2000)"),
        "stopLoop обязан дождаться выхода потока, а старый join(500) не гарантировал смерть"
    );
}

#[test]
fn both_surface_callbacks_stop_the_loop() {
    let src = read("android/app/src/main/java/com/wolf/survivor/GameView.java");
    for cb in ["surfaceDestroyed", "surfaceCreated"] {
        let i = src.find(&format!("public void {cb}("))
            .unwrap_or_else(|| panic!("нет {cb}"));
        let rest = &src[i..];
        let end = rest.find("\n    }").unwrap_or(rest.len());
        let body = &rest[..end];
        assert!(
            body.contains("stopLoop()"),
            "{cb} обязан останавливать цикл: иначе поток живёт с мёртвой поверхностью"
        );
    }
}

#[test]
fn the_frame_is_not_drawn_to_a_dead_surface() {
    let src = read("android/app/src/main/java/com/wolf/survivor/GameView.java");
    assert!(
        src.contains("getSurface().isValid()"),
        "нет проверки isValid(): lockCanvas на мёртвой поверхности вешает поток"
    );
    assert!(
        src.contains("unlockCanvasAndPost"),
        "нет unlockCanvasAndPost: Surface заблокируется навсегда"
    );
}

#[test]
fn a_tick_error_does_not_kill_the_loop_by_accident() {
    // Было: if (clockAdvance(...) != 0) break; — одна ошибка убивала цикл
    // и экран застывал без причины. Теперь: считаем подряд, при трёх —
    // останавливаемся С ПРИЧИНОЙ на экране.
    let src = read("android/app/src/main/java/com/wolf/survivor/GameView.java");

    // Ищем ЛЮБОЙ break или return из цикла внутри обработки ошибки тика.
    // Проверка по смыслу, а не по точному тексту: прошлая версия ловила
    // только одну формулировку и пропускала if (true) { break; }.
    let i = src.find("int tickCode = Native.clockAdvance")
        .expect("нет вызова clockAdvance с кодом");
    let rest = &src[i..];
    let end = rest.find("targetTick = out[0];").unwrap_or(rest.len());
    // Убираем комментарии: слово "break" в пояснении — не код.
    let block: String = rest[..end]
        .lines()
        .filter(|l| !l.trim().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !block.contains("break"),
        "обработка ошибки тика снова выходит из цикла через break — экран застынет молча:\n{block}"
    );
    assert!(
        block.contains("continue"),
        "временная ошибка тика должна пропускаться, а не выходить из цикла:\n{block}"
    );
    assert!(
        src.contains("failLoop("),
        "нет failLoop: при фатальной ошибке причина не будет видна"
    );
}

#[test]
fn the_first_frame_after_resume_does_not_swallow_the_pause() {
    // После паузы первый dt не должен включать всё время паузы: иначе
    // симуляция прыгнет на десятки тиков и враги «телепортируются».
    let src = read("android/app/src/main/java/com/wolf/survivor/GameView.java");
    let i = src.find("void setPaused(").expect("нет setPaused");
    let rest = &src[i..];
    let end = rest.find("\n    }").unwrap_or(rest.len());
    assert!(
        rest[..end].contains("lastFrameNanos = System.nanoTime()"),
        "setPaused обязан сбрасывать lastFrameNanos"
    );
}

#[test]
fn the_apk_has_both_architectures_for_android_11() {
    // arm64 — телефон, x86_64 — эмулятор. Проверяем по build_apk.sh,
    // потому что сам APK на этом этапе может быть ещё не собран.
    let src = read("build_apk.sh");
    assert!(src.contains("lib/arm64-v8a/libsurvivor.so"));
    assert!(src.contains("lib/x86_64/libsurvivor.so"));
    // Префикс lib/ обязателен: без него Android не найдёт .so (был такой баг).
    assert!(
        !src.contains("zip -q \"$BUILD/apk/unsigned.apk\" arm64-v8a/"),
        "снова кладём .so без префикса lib/ — dlopen не найдёт библиотеку"
    );
}

#[test]
fn no_scoped_storage_violations() {
    // Android 11 запрещает прямой доступ к чужим файлам. Пишем только
    // в свои каталоги: getFilesDir, getCacheDir, getExternalFilesDir.
    for f in java_files() {
        let src = fs::read_to_string(&f).unwrap_or_default();
        for bad in ["/sdcard/", "Environment.getExternalStorageDirectory"] {
            assert!(
                !src.contains(bad),
                "{} пишет в общее хранилище ({bad}) — на Android 11 запрещено",
                f.display()
            );
        }
    }
}

#[test]
fn a_failed_loop_can_be_restarted_by_a_tap() {
    // Опус (оба): после фатальной ошибки симуляция встаёт, но игрок должен
    // иметь путь назад. Без этого failLoop оставлял игру мёртвой навсегда:
    // причина видна, а делать нечего.
    let src = read("android/app/src/main/java/com/wolf/survivor/GameView.java");
    assert!(
        src.contains("private void recover()"),
        "нет метода восстановления после сбоя"
    );
    assert!(
        src.contains("Native.reset()"),
        "recover обязан сбрасывать бой, иначе после сбоя игра продолжится с битым состоянием"
    );
    // Тап при failed обязан звать recover, а не двигать героя.
    let i = src.find("public boolean onTouchEvent(").expect("нет onTouchEvent");
    let rest = &src[i..];
    let end = rest.find("\n    }").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        body.contains("if (failed") && body.contains("recover()"),
        "тап после сбоя не поднимает игру"
    );
}

#[test]
fn a_disallowed_install_source_is_not_treated_as_hopeless() {
    // Опус: canRequestPackageInstalls() == false значит «источник не
    // разрешён», а НЕ «экран установщика не откроется». Ранняя проверка
    // отказывала в установке на ровном месте — система сама предложила бы
    // разрешение. Проверяем, что в ЖИВОМ коде такой проверки нет.
    let src = read("android/app/src/main/java/com/wolf/survivor/Updater.java");
    let live: String = src
        .lines()
        .filter(|l| !l.trim().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !live.contains("canRequestPackageInstalls()"),
        "вернулась ранняя проверка canRequestPackageInstalls в живом коде: \
         она отказывает до попытки открыть установщик"
    );
    assert!(
        live.contains("resolveActivity"),
        "нет resolveActivity: без него startActivity на отсутствующий \
         установщик даёт ActivityNotFoundException"
    );
}

#[test]
fn a_size_change_never_mixes_old_and_new_frame_buffers() {
    // Было два отдельных поля: Bitmap frame и int[] pixels. surfaceChanged
    // менял их по одному, пока игровой поток рисовал, — поток брал ширину
    // из НОВОГО bitmap и заполнял СТАРЫЙ массив. На Android это
    // ArrayIndexOutOfBounds или "Can't call setPixels on a recycled bitmap",
    // и «через раз»: зависит от попадания кадра в момент смены размера.
    let src = read("android/app/src/main/java/com/wolf/survivor/GameView.java");

    // Размер и буфер обязаны жить в одном объекте.
    assert!(
        src.contains("FrameTarget"),
        "нет FrameTarget: Bitmap и массив пикселей снова разъедутся по разным полям"
    );

    // Ссылка на кадр обязана быть volatile: подмена одной операцией.
    let line = src.lines()
        .find(|l| l.contains("FrameTarget target"))
        .expect("нет поля target");
    assert!(
        line.contains("volatile"),
        "поле target обязано быть volatile, иначе поток увидит частично записанную ссылку: {line}"
    );

    // Цикл обязан работать со СНИМКОМ ссылки, а не читать поле много раз:
    // иначе между чтениями может произойти подмена.
    let i = src.find("private void renderFrameOnce").expect("нет renderFrameOnce");
    let rest = &src[i..];
    let end = rest.find("\n    }").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        body.contains("FrameTarget t = target;"),
        "renderFrameOnce обязан делать снимок ссылки в локальную переменную"
    );
    // После снимка поле читать нельзя: между чтениями может произойти
    // подмена размера, и кадр соберётся из двух разных Target.
    let after = &body[body.find("FrameTarget t = target;").unwrap()..];
    let reads: Vec<&str> = after
        .lines()
        .filter(|l| l.contains("target."))
        .map(|l| l.trim())
        .collect();
    assert!(
        reads.is_empty(),
        "после снимка renderFrameOnce снова читает поле target (гонка со сменой размера): {reads:?}"
    );
    // Буфер кадра тут создавать нельзя. Мелкие массивы для длины (new int[1])
    // законны — проверяем именно пиксельные буферы по размеру кадра.
    assert!(
        !body.contains("new int[w") && !body.contains("createBitmap"),
        "renderFrameOnce создаёт буфер кадра: размер меняется только в surfaceChanged"
    );
}

#[test]
fn the_frame_target_keeps_size_and_buffer_together() {
    // Инвариант самого класса: width*height*3 == размер буфера RGB,
    // и pixels ровно width*height. Разъедутся — получим ту же гонку,
    // только внутри одного класса.
    let src = read("android/app/src/main/java/com/wolf/survivor/FrameTarget.java");
    // Буфер кадра — ПРЯМОЙ и в формате экрана: два байта на пиксель RGB565.
    // Обычный массив в куче Java заставлял JNI делать копию 2.4 млн элементов.
    assert!(
        src.contains("ByteBuffer.allocateDirect(width * height * 2)"),
        "буфер пикселей обязан быть прямым и на width*height*2 байт (RGB565)"
    );
    assert!(
        src.contains("return width * height * 2;"),
        "ожидаемый размер RGB565 обязан быть width*height*2"
    );
    assert!(
        src.contains("Bitmap.Config.RGB_565"),
        "Bitmap обязан быть RGB565: иначе формат буфера и картинки разойдётся"
    );
    // volatile живёт на ПОЛЕ в GameView (ссылка подменяется из другого
    // потока), а не внутри FrameTarget. Здесь проверяем, что сам класс
    // неизменяем: поля final, иначе снимок перестанет быть снимком.
    for f in ["final Bitmap bitmap", "final ByteBuffer pixels", "final int width", "final int height", "final int stride"] {
        assert!(
            src.contains(f),
            "поле FrameTarget не final ({f}): снимок перестанет быть неизменяемым"
        );
    }
}

#[test]
fn the_frame_is_converted_while_the_buffer_is_still_locked() {
    // БЫЛО: draw() снимал блокировку -> framePtr() возвращал адрес внутреннего
    // Vec и тоже снимал блокировку -> rgbToArgb() читал по этому адресу.
    // Между возвратом указателя и чтением FRAME может быть пересоздан
    // (смена размера, reset, следующий draw), и Java читает освобождённую
    // память. На устройстве это мусор на экране, падение в libc или
    // зависание — «через раз».
    // Точки входа рендера живут в src/ffi/render_api.rs после распила ffi.
    // Ищем там, а если файла ещё нет — падаем с внятным текстом.
    let src = if std::path::Path::new("src/ffi/render_api.rs").exists() {
        read("src/ffi/render_api.rs")
    } else {
        read("src/ffi.rs")
    };
    let i = src.find("fn survivor_draw_rgb565")
        .expect("нет survivor_draw_rgb565 — путь кадра в формат окна пропал");
    let rest = &src[i..];
    let end = rest.find("\n}\n").unwrap_or(rest.len());
    let body = &rest[..end];

    // Блокировка FRAME обязана быть ВНУТРИ этой функции, и указатель наружу
    // не отдаётся: растеризация и вывод идут под одним guard-ом.
    assert!(
        body.contains("BATTLE.lock()"),
        "survivor_draw_rgb565 не берёт бой под блокировку — гонка с пересозданием буфера"
    );
    assert!(
        body.contains("draw_into_rgb565"),
        "survivor_draw_rgb565 не рисует прямо в буфер окна"
    );

    // Java обязана звать ОДИН метод, а не цепочку draw -> framePtr -> rgbToArgb.
    let jv = read("android/app/src/main/java/com/wolf/survivor/GameView.java");
    assert!(
        jv.contains("Native.drawRgb565Direct("),
        "GameView не использует drawRgb565Direct — кадр снова идёт через ARGB"
    );
    let frame_call = jv.lines()
        .filter(|l| !l.trim().starts_with("//"))
        .any(|l| l.contains("Native.framePtr("));
    assert!(
        !frame_call,
        "GameView снова зовёт framePtr: указатель читается после снятия блокировки"
    );
}

#[test]
fn the_stick_is_actually_wired_from_java_to_the_renderer() {
    // ДЖОЙСТИК БЫЛ НАРИСОВАН И НЕ ВИДЕН: рендер читал состояние из FFI,
    // а Java его не заполняла — ни `setStick` в Native.java, ни вызова из
    // GameView. На сервере проверка проходила (тест сам звал set_stick),
    // на телефоне джойстика не было бы вовсе.
    //
    // Проверяем ВСЮ цепочку: объявление в Java -> вызов из GameView ->
    // символ в .so.
    let native = read("android/app/src/main/java/com/wolf/survivor/Native.java");
    assert!(
        native.contains("native int setStick("),
        "в Native.java нет объявления setStick: Java не может передать состояние"
    );

    let gv = read("android/app/src/main/java/com/wolf/survivor/GameView.java");
    assert!(
        gv.contains("Native.setStick(1") && gv.contains("Native.setStick(0"),
        "GameView не зовёт setStick: джойстик не будет виден на телефоне"
    );

    let jni = read("src/jni.rs");
    assert!(
        jni.contains("Java_com_wolf_survivor_Native_setStick"),
        "нет JNI-символа setStick: вызов из Java упадёт UnsatisfiedLinkError"
    );

    // Ветки касания, на которых стик обязан обновляться.
    for ev in ["ACTION_DOWN", "ACTION_MOVE", "ACTION_UP"] {
        assert!(gv.contains(ev), "нет ветки {ev}: касание не обрабатывается");
    }
}

#[test]
fn the_build_repacks_a_fresh_library() {
    // build_apk.sh брал готовую .so из target/ и НЕ пересобирал: правки Rust
    // молча не попадали в APK, а выглядело это как «код изменён, поведение
    // прежнее». Проверка свежести обязана быть, иначе повторится.
    let src = read("build_apk.sh");
    assert!(
        src.contains("NEEDS_REBUILD") && src.contains("newer"),
        "build_apk.sh не проверяет свежесть .so относительно исходников"
    );
    assert!(
        src.contains("build_android.sh"),
        "build_apk.sh не пересобирает Rust при устаревшей .so"
    );
}

#[test]
fn the_app_reports_its_own_state_to_the_log_sink() {
    // Без логов с устройства правки идут вслепую: «зависло» без указания,
    // жив ли поток. Журнал обязан существовать и быть подключён к
    // жизненному циклу, иначе канал есть, а данных нет.
    let gv = read("android/app/src/main/java/com/wolf/survivor/GameView.java");
    for ev in ["surfaceCreated", "surfaceDestroyed", "surfaceChanged"] {
        assert!(
            gv.contains(&format!("Diag.add(\"{ev}")),
            "жизненный цикл {ev} не журналируется — причина зависания будет невидима"
        );
    }
    let ma = read("android/app/src/main/java/com/wolf/survivor/MainActivity.java");
    assert!(ma.contains("Diag.init(this)"), "журнал не инициализируется");
    assert!(
        ma.contains("Diag.flush()"),
        "журнал не отправляется при уходе в фон — логи останутся на телефоне"
    );
    let ch = read("android/app/src/main/java/com/wolf/survivor/CrashHandler.java");
    assert!(
        ch.contains("Diag.sendHang"),
        "стек падения не отправляется: причина падения останется неизвестной"
    );
}

#[test]
fn a_stalled_game_loop_is_detected_by_a_watchdog() {
    // Сторож — то, что отличает «игра зависла» от «игра тормозит».
    // Он обязан снимать стек игрового потока и не зависеть от самого цикла.
    let w = read("android/app/src/main/java/com/wolf/survivor/Watchdog.java");
    assert!(w.contains("STALL_MS"), "нет порога зависания");
    // Стек снимает Diag.sendHang (сторож только зовёт его), поэтому
    // проверяем и сторож, и журнал: главное — стек вообще снимается.
    let diag = read("android/app/src/main/java/com/wolf/survivor/Diag.java");
    assert!(
        w.contains("sendHang") && diag.contains("getStackTrace"),
        "стек игрового потока не снимается: причина зависания будет неизвестна"
    );
    assert!(
        diag.contains("getAllStackTraces"),
        "нет дампа всех потоков: не видно, кто держит блокировку"
    );
    assert!(
        w.contains("isPaused()"),
        "сторож не учитывает паузу — будет слать ложные зависания"
    );
    assert!(
        w.contains("lastSentMs") && w.contains("10_000"),
        "нет ограничения частоты: зависание зальёт приёмник"
    );
    // Сторож не должен трогать игровые объекты: он читает только геттеры.
    assert!(
        !w.contains("lockCanvas") && !w.contains("Native."),
        "сторож трогает игровые объекты: сам может стать причиной зависания"
    );
    let gv = read("android/app/src/main/java/com/wolf/survivor/GameView.java");
    assert!(
        gv.contains("startWatchdog()"),
        "сторож не запускается вместе с циклом"
    );
    assert!(
        gv.contains("lastFrameAtMs = System.currentTimeMillis();"),
        "нет отметки последнего кадра — сторожу нечего мерить"
    );
}

#[test]
fn the_log_sink_accepts_http_only_for_its_own_host() {
    // Приёмник работает по HTTP (сертификата на IP нет). Если cleartext
    // запрещён глобально, запросы молча падают и логов не будет вовсе.
    let cfg = read("android/app/src/main/res/xml/network_security_config.xml");
    assert!(
        cfg.contains("cleartextTrafficPermitted=\"true\""),
        "HTTP не разрешён ни для кого: журнал не уйдёт"
    );
    assert!(
        cfg.contains("70.34.209.113"),
        "разрешён cleartext не для приёмника, а для всего подряд"
    );
    // Остальное обязано остаться HTTPS: обновления идут с github.
    assert!(
        cfg.contains("base-config cleartextTrafficPermitted=\"false\""),
        "cleartext разрешён глобально — обновления и весь трафик потеряли защиту"
    );
}

#[test]
fn the_log_sink_does_not_trust_the_request_path() {
    // Приёмник смотрит в интернет. Имя файла собирается из заголовков,
    // поэтому оно обязано фильтроваться: иначе запрос запишет файл куда
    // угодно (../../ и подобное).
    let sink = read("tools/log_sink.py");
    assert!(
        sink.contains("SAFE = re.compile") || sink.contains("def safe("),
        "имя файла из заголовков не фильтруется — запись за пределы каталога"
    );
    assert!(
        sink.contains("MAX_BODY"),
        "нет ограничения размера тела: приёмник можно залить"
    );
    assert!(
        sink.contains("LOGDIR"),
        "нет выделенного каталога логов"
    );
}

#[test]
fn the_log_file_is_where_the_owner_can_actually_get_it() {
    // Внутренний getFilesDir недоступен без root: файл есть, но владелец его
    // физически не достанет, значит для него логов нет. Журнал обязан
    // писаться во внешний каталог приложения (Android/data/<пакет>/files),
    // который виден в файловом менеджере и по кабелю.
    let d = read("android/app/src/main/java/com/wolf/survivor/Diag.java");
    assert!(
        d.contains("getExternalFilesDir"),
        "журнал пишется только во внутренний каталог — владелец его не достанет"
    );
    // Откат на внутренний допустим и нужен: без него журнал пропадёт там,
    // где внешнее хранилище не смонтировано.
    assert!(
        d.contains("getFilesDir"),
        "нет отката на внутренний каталог: на устройстве без внешнего журнал пропадёт"
    );
    // Путь обязан показываться: иначе владелец ищет файл наугад.
    assert!(
        d.contains("static String path()"),
        "нет функции пути к журналу"
    );
    let ma = read("android/app/src/main/java/com/wolf/survivor/MainActivity.java");
    assert!(
        ma.contains("Diag.path()"),
        "путь к журналу не показывается на экране"
    );
}

#[test]
fn logging_works_without_the_network() {
    // Владелец прав: файл проще сервера. Сервер — дополнение, а не условие.
    // Отключённая сеть не должна отнимать журнал.
    let d = read("android/app/src/main/java/com/wolf/survivor/Diag.java");
    assert!(
        d.contains("netEnabled"),
        "отправка на сервер неотключаема — журнал зависит от сети"
    );
    // Запись в файл обязана быть ДО и НЕЗАВИСИМО от отправки.
    let add_i = d.find("static void add(String line)").expect("нет add");
    let rest = &d[add_i..];
    let end = rest.find("\n    }").unwrap_or(rest.len());
    assert!(
        rest[..end].contains("appendToFile"),
        "add() не пишет в файл: журнал существует только в памяти"
    );
}

#[test]
fn a_failed_frame_reports_its_code_instead_of_returning_silently() {
    // Причина «чёрного экрана» на телефоне: renderFrameOnce выходил по
    // раннему return, и НИ КОД, НИ ПРИЧИНА не попадали в журнал. Цикл жив,
    // кадров нет, догадаться невозможно. Логи с устройства это подтвердили:
    // «нет кадра 3208 мс, поток TIMED_WAITING» и ни слова про отрисовку.
    let gv = read("android/app/src/main/java/com/wolf/survivor/GameView.java");

    let i = gv.find("private void renderFrameOnce").expect("нет renderFrameOnce");
    let rest = &gv[i..];
    let end = rest.find("\n    }\n").unwrap_or(rest.len());
    let body = &rest[..end];

    assert!(
        body.contains("Diag.add"),
        "renderFrameOnce снова молчит: код отказа не попадёт в журнал"
    );
    // Код отрисовки не должен теряться.
    assert!(
        body.contains("int code = Native.drawRgb565Direct"),
        "код возврата отрисовки не сохраняется — причину не узнать"
    );
    // Логирование смены кода, а не каждого кадра: иначе 60 строк в секунду.
    assert!(
        body.contains("lastDrawCode"),
        "нет защиты от заливки журнала: код будет писаться каждый кадр"
    );

    let ma = read("android/app/src/main/java/com/wolf/survivor/MainActivity.java");
    // Ищем по смыслу: код open() обязан попасть в журнал вместе с путём.
    let open_i = ma.find("Native.open(contentDir.getAbsolutePath())")
        .expect("нет вызова open");
    let after = &ma[open_i..];
    let window = &after[..after.len().min(300)];
    assert!(
        window.contains("Diag.add(\"open(\""),
        "код open() не журналируется: провал инициализации уйдёт молча"
    );
    assert!(
        ma.contains("reasonText()"),
        "нет текста причины отказа — журнал скажет «код 13» и ничего больше"
    );
    assert!(
        gv.contains("первый кадр показан"),
        "нет отметки первого удачного кадра: не отличить «не рисовалось» от «рисовалось»"
    );
}

#[test]
fn the_native_rebuild_happens_before_the_build_dir_is_scrubbed() {
    // build_android.sh создаёт свой каталог ВНУТРИ .android-build, а
    // build_apk.sh начинается с rm -rf .android-build. Когда вызов
    // пересборки стоял в середине скрипта, сборка падала с
    // "cd: .android-build: No such file or directory" — и APK не собирался
    // вовсе, хотя тесты были зелёные.
    let src = read("build_apk.sh");
    let rm_at = src.find("rm -rf \"$BUILD\"").expect("нет очистки каталога сборки");
    let rebuild_at = src
        .find("build_android.sh\" >/tmp/survivor-ndk.log")
        .expect("нет вызова пересборки нативной части");
    assert!(
        rebuild_at > rm_at,
        "пересборка .so обязана идти ПОСЛЕ очистки каталога сборки, иначе он пропадёт"
    );

    // Ровно один ВЫЗОВ: два — признак, что блок скопировали.
    // Считаем именно запуск ("$PROJ/build_android.sh" в кавычках), а не
    // упоминание имени в тексте сообщения об ошибке.
    let calls = src.matches("\"$PROJ/build_android.sh\" >").count();
    assert_eq!(
        calls, 1,
        "запусков build_android.sh {calls}: дублирующий блок ломает порядок"
    );
}

#[test]
fn two_builds_at_once_do_not_destroy_each_others_directory() {
    // Симптом: aapt2 падал с "failed to open file: No such file or directory"
    // на файле, который существует. Причина не в aapt2 — второй
    // build_apk.sh начинал с очистки каталога сборки и стирал его под первым.
    // Сборку легко запустить дважды: post-commit хук и руками.
    let src = read("build_apk.sh");

    assert!(
        src.contains("flock"),
        "нет замка: две одновременные сборки будут стирать каталог друг друга"
    );

    // Замок обязан браться ДО очистки каталога — иначе она успевает пройти.
    let lock_at = src.find("flock -n 9").expect("нет захвата замка");
    let wipe_at = src.find("rm -rf \"$BUILD\"").expect("нет очистки каталога");
    assert!(
        lock_at < wipe_at,
        "замок берётся ПОСЛЕ очистки каталога: гонка сохраняется"
    );
}