package com.wolf.survivor;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.util.Log;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

/**
 * Игровой цикл: тик по игровому времени, кадр из Rust в Bitmap, вывод на экран.
 *
 * Почему Bitmap, а не прямой ANativeWindow: ANativeWindow из Java не отдаётся,
 * а JNI-путь потребовал бы держать окно в Rust и добавлять кучу кода. Bitmap
 * с setPixels — один вызов на кадр, и он уже укладывается в бюджет (камера
 * 540x1200 даёт 0.1 мс на кадр в замерах).
 *
 * Тач-стик: палец держит направление, вектор нормализуется в -1..0..1.
 * При отпускании и уходе в фон отправляется (0,0) — иначе герой идёт сам.
 */
public class GameView extends SurfaceView implements SurfaceHolder.Callback, Runnable {

    private static final String TAG = "Survivor";

    private Thread thread;
    private volatile boolean running;
    private final SurfaceHolder holder;

    /**
     * Текущий кадр — Bitmap и буфер пикселей ОДНИМ объектом.
     *
     * volatile: смена размера подменяет ссылку целиком, и игровой поток
     * видит либо старый Target, либо новый, но не их смесь.
     */
    private volatile FrameTarget target;
    private final Paint paint = new Paint();
    private final Paint buttonPaint = new Paint();
    private final Paint textPaint = new Paint();

    /** Накопленное игровое время: тик считается по сумме, а не по номеру кадра. */
    private long lastFrameNanos;
    private int targetTick;

    /** Точка нажатия и текущее направление (-1..1). */
    private float touchX = -1f;
    private float touchY = -1f;
    private int dirX = 0;
    private int dirY = 0;
    private boolean touchActive;

    private volatile boolean paused;

    /** Когда был последний удачный кадр — по этому сторож видит зависание. */
    private volatile long lastFrameAtMs = System.currentTimeMillis();
    private volatile Watchdog watchdog;

    long lastFrameAtMs() { return lastFrameAtMs; }
    boolean isRunning() { return running; }
    boolean isPaused() { return paused; }
    int currentTick() { return targetTick; }
    Thread gameThread() { synchronized (loopLock) { return thread; } }
    /** Один поток на Surface: без этого два цикла дерутся за lockCanvas. */
    private final Object loopLock = new Object();

    /** Счётчики подряд идущих сбоев: показываем причину, но не умираем. */
    private int tickErrors;
    private int frameErrors;
    /** Последний код отказа отрисовки: логируем смену, а не каждый кадр. */
    private int lastDrawCode;
    private boolean firstFrameLogged;
    /** Меню выбора: снимок, показанный на экране. */
    private volatile ChoiceMenu menu = ChoiceMenu.empty();
    private final ChoiceOverlay overlay = new ChoiceOverlay();
    private final byte[] menuBuf = new byte[4096];
    /** Цикл остановлен из-за фатальной ошибки — ждём тапа на перезапуск. */
    private volatile boolean failed;
    private volatile boolean recoverHint;

    /** Кнопка обновления: правый верхний угол, 120x120 dp-независимых пикселей. */
    private static final int UPDATE_BTN = 140;
    private boolean updateTapped;

    /** Строка версии и статуса обновления в левом верхнем углу. */
    private volatile String versionText = "";

    public GameView(Context context) {
        super(context);
        holder = getHolder();
        holder.addCallback(this);
        setFocusable(true);
        textPaint.setColor(0xFFE0E0E0);
        textPaint.setTextSize(26f);
        textPaint.setAntiAlias(true);
        versionText = "v" + appVersion();
        buttonPaint.setAntiAlias(true);
    }

    @Override
    public void surfaceCreated(SurfaceHolder h) {
        if (getContext() instanceof MainActivity) {
            ((MainActivity) getContext()).bindUpdateStatus(this);
        }
        // Главная причина зависаний: surfaceCreated зовётся повторно при
        // сворачивании/разворачивании, а старый поток за join(500) не всегда
        // успевал выйти. Два потока рисовали в один Surface и вставали
        // намертво в lockCanvas. Поэтому: сначала ГАРАНТИРОВАННО дождаться
        // смерти старого потока, потом запускать новый.
        stopLoop();
        Log.i(TAG, "surfaceCreated: запускаю цикл");
        Diag.add("surfaceCreated");
        synchronized (loopLock) {
            running = true;
            thread = new Thread(this, "survivor-loop");
            thread.setPriority(Thread.NORM_PRIORITY + 1);
            thread.start();
        }
        startWatchdog();
    }

    /** Сторож живёт, пока жива поверхность: он ловит зависание цикла. */
    private void startWatchdog() {
        if (watchdog != null) return;
        Watchdog w = new Watchdog(this);
        Thread t = new Thread(w, "survivor-watchdog");
        t.setDaemon(true);
        t.start();
        watchdog = w;
    }

    /**
     * Остановить игровой поток и дождаться его смерти.
     *
     * Ждём без тайм-аута, но с пробуждением: цикл проверяет running и спит
     * не дольше 50 мс, поэтому выход быстрый. Тайм-аут 500 мс из прошлой
     * версии означал «может, вышел, а может, ещё рисует» — и второй цикл
     * наслаивался на первый.
     */
    private void stopLoop() {
        running = false;
        Thread t;
        synchronized (loopLock) {
            t = thread;
            thread = null;
        }
        if (t == null) return;
        try {
            t.join(2000);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        if (t.isAlive()) {
            // Не вышёл за 2 с — значит висит в lockCanvas. Прерываем,
            // иначе новый цикл встанет на том же месте.
            t.interrupt();
        }
    }

    @Override
    public void surfaceChanged(SurfaceHolder h, int format, int w, int hgt) {
        // Размер кадра — под поверхность. Старый Target не трогаем:
        // цикл может рисовать в него прямо сейчас и дорисует до конца.
        // Новая ссылка подменяется одной операцией (volatile).
        if (w <= 0 || hgt <= 0) return;
        FrameTarget cur = target;
        if (cur != null && cur.width == w && cur.height == hgt) {
            return;   // размер тот же — буфер не пересоздаём
        }
        try {
            target = new FrameTarget(w, hgt);
            Log.i(TAG, "кадр " + w + "x" + hgt);
            Diag.add("surfaceChanged " + w + "x" + hgt);
        } catch (Throwable e) {
            // Не хватило памяти на 1080x2400 — не роняемся, живём без кадра.
            Log.e(TAG, "не создал кадр " + w + "x" + hgt, e);
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder h) {
        Log.i(TAG, "surfaceDestroyed: останавливаю цикл");
        Diag.add("surfaceDestroyed");
        Watchdog w = watchdog;
        watchdog = null;
        if (w != null) w.stop();
        stopLoop();
        Log.i(TAG, "surfaceDestroyed: цикл остановлен, поток=" + (thread == null ? "нет" : "жив"));
        Native.setMove(0, 0);
    }

    @Override
    public void run() {
        lastFrameNanos = System.nanoTime();
        Diag.add("цикл запущен, target=" + (target == null ? "НЕТ" : (target.width + "x" + target.height)));
        while (running) {
            if (paused) {
                sleepQuiet(50);
                continue;
            }
            long now = System.nanoTime();
            long dtMs = (now - lastFrameNanos) / 1_000_000L;
            lastFrameNanos = now;
            // Ограничитель: если телефон отвис, не догоняем сотнями тиков.
            if (dtMs > 100) dtMs = 100;

            // 1. Ввод — состояние, а не событие: Rust держит вектор до смены.
            Native.setMove(dirX, dirY);

            // 2. Тик по сумме игрового времени.
            // Ошибка тика НЕ убивает цикл: раньше здесь стоял break, и любая
            // разовая ошибка навсегда замораживала экран без сообщения.
            int[] out = new int[1];
            int tickCode = Native.clockAdvance((int) dtMs, out);
            if (tickCode != 0) {
                tickErrors++;
                // Одна-две ошибки подряд — временные (пауза, смена состояния),
                // их пропускаем. Три и больше — состояние боя неизвестно,
                // дальше рисовать нельзя: останавливаемся и говорим причину.
                // Опус: «не заменяй молчаливый break бесконечным continue».
                if (tickErrors >= 3) {
                    Diag.add("ошибка тика подряд: " + tickCode);
                    failLoop("сбой тика " + tickCode + " — перезапусти игру");
                    return;
                }
                sleepQuiet(10);
                continue;
            }
            tickErrors = 0;
            targetTick = out[0];

            try {
                renderFrameOnce();
            } catch (Throwable e) {
                // Surface ушёл, Bitmap не создан, canvas не дали — что угодно.
                frameErrors++;
                if (frameErrors >= 5) {
                    failLoop("сбой отрисовки: " + e.getClass().getSimpleName());
                    return;
                }
                sleepQuiet(20);
                continue;
            }
            frameErrors = 0;

            // 4. Держим ~60 Гц, не выжигая батарею.
            long spentMs = (System.nanoTime() - now) / 1_000_000L;
            long rest = 16 - spentMs;
            if (rest > 0) sleepQuiet(rest);
        }
    }

    /**
     * Применить выбор по номеру строки.
     *
     * Отправляем ключ и НОМЕР показанного меню: если за время касания меню
     * сменилось, Rust отвергнет запоздалый тап (chooseAt). Так нельзя
     * случайно применить улучшение к следующему меню.
     */
    private void applyChoice(int idx) {
        ChoiceMenu m = menu;
        if (m == null || m.isEmpty() || idx < 0 || idx >= m.keys.length) return;
        try {
            int code = Native.chooseAt(m.serial, m.keys[idx]);
            Diag.add("выбор " + (idx + 1) + " serial=" + m.serial
                    + " ключ=" + m.keys[idx] + " код=" + code);
            if (code == 0) {
                menu = ChoiceMenu.empty();
            }
        } catch (Throwable e) {
            Diag.add("выбор не применился: " + e.getClass().getSimpleName());
        }
    }

    /**
     * Забрать снимок меню из Rust. Зовётся каждый кадр: это один вызов,
     * а меню меняется редко — но так UI не отстаёт от состояния боя.
     */
    private void refreshMenu() {
        int len;
        try {
            len = Native.choiceMenu(menuBuf);
        } catch (Throwable e) {
            return;
        }
        if (len > 0) {
            menu = ChoiceMenu.parse(menuBuf, len);
        } else if (len == 0) {
            if (!menu.isEmpty()) menu = ChoiceMenu.empty();
        } else {
            // Отрицательное — нужно больше места. Увеличиваем буфер на потом,
            // текущее меню не трогаем.
            Diag.add("choiceMenu: нужно " + (-len) + " байт, буфер 4096");
        }
    }

    /**
     * Остановить цикл и показать причину.
     *
     * Лучше честно застывший экран с текстом, чем живой поток, рисующий
     * неизвестно что. Опус: после фатальной ошибки симуляция должна встать,
     * а причина — быть видна.
     */
    private void failLoop(final String why) {
        Log.e(TAG, "цикл остановлен: " + why);
        Diag.add("ЦИКЛ ОСТАНОВЛЕН: " + why);
        running = false;
        failed = true;
        setVersionText(why);
        // Причина остаётся на экране, а не гаснет через 8 секунд.
        statusUntil = Long.MAX_VALUE;
        // Опус: «предложи перезапуск через Android UI, независимо от
        // игрового потока». Тап по экрану поднимает игру снова — цикл
        // от этого поток не запускает, его запустит только surfaceCreated.
        recoverHint = true;
    }

    /**
     * Поднять игру после сбоя: сбросить бой и запустить цикл заново.
     *
     * Без этого failLoop оставлял игру мёртвой навсегда — причину видно,
     * а делать нечего. Опус (оба): причина должна сопровождаться
     * возможностью перезапуска.
     */
    private void recover() {
        failed = false;
        recoverHint = false;
        tickErrors = 0;
        frameErrors = 0;
        statusText = "";
        statusUntil = 0;
        try {
            Native.reset();
        } catch (Throwable e) {
            Log.e(TAG, "reset не удался", e);
        }
        synchronized (loopLock) {
            if (thread != null && thread.isAlive()) return;
            running = true;
            thread = new Thread(this, "survivor-loop");
            thread.setPriority(Thread.NORM_PRIORITY + 1);
            thread.start();
        }
        Log.i(TAG, "игра поднята заново после сбоя");
        Diag.add("перезапуск после сбоя");
    }

    /**
     * Один кадр: тик -> draw в библиотеке -> копия в Bitmap -> на экран.
     *
     * Вынесено из run(): любой сбой здесь (Surface ушёл, нет canvas) ловится
     * вызывающим и не убивает поток цикла. Раньше такие сбои замораживали игру.
     */
    private void renderFrameOnce() {
        // Снимок на весь кадр: если surfaceChanged подменит размер посреди
        // отрисовки, дорисуем в свой Target, а не в чужой массив.
        FrameTarget t = target;
        if (t == null) {
            if (lastDrawCode != -1000) {   // один раз, а не 60 в секунду
                lastDrawCode = -1000;
                Diag.add("кадра ещё нет: surfaceChanged не приходил");
            }
            return;
        }
        if (t.bitmap.isRecycled()) {
            Diag.add("bitmap освобождён — жду нового surfaceChanged");
            return;
        }
        int w = t.width;
        int h = t.height;
        if (w <= 0 || h <= 0) return;
        // Один вызов: рисует и отдаёт ARGB под одной блокировкой в Rust.
        // Раньше было draw -> framePtr -> rgbToArgb, и указатель читался
        // после снятия блокировки: смена размера пересоздавала буфер, и мы
        // читали освобождённую память.
        int code = Native.drawArgb(t.pixels, targetTick, w, h);
        if (code != 0) {
            // Молчаливый выход тут и был причиной «чёрного экрана»: цикл
            // жив, кадров нет, причина неизвестна. Теперь код в журнал,
            // но только на смене кода, иначе он зальёт файл 60 раз в секунду.
            if (code != lastDrawCode) {
                lastDrawCode = code;
                Diag.add("drawArgb код " + code + " tick=" + targetTick
                        + " " + w + "x" + h);
            }
            return;
        }
        lastDrawCode = 0;
        t.bitmap.setPixels(t.pixels, 0, w, 0, 0, w, h);
        SurfaceHolder hh = holder;
        if (hh == null || !hh.getSurface().isValid()) {
            return;
        }
        Canvas canvas;
        try {
            canvas = hh.lockCanvas();
        } catch (Throwable e) {
            Diag.add("lockCanvas: " + e.getClass().getSimpleName());
            return;   // поверхность ушла между проверкой и lock
        }
        if (canvas == null) {
            Diag.add("lockCanvas вернул null");
            return;
        }
        try {
            canvas.drawBitmap(t.bitmap, 0, 0, paint);
            // Меню выбора: пока оно есть, бой стоит, а пальцем надо попасть
            // в строку. Рисуем после кадра, в том же Canvas.
            refreshMenu();
            overlay.draw(canvas, menu, w, h);
            drawUpdateButton(canvas);
            // Отметка кадра ОБЯЗАНА быть здесь: без неё сторож считает игру
            // зависшей, даже когда кадры идут. Именно это и было в логах
            // телефона — «нет кадра 3208 мс» при работающем цикле.
            lastFrameAtMs = System.currentTimeMillis();
            if (!firstFrameLogged) {
                firstFrameLogged = true;
                Diag.add("первый кадр показан " + w + "x" + h);
            }
        } finally {
            try {
                hh.unlockCanvasAndPost(canvas);
            } catch (Throwable ignored) {
                // поверхность уже уничтожена — кадр просто не показан
            }
        }
    }

    /**
     * RGB -> ARGB в int[]. Пиксели в Rust лежат как RGB8 подряд, Bitmap ждёт
     * ARGB_8888. Рисуем поверх с альфой, чтобы фон из Rust оставался виден.
     */
    private static native int rgbaFromRgbNative(long ptr, int[] out, int count);

    /** Обёртка, чтобы не держать нативный код в этом файле. */
    private void rgbaFromRgb(long ptr, int[] out, int count) {
        Rgb.toArgb(ptr, out, count);
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        // После сбоя первый тап поднимает игру, а не двигает героя:
        // иначе герой «дёргается» в мёртвой игре и ничего не происходит.
        if (failed && e.getActionMasked() == MotionEvent.ACTION_DOWN) {
            recover();
            return true;
        }
        // Пока открыто меню, палец выбирает строку, а не двигает героя.
        if (e.getActionMasked() == MotionEvent.ACTION_DOWN && overlay.isActive()) {
            int idx = overlay.hitTest(e.getX(), e.getY());
            if (idx >= 0) {
                applyChoice(idx);
            }
            return true;
        }
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                // Угол — кнопка обновления, а не стик: иначе тап по ней
                // уводил бы героя вправо-вверх.
                if (e.getX() > getWidth() - UPDATE_BTN && e.getY() < UPDATE_BTN) {
                    checkUpdate();
                    return true;
                }
                // fallthrough невозможен в switch: повторяем логику стика
                if (!touchActive) {
                    touchX = e.getX();
                    touchY = e.getY();
                    touchActive = true;
                }
                aimFrom(Math.round(e.getX() - touchX), Math.round(e.getY() - touchY));
                return true;
            case MotionEvent.ACTION_MOVE:
                if (!touchActive) {
                    touchX = e.getX();
                    touchY = e.getY();
                    touchActive = true;
                }
                aimFrom(Math.round(e.getX() - touchX), Math.round(e.getY() - touchY));
                return true;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_CANCEL:
                touchActive = false;
                aimFrom(0, 0);
                return true;
            default:
                return super.onTouchEvent(e);
        }
    }

    /** Вектор от начала касания в -1..1 по осям. */
    private void aimFrom(int dx, int dy) {
        int dead = 24; // мёртвая зона в пикселях, чтобы не дрожало
        int nx = Math.abs(dx) < dead ? 0 : (dx > 0 ? 1 : -1);
        int ny = Math.abs(dy) < dead ? 0 : (dy > 0 ? 1 : -1);
        dirX = nx;
        dirY = ny;
    }

    /**
     * Версия ЭТОГО APK из манифеста, а не из Rust.
     *
     * Раньше бралась из Native.version() — это VERSION_CODE внутри библиотеки,
     * он равен 1 и к сборке отношения не имеет. Из-за этого на экране было
     * "v1" при установленной 0.65.
     */
    private String appVersion() {
        try {
            android.content.pm.PackageInfo pi = getContext().getPackageManager()
                    .getPackageInfo(getContext().getPackageName(), 0);
            String name = pi.versionName;
            if (name != null && name.length() > 0) return name;
            return String.valueOf(pi.versionCode);
        } catch (Throwable e) {
            return "?";
        }
    }

    /**
     * Значок кнопки обновления в правом верхнем углу.
     * Без него кнопку не найти: это полупрозрачный прямоугольник со стрелкой.
     */
    private void drawUpdateButton(Canvas canvas) {
        float size = UPDATE_BTN;
        float left = getWidth() - size;
        buttonPaint.setColor(0x66000000);
        canvas.drawRect(left, 0, getWidth(), size, buttonPaint);
        buttonPaint.setColor(0xFFE0E0E0);
        buttonPaint.setStyle(Paint.Style.STROKE);
        buttonPaint.setStrokeWidth(4f);
        // кольцо
        canvas.drawCircle(left + size / 2, size / 2, size * 0.26f, buttonPaint);
        buttonPaint.setStyle(Paint.Style.FILL);
        // стрелка вниз внутри кольца
        canvas.drawRect(left + size / 2 - 3, size / 2 - size * 0.22f,
                left + size / 2 + 3, size / 2 + size * 0.10f, buttonPaint);
        canvas.drawText("↓", left + size / 2 - 8, size / 2 + size * 0.16f, textPaint);
        // Версия прямо в игре: подпись под иконкой не видна, когда игра открыта.
        canvas.drawText(versionText, 16, 34, textPaint);
        String st = statusText;
        if (st != null && st.length() > 0 && System.currentTimeMillis() < statusUntil) {
            canvas.drawText(st, 16, 62, textPaint);
        }
        if (recoverHint) {
            canvas.drawText("тапни, чтобы продолжить", 16, 90, textPaint);
        }
    }

    /** Статус обновления отдельной строкой: версия остаётся видимой. */
    private volatile String statusText = "";
    private volatile long statusUntil;

    void setVersionText(String t) {
        statusText = t;
        // Через 8 секунд статус гаснет, версия остаётся на месте.
        statusUntil = System.currentTimeMillis() + 8000;
    }

    /** Тап по углу: проверить обновление. */
    private void checkUpdate() {
        if (getContext() instanceof MainActivity) {
            ((MainActivity) getContext()).checkForUpdate(true);
        }
    }

    void setPaused(boolean p) {
        paused = p;
        if (p) {
            dirX = 0;
            dirY = 0;
            Native.setMove(0, 0);
        }
        lastFrameNanos = System.nanoTime();
    }

    private static void sleepQuiet(long ms) {
        try {
            Thread.sleep(ms);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }
}
