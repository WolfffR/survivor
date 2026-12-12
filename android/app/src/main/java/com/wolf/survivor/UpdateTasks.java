package com.wolf.survivor;

import android.content.DialogInterface;
import android.widget.Toast;

/**
 * Мелкие задачи для Updater.
 *
 * Каждая — отдельный класс, потому что d8 в этой сборке падает на анонимных
 * внутренних классах и не компилирует лямбды без desugaring.
 */

/** Показать предложение обновиться. */
final class OfferTask implements Runnable {
    private final Updater updater;
    private final Updater.Release release;
    private final int current;

    OfferTask(Updater updater, Updater.Release release, int current) {
        this.updater = updater;
        this.release = release;
        this.current = current;
    }

    @Override
    public void run() {
        updater.offer(release, current);
    }
}

/** Нажали «Обновить». */
final class StartDownload implements DialogInterface.OnClickListener {
    private final Updater updater;
    private final Updater.Release release;

    StartDownload(Updater updater, Updater.Release release) {
        this.updater = updater;
        this.release = release;
    }

    @Override
    public void onClick(DialogInterface d, int which) {
        d.dismiss();
        updater.downloadAndInstall(release);
    }
}

/** Скачивание закончилось (или не удалось) — на главном потоке. */
final class InstallTask implements Runnable {
    private final Updater updater;
    private final java.io.File apk;

    InstallTask(Updater updater, java.io.File apk) {
        this.updater = updater;
        this.apk = apk;
    }

    @Override
    public void run() {
        updater.install(apk);
    }
}

/** Открыть настройки «неизвестные источники». */
final class OpenSettingsTask implements DialogInterface.OnClickListener {
    private final Updater updater;

    OpenSettingsTask(Updater updater) {
        this.updater = updater;
    }

    @Override
    public void onClick(DialogInterface d, int which) {
        d.dismiss();
        updater.openInstallSettings();
    }
}

/** Короткое сообщение на экране. */
final class ToastTask implements Runnable {
    private final android.app.Activity activity;
    private final String text;

    ToastTask(android.app.Activity activity, String text) {
        this.activity = activity;
        this.text = text;
    }

    @Override
    public void run() {
        Toast.makeText(activity, text, Toast.LENGTH_LONG).show();
    }
}

/** Проверка обновления в фоне. */
final class CheckTask implements Runnable {
    private final Updater updater;
    private final boolean manual;

    CheckTask(Updater updater, boolean manual) {
        this.updater = updater;
        this.manual = manual;
    }

    @Override
    public void run() {
        try {
            Updater.Release r = updater.fetchLatest();
            if (r == null) {
                if (manual) updater.toast("Не смог проверить обновление");
                return;
            }
            int current = Native.version();
            if (r.versionCode <= current) {
                if (manual) updater.toast("Уже последняя версия: " + current);
                return;
            }
            updater.main.post(new OfferTask(updater, r, current));
        } catch (Throwable e) {
            if (manual) updater.toast("Нет связи с GitHub");
        }
    }
}

/** Скачивание APK в фоне. */
final class DownloadTask implements Runnable {
    private final Updater updater;
    private final Updater.Release release;

    DownloadTask(Updater updater, Updater.Release release) {
        this.updater = updater;
        this.release = release;
    }

    @Override
    public void run() {
        java.io.File apk = null;
        try {
            apk = updater.download(release.apkUrl);
        } catch (Throwable e) {
            // ниже install() сообщит пользователю, что скачать не удалось
        }
        updater.main.post(new InstallTask(updater, apk));
    }
}
