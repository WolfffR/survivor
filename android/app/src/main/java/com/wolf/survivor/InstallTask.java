package com.wolf.survivor;

/**
 * Запуск установщика на главном потоке.
 *
 * startActivity из фонового потока Android не выполняет — падает или молчит,
 * а нам нужно именно открыть системный установщик. Отдельный класс, потому
 * что d8 падает на анонимных.
 */
final class InstallTask implements Runnable {
    private final Updater updater;
    private final java.io.File apk;

    InstallTask(Updater updater, java.io.File apk) {
        this.updater = updater;
        this.apk = apk;
    }

    @Override
    public void run() {
        updater.installOnMain(apk);
    }
}
