package com.wolf.survivor;

/**
 * Тонкая обвязка над libsurvivor.so.
 *
 * Здесь только вызовы нативного кода и перевод кодов ошибок в текст.
 * Никакой игровой логики: она вся в Rust.
 */
public final class Native {
    static {
        System.loadLibrary("survivor");
    }

    private Native() {}

    /** Версия нативной сборки. Приложение сверяет её с ожидаемой. */
    public static native int version();

    /**
     * Прогнать бой из каталога JSON и записать кадр в PNG.
     *
     * @return 0 при успехе; иначе код ошибки (см. {@link #describe(int)})
     */
    public static native int renderFrame(String contentDir, String outPng,
                                         int ticks, int width, int height);

    /** Сколько живых врагов в бою из каталога. -1 при ошибке загрузки. */
    public static native int enemyCount(String contentDir);

    /** Загрузить бой и держать его в памяти между кадрами. */
    public static native int open(String contentDir);

    /** Сбросить бой: следующий кадр начнётся с загрузки контента. */
    public static native void reset();

    /** Человекочитаемый смысл кода возврата из нативной части. */
    public static String describe(int code) {
        switch (code) {
            case 0: return "ok";
            case 2: return "null path";
            case 3: return "bad utf-8 in path";
            case 4: return "content dir failed to load";
            case 5: return "battle failed to start";
            case 6: return "battle run failed";
            case 7: return "png write failed";
            case 8: return "battle lock poisoned";
            case -1: return "content load failed";
            default: return "unknown code " + code;
        }
    }
}
