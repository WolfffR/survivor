package com.wolf.survivor;

import android.graphics.Bitmap;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/**
 * Кадр на экран: Bitmap RGB565 + ПРЯМОЙ буфер пикселей одним объектом.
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
 *
 * ПОЧЕМУ RGB565 И ПРЯМОЙ БУФЕР, а не ARGB_8888 и int[]. Замер на 1080x2207:
 * кадр в ARGB стоил 3.33 мс (растеризация в RGB8 + конверсия 2.4 млн
 * пикселей в Rust + setPixels), тот же кадр в RGB565 напрямую в прямой
 * буфер — 0.27 мс. Причины три, и все три про копии: половина объёма,
 * отсутствие конверсии формата и отсутствие массива в куче Java (JNI не
 * делает копию, copyPixelsFromBuffer читает прямой буфер как есть).
 */
final class FrameTarget {
    final Bitmap bitmap;
    /**
     * Прямой буфер под пиксели RGB565: адрес стабилен, JNI пишет в него без
     * копии. Порядок байтов — порядок платформы (на arm64 little-endian),
     * иначе красный и синий каналы поменяются местами.
     */
    final ByteBuffer pixels;
    final int width;
    final int height;
    /** Шаг строки для записи: равен ширине, буфер создаётся ровно под неё. */
    final int stride;

    FrameTarget(int width, int height) {
        this.width = width;
        this.height = height;
        this.stride = width;
        this.bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.RGB_565);
        this.pixels = ByteBuffer.allocateDirect(width * height * 2)
                .order(ByteOrder.nativeOrder());
    }

    /** Сколько БАЙТ кадра занимает этот Target в формате RGB565. */
    int rgb565Bytes() {
        return width * height * 2;
    }

    /** Сколько БАЙТ занято строками с шагом (последняя кончается на width). */
    int rgb565UsedBytes() {
        return (height - 1) * stride * 2 + width * 2;
    }
}
