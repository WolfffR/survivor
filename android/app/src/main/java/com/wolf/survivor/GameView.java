package com.wolf.survivor;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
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

    /** Пиксели кадра из Rust: ARGB для Bitmap. */
    private Bitmap frame;
    private int[] pixels;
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
        running = true;
        thread = new Thread(this, "survivor-loop");
        thread.setPriority(Thread.NORM_PRIORITY + 1);
        thread.start();
    }

    @Override
    public void surfaceChanged(SurfaceHolder h, int format, int w, int hgt) {
        // Размер кадра — под поверхность. Буфер Rust переиспользуется,
        // поэтому пересоздание при смене размера происходит один раз.
        frame = Bitmap.createBitmap(w, hgt, Bitmap.Config.ARGB_8888);
        pixels = new int[w * hgt];
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder h) {
        running = false;
        boolean retry = true;
        while (retry) {
            try {
                if (thread != null) thread.join(500);
                retry = false;
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                retry = false;
            }
        }
        Native.setMove(0, 0);
    }

    @Override
    public void run() {
        lastFrameNanos = System.nanoTime();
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
            int[] out = new int[1];
            if (Native.clockAdvance((int) dtMs, out) != 0) {
                break;
            }
            targetTick = out[0];

            // 3. Кадр. draw рисует внутри библиотеки, затем копируем пиксели.
            int w = frame.getWidth();
            int h = frame.getHeight();
            if (Native.draw(targetTick, w, h) == 0) {
                int[] len = new int[1];
                long ptr = Native.framePtr(len);
                if (ptr != 0 && len[0] == w * h * 3) {
                    rgbaFromRgb(ptr, pixels, w * h);
                    frame.setPixels(pixels, 0, w, 0, 0, w, h);
                    Canvas canvas = holder.lockCanvas();
                    if (canvas != null) {
                        try {
                            canvas.drawBitmap(frame, 0, 0, paint);
                            drawUpdateButton(canvas);
                        } finally {
                            holder.unlockCanvasAndPost(canvas);
                        }
                    }
                }
            }

            // 4. Держим ~60 Гц, не выжигая батарею.
            long spentMs = (System.nanoTime() - now) / 1_000_000L;
            long rest = 16 - spentMs;
            if (rest > 0) sleepQuiet(rest);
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
