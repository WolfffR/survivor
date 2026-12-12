package com.wolf.survivor;

import android.graphics.Bitmap;

/**
 * Кадр на экран: Bitmap + буфер пикселей ОДНИМ объектом.
 *
 * Было два поля (Bitmap frame и int[] pixels), и surfaceChanged менял их
 * по одному, пока игровой поток рисовал. Поток брал ширину из нового
 * Bitmap, а заполнял старый массив — или наоборот. На Android это падение
 * `ArrayIndexOutOfBounds` и `IllegalStateException: Can't call setPixels
 * on a recycled bitmap`, причём «через раз»: зависит от того, попал ли
 * кадр ровно в момент смены размера.
 *
 * Теперь смена размера создаёт новый Target и подменяет ссылку одной
 * операцией. Поток либо видит старый целиком, либо новый целиком —
 * промежуточного состояния нет.
 */
final class FrameTarget {
    final Bitmap bitmap;
    final int[] pixels;
    final int width;
    final int height;

    FrameTarget(int width, int height) {
        this.width = width;
        this.height = height;
        this.bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
        this.pixels = new int[width * height];
    }

    /** Сколько байт RGB ждём от библиотеки для этого размера. */
    int rgbBytes() {
        return width * height * 3;
    }
}
