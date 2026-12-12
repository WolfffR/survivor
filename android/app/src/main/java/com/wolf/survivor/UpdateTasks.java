package com.wolf.survivor;

/**
 * Задача обновления: проверка, скачивание и запуск установщика в одном потоке.
 *
 * Отдельный класс: d8 в этой сборке падает на анонимных внутренних классах,
 * лямбды не компилируются без desugaring.
 */
final class CheckTask implements Runnable {
    private final Updater updater;

    CheckTask(Updater updater) {
        this.updater = updater;
    }

    /** versionCode установленного APK. */
    private int appVersionCode() {
        try {
            android.content.pm.PackageInfo pi = updater.activity()
                    .getPackageManager()
                    .getPackageInfo(updater.activity().getPackageName(), 0);
            return pi.versionCode;
        } catch (Throwable e) {
            return 0;
        }
    }

    @Override
    public void run() {
        try {
            updater.say("проверяю обновление…");
            Updater.Release r = updater.fetchLatest();
            // Версия ЭТОГО APK, а не Native.version(): там VERSION_CODE
            // внутри Rust-библиотеки, он всегда 1. Из-за этого «новая версия»
            // находилась всегда и приложение качало само себя по кругу.
            int current = appVersionCode();
            if (r.versionCode <= current) {
                updater.say("v" + current + " — последняя");
                updater.setBusyDone();
                return;
            }
            updater.say("есть v" + r.versionCode + ", качаю…");
            java.io.File apk = updater.download(r.apkUrl);
            updater.say("скачано, открываю установщик");
            updater.install(apk);
        } catch (Throwable e) {
            // Причина видна на экране: без неё «ничего не скачалось» —
            // это опять гадание, а не факт.
            String msg = e.getMessage();
            updater.say("ошибка: " + (msg != null ? msg : e.getClass().getSimpleName()));
            updater.setBusyDone();
        }
    }
}
