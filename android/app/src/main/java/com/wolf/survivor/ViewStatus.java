package com.wolf.survivor;

/**
 * Показ статуса обновления строкой на игровом экране.
 *
 * Диалоги убраны: AlertDialog, построенный не на том контексте, ронял
 * приложение при нажатии кнопки. Строка на экране не может уронить.
 */
final class ViewStatus implements Updater.Status {
    private final GameView view;

    ViewStatus(GameView view) {
        this.view = view;
    }

    @Override
    public void onStatus(final String text) {
        view.setVersionText(text);
    }
}
