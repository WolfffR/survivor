package com.wolf.survivor;

/**
 * Показ текста на экране с главного потока.
 *
 * Отдельный класс по той же причине, что и CrashHandler: d8 падает на
 * анонимных внутренних классах, а лямбды требуют desugaring, которого нет.
 */
final class ShowTask implements Runnable {
    private final MainActivity activity;
    private final String text;

    ShowTask(MainActivity activity, String text) {
        this.activity = activity;
        this.text = text;
    }

    @Override
    public void run() {
        activity.show(text);
    }
}
