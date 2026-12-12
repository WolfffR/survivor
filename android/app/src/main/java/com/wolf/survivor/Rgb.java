package com.wolf.survivor;

/**
 * Перевод пикселей Rust (RGB8, 3 байта подряд) в int[] для Bitmap (ARGB_8888).
 *
 * Отдельный класс: d8 в этой сборке падает на анонимных классах и лямбдах,
 * всё должно быть в отдельных файлах без синтетики.
 */
final class Rgb {
    private Rgb() {}

    /**
     * Скопировать count пикселей из адреса ptr (RGB8) в out (ARGB).
     * Нативный метод: чтение произвольной памяти из Java невозможно.
     */
    static void toArgb(long ptr, int[] out, int count) {
        Native.rgbToArgb(ptr, out, count);
    }
}
