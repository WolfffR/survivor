package com.wolf.survivor;

import java.io.UnsupportedEncodingException;

/**
 * Снимок меню выбора улучшений — как его отдал Rust.
 *
 * Формат (little-endian): [serial:8][count:4][key\0label\0] * count
 *
 * Почему один снимок, а не отдельные опросы: между «дай номер» и «дай
 * список» предложение может смениться, и тап применится к другому меню.
 * Здесь serial и варианты всегда из одного розыгрыша.
 */
final class ChoiceMenu {
    final long serial;
    final String[] keys;
    final String[] labels;

    private ChoiceMenu(long serial, String[] keys, String[] labels) {
        this.serial = serial;
        this.keys = keys;
        this.labels = labels;
    }

    static ChoiceMenu empty() {
        return new ChoiceMenu(0L, new String[0], new String[0]);
    }

    boolean isEmpty() {
        return keys.length == 0;
    }

    /**
     * Разобрать снимок. Битый буфер -> пустое меню, а не исключение:
     * меню не имеет права уронить игру.
     */
    static ChoiceMenu parse(byte[] buf, int len) {
        if (len < 12) return empty();
        try {
            long serial = 0;
            for (int i = 7; i >= 0; i--) {
                serial = (serial << 8) | (buf[i] & 0xFFL);
            }
            int count = (buf[8] & 0xFF)
                    | ((buf[9] & 0xFF) << 8)
                    | ((buf[10] & 0xFF) << 16)
                    | ((buf[11] & 0xFF) << 24);
            if (count <= 0 || count > 16) return empty();

            String[] keys = new String[count];
            String[] labels = new String[count];
            int at = 12;
            for (int i = 0; i < count; i++) {
                int[] pos = new int[1];
                pos[0] = at;
                keys[i] = readCString(buf, pos, len);
                if (keys[i] == null) return empty();
                labels[i] = readCString(buf, pos, len);
                if (labels[i] == null) return empty();
                at = pos[0];
            }
            return new ChoiceMenu(serial, keys, labels);
        } catch (Throwable e) {
            return empty();
        }
    }

    private static String readCString(byte[] buf, int[] pos, int len) {
        int start = pos[0];
        int end = start;
        while (end < len && buf[end] != 0) {
            end++;
        }
        if (end >= len) return null;
        pos[0] = end + 1;
        try {
            return new String(buf, start, end - start, "UTF-8");
        } catch (UnsupportedEncodingException e) {
            return new String(buf, start, end - start);
        }
    }
}
