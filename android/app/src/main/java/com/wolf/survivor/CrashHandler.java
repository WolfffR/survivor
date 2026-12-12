package com.wolf.survivor;

import android.util.Log;

import java.io.File;

/**
 * Перехват необработанных исключений.
 *
 * Отдельный класс (не анонимный): d8 в этой версии сборки падает на анонимных
 * внутренних классах. Здесь сохраняем стек в файл и пробуем показать его
 * на экране, чтобы падение не было молчаливым.
 */
final class CrashHandler implements Thread.UncaughtExceptionHandler {
    private final MainActivity activity;
    private final File file;

    CrashHandler(MainActivity activity, File file) {
        this.activity = activity;
        this.file = file;
    }

    @Override
    public void uncaughtException(Thread thread, Throwable e) {
        String text = "survivor\n\nПАДЕНИЕ:\n"
                + "поток: " + thread.getName() + "\n\n"
                + CrashLog.stack(e);
        CrashLog.write(file, text);
        Log.e("Survivor", "uncaught in " + thread.getName(), e);
        // Стек на сервер ДО выхода: файл на телефоне владелец не пришлёт,
        // а без стека причина падения остаётся неизвестной.
        try {
            Diag.add("ПАДЕНИЕ в потоке " + thread.getName());
            Diag.sendHang(thread, "необработанное исключение");
        } catch (Throwable ignored) {
        }
        try {
            activity.show(text);
        } catch (Throwable ignored) {
            // экрана уже нет — файл остался
        }
        android.os.Process.killProcess(android.os.Process.myPid());
        System.exit(10);
    }
}
