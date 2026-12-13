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

    /**
     * Направление движения героя: dx и dy равны -1, 0 или 1.
     * Держится до следующего вызова. При отпускании пальца и уходе в фон
     * приложение обязано позвать setMove(0, 0), иначе герой не остановится.
     *
     * @return 0 успех; 9 бой не открыт; 10 направление вне -1..1
     */
    public static native int setMove(int dx, int dy);

    /**
     * Состояние джойстика для ОТРИСОВКИ: где палец начал касание и где он
     * сейчас, в координатах кадра (пиксели).
     *
     * <p>Зачем отдельно от {@link #setMove}: тот передаёт вектор движения в
     * СИМУЛЯЦИЮ (в -1..1), а джойстику нужны экранные координаты, чтобы
     * нарисовать обод в точке касания и ручку со смещением. Без этого вызова
     * джойстик не рисуется вообще: рендер читает состояние, которое никто
     * не заполняет.
     *
     * <p>Вызывать на DOWN/MOVE/UP. На отпускании палец «не активен» —
     * передавать {@code active = 0}.
     *
     * @param active 1 — палец на экране, 0 — нет
     * @param ox     X начала касания в пикселях кадра
     * @param oy     Y начала касания
     * @param cx     X текущего положения пальца
     * @param cy     Y текущего положения пальца
     * @return 0 успех; 8 внутренняя блокировка
     */
    public static native int setStick(int active, int ox, int oy, int cx, int cy);

    /**
     * Выбрать улучшение по ключу из текущего предложения.
     * Ключ вне предложения отвергается — применить улучшение мимо меню нельзя.
     *
     * @return 0 успех; 9 нет боя; 11 выбор закрыт или ключа нет в предложении
     */
    public static native int choose(String key);

    /**
     * Предпочтительный способ выбора: вместе с номером предложения.
     * Guard против запоздалого тапа: если меню уже сменилось, номер
     * не совпадёт и выбор отвергнется, даже когда ключ есть и в новом меню.
     *
     * @param serial номер из state()[6] или из choiceOptions
     * @return 0 успех; 9 нет боя; 11 меню закрыто, ключ не предложен или номер устарел
     */
    public static native int chooseAt(long serial, String key);

    /**
     * Состояние боя одним вызовом. out длиной минимум 7:
     * [tick, heroHp, heroX, heroY, alive, pendingChoice, choiceSerial].
     *
     * @return 0 успех; 9 нет боя
     */
    public static native int state(int[] out);

    /**
     * Ключи текущего предложения через разделитель. Пустая строка — выбора нет.
     *
     * @return длина строки без завершающего нуля
     */
    public static native int choiceOptions(byte[] buf, char sep);

    /** Довести бой до абсолютного тика без отрисовки. */
    public static native int runTo(int tick);

    /**
     * Кадр длиной {@code frameMs} миллисекунд: вернуть абсолютный тик, до
     * которого бой обязан дойти, и положить его в {@code out[0]}.
     *
     * <p>Тик считается по СУММЕ игрового времени, а не по числу кадров:
     * 30, 60 и 144 кадра в секунду дают один и тот же мир. Округлять длину
     * каждого кадра нельзя — 16 мс при 60 Гц это 0.96 тика, и после
     * округления вниз тик не сдвинется никогда.
     *
     * <p>На паузе время не копится: кадры можно звать, тик останется прежним.
     * Тик НЕ двигает — шагает runTo/draw/drawRgb565.
     *
     * @return 0 успех; 2 массив мал; 19 часы не заведены (боя нет)
     */
    public static native int clockAdvance(int frameMs, int[] out);

    /**
     * Накопленное игровое время кадра и частота тиков из контента:
     * {@code out = [msLow, msHigh, rateHz]} (время 64-битное, двумя половинами).
     *
     * @return 0 успех; 2 массив мал; 19 часы не заведены
     */
    public static native int clock(int[] out);

    /**
     * Самый быстрый путь отрисовки: довести бой до тика, нарисовать кадр
     * ВНУТРИ библиотеки и ничего не копировать. Затем взять буфер через
     * framePtr() и показать его на экране.
     *
     * <p>Не кодирует PNG: злиб тратит 73–89% времени кадра, а для показа
     * на экране он не нужен.
     *
     * @return 0 успех; 6 бой не смог шагнуть; 13 бой не открыт
     */
    public static native int draw(int tick, int width, int height);

    /**
     * Указатель на внутренний буфер последнего кадра (RGB8, width*height*3).
     * Валиден до следующего draw/renderFrame/reset. Длину пишет в outLen[0].
     *
     * @return адрес или 0, если кадра ещё нет
     */
    public static native long framePtr(int[] outLen);

    /**
     * Кадр из памяти библиотеки в int[] как ARGB_8888 для Bitmap.
     *
     * @param ptr   адрес из framePtr()
     * @param out   массив длиной не меньше count
     * @param count число пикселей (ширина * высота)
     * @return 0 ок; 2 массив мал или адрес нулевой
     */
    /**
     * Нарисовать кадр и получить ARGB одним вызовом.
     *
     * Прежняя пара draw + framePtr + rgbToArgb читала память по указателю
     * ПОСЛЕ снятия блокировки в Rust: смена размера окна пересоздавала
     * буфер, и читался освобождённый адрес. Отсюда мусор на экране, падения
     * в libc и зависания «через раз».
     */
    public static native int drawArgb(int[] out, int tick, int width, int height);

    /**
     * Кадр ПРЯМО в прямой буфер ({@code ByteBuffer.allocateDirect}) в формате
     * RGB565 — самый дешёвый путь кадра.
     *
     * <p>Почему не {@code drawRgb565(short[])}: короткие массивы в ART лежат
     * в куче Java, и JNI обязан либо отдать копию, либо закрепить массив —
     * это отдельный проход по 2.4 млн элементов. Прямой буфер живёт вне кучи,
     * адрес отдаётся без копии, и {@code Bitmap.copyPixelsFromBuffer} забирает
     * его тоже без промежуточного массива. Замер на 1080x2207: 0.83 мс против
     * 0.27 мс.
     *
     * <p>Буфер обязан быть {@code allocateDirect}, иначе вернётся 2: обычный
     * {@code ByteBuffer} не имеет стабильного адреса.
     *
     * @return 0 успех; 2 буфер не прямой или пуст; 6 бой не шагнул;
     *         12 буфер мал; 13 боя нет; 15 stride меньше width
     */
    public static native int drawRgb565Direct(java.nio.ByteBuffer buf, int tick,
                                             int width, int height, int stride);

    /**
     * Снимок меню выбора: serial, число вариантов и пары ключ/подпись.
     * Один вызов — чтобы номер и список были из одного розыгрыша.
     * Возвращает длину данных, 0 — выбора нет, отрицательное — мало места.
     */
    public static native int choiceMenu(byte[] buf);

    public static native int rgbToArgb(long ptr, int[] out, int count);

    /**
     * То же, но с копией кадра в память вызывающего. Нужно, если буфер
     * библиотеки нельзя отдать на экран напрямую.
     *
     * @return 0 успех; 12 буфер мал; 13 бой не открыт
     */
    public static native int renderRgb(byte[] out, int tick, int width, int height);

    /**
     * Пауза сима. На паузе тик не идёт и НЕ копится: снял паузу — бой
     * продолжается с того же тика, пропущенное не догоняется.
     * Это отдельный флаг от блокировки ввода: бой может стоять, пока
     * ввод открыт, и идти, пока ввод закрыт.
     *
     * @return 0 успех; 9 бой не открыт
     */
    public static native int setPaused(boolean paused);

    /**
     * Заблокировать ввод, не останавливая бой: так экран меню или мини-игра
     * забирают касания, а волна продолжается.
     *
     * @return 0 успех; 9 бой не открыт
     */
    public static native int setInputBlocked(boolean blocked);

    /**
     * Смена фокуса окна. Потеря (gained=false) сбрасывает зажатый стик и
     * закрывает ввод — иначе герой идёт сам без пальца. Возврат открывает
     * ввод, но направление не восстанавливает.
     *
     * @return 0 успех; 9 бой не открыт
     */
    public static native int focus(boolean gained);

    /**
     * Два флага кадра в out длиной минимум 2: [paused, inputBlocked].
     * Отдельный вызов, а не расширение state(): приложение, собранное под
     * старый контракт из 7 чисел, не получает мусор в конце массива.
     *
     * @return 0 успех; 2 буфер мал; 9 бой не открыт
     */
    public static native int flags(int[] out);

    /**
     * Состояние для экрана: [hp, hp_max, xp, xp_next, level, tick, enemies].
     *
     * Отдельно от state: в старом массиве нет максимума hp и порога опыта,
     * а без них полосы не нарисовать — нечего взять в знаменатель.
     */
    public static native int hud(int[] out);

    /**
     * Инвентарь строкой: {@code ключ:стаки ... }.
     *
     * Возврат — длина в байтах, отрицательное значение — нужный размер
     * (буфер был мал). Список предметов задаётся контентом, поэтому он
     * текстом, а не фиксированным массивом чисел.
     */
    public static native int inventory(byte[] buf);

    /** Текущий бонус урона героя. -1 если бой не открыт. */
    public static native int bonus();

    /** Убить всех врагов — только для отладки и тестов. */
    public static native int killAll();


    /**
     * Ключи классов, объявленных в контенте, через разделитель {@code sep}.
     *
     * <p>Это меню выбора, и оно целиком из данных: список берётся из
     * `classes` контента, а не пишется в приложении вторым литералом.
     * Порядок по алфавиту ключей — одинаковый при каждом запуске.
     *
     * <p>С пустым {@code buf} возвращает длину строки: UI сначала узнаёт
     * размер, потом выделяет массив.
     *
     * @return длина строки без завершающего нуля; 0 контент не читается
     */
    public static native int classOptions(String contentDir, byte[] buf, char sep);

    /**
     * Открыть бой выбранным классом. Пустой ключ — класс из контента.
     *
     * <p>Класс выбирается ДО первого тика: статы героя, набор заклинаний и
     * пассивки считаются при сборке боя, поэтому смена класса после старта
     * не «переодевает» героя, а начинает другой забег.
     *
     * <p>Ключ, которого нет в контенте, отвергается: игрок только что ткнул
     * в этот класс в меню, и молча играть прежним значит соврать ему.
     *
     * @return 0 успех; 2 пустой путь; 4 контент не читается;
     *         5 класса нет в контенте (или бой не собрался)
     */
    public static native int openWithClass(String contentDir, String classKey);

    /**
     * Класс текущего боя ({@code mod:id}). С пустым буфером — длина строки.
     *
     * @return длина строки; 0 боя нет или забег без класса
     */
    public static native int currentClass(byte[] buf);

    /**
     * Причина последнего отказа запуска: почему контент неиграбелен.
     * Пустая строка — причины нет.
     */
    public static native int reason(byte[] buf);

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
            case 9: return "no battle open";
            case 10: return "direction outside -1..1";
            case 11: return "choice not open or key not offered";
            case 12: return "buffer too small";
            case 13: return "battle not open";
            case 20: return "content is not playable (see reason)";
            case 14: return "input blocked";
            case 15: return "stride narrower than width";
            case 16: return "save file unreadable or unwritable";
            case 17: return "save from another content set";
            case 18: return "save progress does not fit the content";
            case 19: return "clock not started";
            case -1: return "content load failed";
            default: return "unknown code " + code;
        }
    }

    /**
     * Кадр в буфер окна RGB565: без PNG, объём вдвое меньше RGB888.
     *
     * <p>Путь для ANativeWindow с WINDOW_FORMAT_RGB_565: нарисовать и упаковать
     * в буфер вызывающего. Шаг строки окна передаётся явно — он больше ширины,
     * если строка выровнена, и подмена его шириной сдвигает картинку косой.
     *
     * <p>Длина массива: (height-1)*stride + width (см. rgb565Len), не
     * width*height: последняя строка кончается на width.
     *
     * @return 0 успех; 2 массив пуст; 6 бой не смог шагнуть;
     *         12 буфер мал; 13 бой не открыт; 15 stride меньше width
     */
    public static native int drawRgb565(short[] out, int tick, int width, int height, int stride);

    /** Сколько short нужно для кадра при шаге строки окна. */
    public static native int rgb565Len(int width, int height, int stride);

    /**
     * Прогресс героя: out длиной минимум 3 — [level, xpLow, xpHigh].
     *
     * <p>Опыт 64-битный и отдаётся двумя половинами: обрезанный счётчик соврал
     * бы молча. Уровень — число пройденных ступеней (0 — ни одной).
     *
     * @return 0 успех; 2 массив мал; 9 нет боя
     */
    public static native int progress(int[] out);

    /**
     * Записать прогресс боя (тик, волну, героя, бонус) в файл.
     *
     * <p>Атомарно: временный файл рядом, sync, rename. Обрыв записи не портит
     * прошлый сейв. {@code contentDir} нужен ради списка модов и версий —
     * сейв хранит ключи, а не индексы.
     *
     * @return 0 успех; 4 контент не читается; 9 бой не открыт; 16 не записался
     */
    public static native int save(String path, String contentDir);

    /**
     * Поднять бой из сейва вместо текущего.
     *
     * <p>Загруженный бой продолжается с записанного тика: пройденные волны не
     * спавнятся снова, интервалы заклинаний не сбрасываются. Отказ не начинает
     * забег молча — у каждого случая свой код.
     *
     * @return 0 успех; 4 контент не читается; 16 сейв не читается;
     *         17 сейв не от этого контента; 18 прогресс не сходится с контентом
     */
    public static native int load(String path, String contentDir);
}
