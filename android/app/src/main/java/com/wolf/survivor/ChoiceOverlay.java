package com.wolf.survivor;

import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;

/**
 * Меню выбора улучшения — на Canvas поверх кадра (Опус: так проще, чем
 * рисовать текст в Rust-буфере, и правила выбора всё равно остаются в Rust).
 *
 * Ключи приходят из Rust, подписи тоже. Здесь только раскладка и попадание
 * пальца в строку: тест на это — «тап по строке даёт нужный номер и ключ».
 */
final class ChoiceOverlay {

    /** Высота строки в пикселях — под палец, не под мышь. */
    private static final float ROW_H = 150f;
    private static final float MARGIN = 40f;

    private final Paint dim = new Paint();
    private final Paint row = new Paint();
    private final Paint rowEdge = new Paint();
    private final Paint title = new Paint();
    private final Paint label = new Paint();

    private RectF[] hits = new RectF[0];

    ChoiceOverlay() {
        dim.setColor(0xB0000000);
        row.setColor(0xFF23252E);
        rowEdge.setColor(0xFF4A90D9);
        rowEdge.setStyle(Paint.Style.STROKE);
        rowEdge.setStrokeWidth(4f);
        title.setColor(0xFFFFFFFF);
        title.setTextSize(52f);
        title.setAntiAlias(true);
        label.setColor(0xFFE8E8F0);
        label.setTextSize(44f);
        label.setAntiAlias(true);
    }

    /**
     * Нарисовать меню. Возвращает прямоугольники строк — по ним же ловится
     * тап, чтобы раскладка и попадание не разъезжались.
     */
    RectF[] draw(Canvas canvas, ChoiceMenu menu, int w, int h) {
        if (menu == null || menu.isEmpty()) {
            hits = new RectF[0];
            return hits;
        }
        canvas.drawRect(0, 0, w, h, dim);
        canvas.drawText("Выбери улучшение", MARGIN, MARGIN + 60, title);

        int n = menu.keys.length;
        float top = MARGIN + 110;
        RectF[] out = new RectF[n];
        for (int i = 0; i < n; i++) {
            RectF r = new RectF(MARGIN, top + i * ROW_H, w - MARGIN, top + i * ROW_H + ROW_H - 24);
            canvas.drawRoundRect(r, 20f, 20f, row);
            canvas.drawRoundRect(r, 20f, 20f, rowEdge);
            canvas.drawText((i + 1) + ". " + menu.labels[i], r.left + 32, r.centerY() + 16, label);
            out[i] = r;
        }
        hits = out;
        return out;
    }

    /** Номер строки под пальцем или -1. */
    int hitTest(float x, float y) {
        for (int i = 0; i < hits.length; i++) {
            if (hits[i] != null && hits[i].contains(x, y)) return i;
        }
        return -1;
    }

    boolean isActive() {
        return hits.length > 0;
    }
}
