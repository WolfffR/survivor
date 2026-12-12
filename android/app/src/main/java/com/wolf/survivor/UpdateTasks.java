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

    @Override
    public void run() {
        try {
            updater.say("проверяю обновление…");
            Updater.Release r = updater.fetchLatest();
            int current = Native.version();
            if (r.versionCode <= current) {
                updater.say("v" + current + " — последняя");
                updater.setBusyDone();
                return;
            }
            updater.say("есть v" + r.versionCode + ", качаю…");
            java.io.File apk = updater.download(r.apkUrl);
            updater.say("скачано, открываю установщик");
            updater.installOnMain(apk);
        } catch (Throwable e) {
            // Причина видна на экране: без неё «ничего не скачалось» —
            // это опять гадание, а не факт.
            String msg = e.getMessage();
            updater.say("ошибка: " + (msg != null ? msg : e.getClass().getSimpleName()));
            updater.setBusyDone();
        }
    }
}
