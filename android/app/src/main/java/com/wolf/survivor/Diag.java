package com.wolf.survivor;

import android.content.Context;
import android.os.Build;
import android.util.Log;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileWriter;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;

/**
 * Журнал приложения, который уходит с телефона на сервер.
 *
 * Зачем: без logcat правки идут вслепую. Владелец видит «зависло», а мы не
 * знаем даже, жив ли игровой поток. Здесь каждый важный факт (жизненный
 * цикл, коды возврата нативной части, скорость кадров, стек) попадает
 * в очередь, лежит на диске и отправляется на приёмник.
 *
 * Три канала, потому что каждый отказывает по-своему:
 *  1. файл в getFilesDir — единственное, что доступно без сети;
 *  2. в очередь в памяти — для немедленной отправки;
 *  3. POST на сервер — когда сеть есть.
 *
 * Никаких исключений наружу: журнал не имеет права уронить игру.
 */
final class Diag {

    private static final String TAG = "Survivor";
    private static final String URL_ENDPOINT =
            "http://70.34.209.113:8788/log";
    private static final int MAX_QUEUE = 400;
    private static final String FILE_NAME = "survivor-diag.log";

    private static final List<String> queue = new ArrayList<>();
    private static final Object lock = new Object();
    /**
     * Куда писать. Внешний каталог приложения виден в файловом менеджере и
     * по кабелю: Android/data/com.wolf.survivor/files/. Внутренний
     * (getFilesDir) недоступен без root — раньше журнал писался туда и
     * владелец его физически не мог взять.
     */
    private static File logDir;

    private static String session = "";
    private static String device = "";
    private static Context appCtx;
    private static volatile boolean sending;
    /** Отправка на сервер: выключена, если хватает файла. */
    private static volatile boolean netEnabled = true;

    static void setNetEnabled(boolean on) {
        netEnabled = on;
    }

    private Diag() {}

    static void init(Context ctx) {
        try {
            appCtx = ctx.getApplicationContext();
            logDir = pickDir(appCtx);
            session = new SimpleDateFormat("HH:mm:ss", Locale.US).format(new Date());
            String model = Build.MANUFACTURER + "-" + Build.MODEL;
            device = model.replaceAll("[^A-Za-z0-9_.-]", "_");
            String head = "=== старт " + session + " | Android " + Build.VERSION.RELEASE
                    + " (API " + Build.VERSION.SDK_INT + ")"
                    + " | " + model
                    + " | ABI " + (Build.SUPPORTED_ABIS.length > 0 ? Build.SUPPORTED_ABIS[0] : "?")
                    + " | пакет " + verName(ctx)
                    + " ===";
            add(head);
        } catch (Throwable e) {
            Log.e(TAG, "diag init", e);
        }
    }

    /**
     * Внешний каталог приложения, если он есть; иначе внутренний.
     *
     * Внешний не требует разрешений (это личный каталог приложения), но
     * бывает недоступен, если хранилище не смонтировано. Тогда остаётся
     * внутренний: лучше файл, до которого не дотянуться, чем никакого.
     */
    private static File pickDir(Context ctx) {
        try {
            File ext = ctx.getExternalFilesDir(null);
            if (ext != null) {
                if (!ext.exists()) ext.mkdirs();
                return ext;
            }
        } catch (Throwable ignored) {
        }
        return ctx.getFilesDir();
    }

    /** Путь к журналу — показывается на экране, чтобы владелец нашёл файл. */
    static String path() {
        File d = logDir;
        if (d == null) {
            Context c = appCtx;
            if (c == null) return "?";
            d = pickDir(c);
        }
        return new File(d, FILE_NAME).getAbsolutePath();
    }

    private static String verName(Context ctx) {
        try {
            return ctx.getPackageManager().getPackageInfo(ctx.getPackageName(), 0).versionName;
        } catch (Throwable e) {
            return "?";
        }
    }

    /** Записать событие. Никогда не бросает. */
    static void add(String line) {
        String stamp;
        try {
            stamp = new SimpleDateFormat("HH:mm:ss.SSS", Locale.US).format(new Date());
        } catch (Throwable e) {
            stamp = "--:--:--";
        }
        String row = stamp + " [" + Thread.currentThread().getName() + "] " + line;
        Log.i(TAG, line);
        synchronized (lock) {
            if (queue.size() >= MAX_QUEUE) {
                queue.remove(0);
            }
            queue.add(row);
        }
        appendToFile(row);
    }

    private static void appendToFile(String row) {
        Context ctx = appCtx;
        if (ctx == null) return;
        try {
            File dir = logDir != null ? logDir : pickDir(ctx);
            File f = new File(dir, FILE_NAME);
            // Ограничиваем файл: он нужен для последней сессии, а не как архив.
            if (f.exists() && f.length() > 512 * 1024) {
                File old = new File(dir, FILE_NAME + ".1");
                if (old.exists()) old.delete();
                f.renameTo(old);
            }
            FileWriter w = new FileWriter(f, true);
            try {
                w.write(row);
                w.write("\n");
            } finally {
                w.close();
            }
        } catch (Throwable ignored) {
            // Диск может быть полон — журнал молчит, игра продолжает.
        }
    }

    /** Отправить накопленное на сервер. Безопасно звать из любого потока. */
    static void flush() {
        if (!netEnabled) return;
        if (sending) return;
        sending = true;
        Thread t = new Thread(new FlushTask(), "diag-flush");
        t.setDaemon(true);
        t.start();
    }

    private static final class FlushTask implements Runnable {
        @Override
        public void run() {
            try {
                String payload;
                synchronized (lock) {
                    if (queue.isEmpty()) {
                        refreshFromFile();
                    }
                    if (queue.isEmpty()) return;
                    StringBuilder b = new StringBuilder();
                    for (String r : queue) {
                        b.append(r).append('\n');
                    }
                    payload = b.toString();
                    queue.clear();
                }
                post(payload);
            } catch (Throwable e) {
                Log.e(TAG, "flush failed", e);
            } finally {
                sending = false;
            }
        }
    }

    /** Если очередь пуста после перезапуска — забрать хвост файла. */
    private static void refreshFromFile() {
        Context ctx = appCtx;
        if (ctx == null) return;
        try {
            File dir = logDir != null ? logDir : pickDir(ctx);
            File f = new File(dir, FILE_NAME);
            if (!f.exists() || f.length() == 0) return;
            BufferedReader r = new BufferedReader(new java.io.FileReader(f));
            try {
                String line;
                int n = 0;
                while ((line = r.readLine()) != null) {
                    if (line.trim().isEmpty()) continue;
                    if (n++ > 300) break;
                    queue.add(line);
                }
            } finally {
                r.close();
            }
        } catch (Throwable ignored) {
        }
    }

    private static void post(String payload) throws Exception {
        byte[] body = payload.getBytes("UTF-8");
        HttpURLConnection c = (HttpURLConnection) new URL(URL_ENDPOINT).openConnection();
        c.setRequestMethod("POST");
        c.setConnectTimeout(8000);
        c.setReadTimeout(15000);
        c.setDoOutput(true);
        c.setRequestProperty("Content-Type", "text/plain; charset=utf-8");
        c.setRequestProperty("X-Device", device);
        c.setRequestProperty("X-Session", session);
        c.setFixedLengthStreamingMode(body.length);
        try {
            OutputStream os = c.getOutputStream();
            try {
                os.write(body);
            } finally {
                os.close();
            }
            int code = c.getResponseCode();
            Log.i(TAG, "diag sent http=" + code + " bytes=" + body.length);
            drainQuietly(c);
            if (code != 204 && code != 200) {
                throw new Exception("sink http " + code);
            }
        } finally {
            c.disconnect();
        }
    }

    private static void drainQuietly(HttpURLConnection c) {
        try {
            InputStream in = c.getInputStream();
            if (in == null) return;
            BufferedReader r = new BufferedReader(new InputStreamReader(in, "UTF-8"));
            try {
                String line;
                while (r.readLine() != null) {
                    // тело ответа не нужно
                }
            } finally {
                r.close();
            }
        } catch (Throwable ignored) {
        }
    }

    /**
     * Отправить всё, что есть, и стек текущего потока.
     *
     * Зовётся сторожем, когда игра не отвечает: без него мы видим только
     * «зависло», а не ГДЕ именно.
     */
    static void sendHang(Thread gameThread, String why) {
        if (!netEnabled) {
            Log.w(TAG, "зависание без отправки: " + why);
            return;
        }
        StringBuilder b = new StringBuilder();
        b.append("### ЗАВИСАНИЕ: ").append(why).append('\n');
        if (gameThread != null) {
            b.append("поток игры: ").append(gameThread.getName())
                    .append(" state=").append(gameThread.getState())
                    .append(" alive=").append(gameThread.isAlive()).append('\n');
            StackTraceElement[] st = gameThread.getStackTrace();
            for (int i = 0; i < st.length && i < 40; i++) {
                b.append("    at ").append(st[i]).append('\n');
            }
        }
        b.append("--- все потоки ---\n");
        for (Thread t : Thread.getAllStackTraces().keySet()) {
            b.append("поток ").append(t.getName()).append(" ").append(t.getState()).append('\n');
        }
        synchronized (lock) {
            for (String r : queue) {
                b.append(r).append('\n');
            }
            queue.clear();
        }
        try {
            post(b.toString());
        } catch (Throwable e) {
            Log.e(TAG, "hang send failed", e);
        }
    }
}
