package com.wolf.survivor;

/**
 * Сторож зависаний: если игровой цикл не выдал кадр N секунд — значит игра
 * стоит, и надо снять стек, а не ждать жалобы «ничего не работает».
 *
 * Работает отдельным потоком и НЕ трогает игровые объекты: только читает
 * время последнего кадра и метку нативной части. Поэтому сам сторож не
 * может стать причиной зависания.
 */
final class Watchdog implements Runnable {

    /** Сколько молчания кадров считаем зависанием. */
    private static final long STALL_MS = 3000;
    /** Как часто проверять. */
    private static final long CHECK_MS = 500;

    private final GameView view;
    private volatile boolean running = true;
    private long lastSentMs;
    private int lastTick = -1;
    private int sameTickCount;

    Watchdog(GameView view) {
        this.view = view;
    }

    void stop() {
        running = false;
    }

    @Override
    public void run() {
        Thread.currentThread().setName("survivor-watchdog");
        while (running) {
            try {
                Thread.sleep(CHECK_MS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return;
            }
            if (!running) return;
            try {
                check();
            } catch (Throwable e) {
                // Сторож обязан жить: его падение скрыло бы зависание.
                android.util.Log.e("Survivor", "watchdog", e);
            }
        }
    }

    private void check() {
        if (view.isPaused() || !view.isRunning()) {
            return;   // пауза и остановка — не зависание
        }
        long idle = System.currentTimeMillis() - view.lastFrameAtMs();
        if (idle < STALL_MS) {
            tickProgress();
            return;
        }
        // Не чаще раза в 10 секунд, иначе зависание зальёт сервер.
        long now = System.currentTimeMillis();
        if (now - lastSentMs < 10_000) return;
        lastSentMs = now;

        Thread game = view.gameThread();
        String why = "нет кадра " + idle + " мс";
        if (game == null) {
            why += ", поток игры отсутствует";
        } else {
            why += ", поток " + game.getState();
        }
        Diag.add("ЗАВИСАНИЕ: " + why);
        Diag.sendHang(game, why);
    }

    /**
     * Отдельная проверка: кадры есть, но тик не растёт — значит стоит
     * симуляция, а не отрисовка. Это другой баг и лечится иначе.
     */
    private void tickProgress() {
        int tick = view.currentTick();
        if (tick == lastTick) {
            sameTickCount++;
            if (sameTickCount == 20) {   // ~10 секунд без роста тика
                Diag.add("ТИК СТОИТ: " + tick + " не меняется ~10 с, кадры идут");
            }
        } else {
            sameTickCount = 0;
            lastTick = tick;
        }
    }
}
