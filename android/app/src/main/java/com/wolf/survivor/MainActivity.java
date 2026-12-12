package com.wolf.survivor;

import android.app.Activity;
import android.content.Context;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.view.ViewGroup;
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * Экран запуска, который не даёт упасть молча.
 *
 * Зачем так: телефон не подключён к серверу, logcat снять нечем. Поэтому
 * приложение само показывает причину падения на экране и пишет файл, который
 * можно прислать. Всё тело onCreate обёрнуто в try/catch, плюс перехват
 * необработанных исключений: если упадёт позже, экран всё равно покажет текст.
 */
public class MainActivity extends Activity {
    private static final String TAG = "Survivor";
    private static final String CRASH_FILE = "survivor-crash.txt";

    /** Обновления из GitHub. Кнопка — тап по правому верхнему углу экрана. */
    private Updater updater;

    /** Куда писать: сначала внешний каталог приложения (доступен по кабелю). */
    static File crashFile(Context ctx) {
        File ext = ctx.getExternalFilesDir(null);
        if (ext != null) {
            return new File(ext, CRASH_FILE);
        }
        return new File(ctx.getFilesDir(), CRASH_FILE);
    }

    private static String header(Context ctx) {
        StringBuilder b = new StringBuilder();
        b.append("survivor\n");
        b.append("Android ").append(Build.VERSION.RELEASE)
         .append(" (API ").append(Build.VERSION.SDK_INT).append(")\n");
        String[] abis = Build.SUPPORTED_ABIS;
        b.append("ABI телефона: ");
        b.append(abis != null && abis.length > 0 ? String.join(", ", abis) : "?");
        b.append('\n');
        b.append("armeabi-v7a ").append(hasAbi(abis, "armeabi-v7a") ? "есть" : "нет")
         .append(", arm64-v8a ").append(hasAbi(abis, "arm64-v8a") ? "есть" : "нет")
         .append(", x86_64 ").append(hasAbi(abis, "x86_64") ? "есть" : "нет")
         .append('\n');
        b.append("время: ")
         .append(new SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US).format(new Date()))
         .append("\n\n");
        return b.toString();
    }

    private static boolean hasAbi(String[] abis, String want) {
        if (abis == null) return false;
        for (String a : abis) if (want.equals(a)) return true;
        return false;
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        // Журнал — первым: если дальше что-то упадёт, падение попадёт в него.
        Diag.init(this);
        Diag.add("onCreate");
        Diag.add("журнал: " + Diag.path());

        // Перехват поздних падений: обработчик в отдельном классе, без
        // анонимных классов — d8 в этой сборке на них падает.
        Thread.setDefaultUncaughtExceptionHandler(
                new CrashHandler(this, crashFile(this)));

        updater = new Updater(this);
        try {
            // Сначала игра. Если что-то не так — отчёт вместо неё.
            if (startGame()) {
                return;
            }
            show(render());
        } catch (Throwable e) {
            String text = header(this) + "ПАДЕНИЕ на старте:\n" + stack(e) + "\n";
            writeCrash(this, text);
            Log.e(TAG, "start failed", e);
            try {
                show(text);
            } catch (Throwable ignored) {
                // Экран не создаётся — остаётся только файл.
            }
        }
    }

    /**
     * Открыть бой и поставить игровой экран.
     *
     * Возвращает false, если игру запустить нельзя: тогда вызывающий покажет
     * отчёт с причиной. Молчаливого чёрного экрана больше быть не должно.
     */
    private boolean startGame() {
        try {
            if (Native.version() <= 0) {
                return false;
            }
            File contentDir = unpackContent();
            int code = Native.open(contentDir.getAbsolutePath());
            Diag.add("open(" + contentDir.getAbsolutePath() + ") = " + code);
            if (code != 0) {
                Diag.add("причина: " + reasonText());
                return false;
            }
            GameView view = new GameView(this);
            view.setContentDir(contentDir.getAbsolutePath());
            setContentView(view);
            return true;
        } catch (Throwable e) {
            Log.e(TAG, "game start failed", e);
            return false;
        }
    }

    /** Текст причины последнего отказа нативной части. */
    private String reasonText() {
        try {
            byte[] buf = new byte[512];
            int n = Native.reason(buf);
            if (n <= 0) return "(причина не указана)";
            return new String(buf, 0, Math.min(n, buf.length), "UTF-8").trim();
        } catch (Throwable e) {
            return "(reason failed: " + e.getClass().getSimpleName() + ")";
        }
    }

    /** Вся диагностика. Любое исключение здесь перехватит onCreate. */
    private String render() {
        StringBuilder report = new StringBuilder(header(this));

        int version;
        try {
            version = Native.version();
            report.append("native: ok, version ").append(version).append('\n');
        } catch (UnsatisfiedLinkError e) {
            report.append("native: НЕ ЗАГРУЗИЛСЯ\n");
            report.append("причина: ").append(e.getMessage()).append('\n');
            report.append("похоже, в APK нет .so под ABI этого телефона\n");
            return report.toString();
        } catch (Throwable e) {
            report.append("native: ошибка загрузки\n").append(stack(e));
            return report.toString();
        }

        File contentDir;
        try {
            contentDir = unpackContent();
            report.append("content: ").append(contentDir.getAbsolutePath()).append('\n');
        } catch (Throwable e) {
            report.append("content: не распаковался\n").append(stack(e));
            return report.toString();
        }

        try {
            int enemies = Native.enemyCount(contentDir.getAbsolutePath());
            report.append("врагов в бою: ").append(enemies).append('\n');
        } catch (Throwable e) {
            report.append("enemyCount упал: ").append(stack(e));
            return report.toString();
        }

        try {
            int[] clock = new int[3];
            if (Native.open(contentDir.getAbsolutePath()) == 0 && Native.clock(clock) == 0) {
                report.append("частота тиков: ").append(clock[2]).append(" Гц\n");
            }
        } catch (Throwable e) {
            report.append("clock упал: ").append(stack(e));
        }

        report.append("\nВСЁ РАБОТАЕТ. Пришли этот текст, если что-то не так.\n");
        report.append("файл: ").append(crashFile(this).getAbsolutePath()).append('\n');
        return report.toString();
    }

    private static String stack(Throwable e) {
        return CrashLog.stack(e);
    }

    private static void writeCrash(Context ctx, String text) {
        CrashLog.write(crashFile(ctx), text);
    }

    @Override
    protected void onPause() {
        super.onPause();
        Diag.add("onPause");
        Diag.flush();
        try {
            Native.setPaused(true);
            Native.focus(false);
            GameView gv = currentGameView();
            if (gv != null) gv.setPaused(true);
        } catch (Throwable ignored) {
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        Diag.add("onResume");
        if (updater != null) {
            // Пользователь мог вернуться из настроек «неизвестные источники».
            updater.retryPendingInstall();
        }
        try {
            Native.focus(true);
            Native.setPaused(false);
            GameView gv = currentGameView();
            if (gv != null) gv.setPaused(false);
        } catch (Throwable ignored) {
        }
    }

    /** Обновиться: одно нажатие, без диалогов. */
    void checkForUpdate(boolean manual) {
        if (updater != null) {
            updater.checkAndInstall();
        }
    }

    /** Куда Updater пишет статус — на экран игры. */
    void bindUpdateStatus(GameView view) {
        if (updater != null) {
            updater.setStatusSink(new ViewStatus(view));
        }
    }

    /** Текущий игровой вид, если он на экране. */
    private GameView currentGameView() {
        android.view.View v = findViewById(android.R.id.content);
        if (v instanceof android.view.ViewGroup) {
            android.view.ViewGroup g = (android.view.ViewGroup) v;
            if (g.getChildCount() > 0 && g.getChildAt(0) instanceof GameView) {
                return (GameView) g.getChildAt(0);
            }
        }
        return null;
    }

    /** Скопировать assets/content/* во внутренний каталог приложения. */
    private File unpackContent() throws IOException {
        File dir = new File(getFilesDir(), "content");
        if (!dir.exists() && !dir.mkdirs()) {
            throw new IOException("не создать " + dir);
        }
        String[] names = getAssets().list("content");
        if (names == null || names.length == 0) {
            throw new IOException("в assets нет content/");
        }
        for (String name : names) {
            File out = new File(dir, name);
            try (java.io.InputStream in = getAssets().open("content/" + name);
                 FileOutputStream os = new FileOutputStream(out)) {
                byte[] buf = new byte[8192];
                int n;
                while ((n = in.read(buf)) > 0) {
                    os.write(buf, 0, n);
                }
            }
        }
        return dir;
    }

    /** Показать текст с прокруткой: длинный стек читается на телефоне. */
    /** Показать текст с прокруткой: длинный стек читается на телефоне. */
    void show(String text) {
        if (android.os.Looper.myLooper() != android.os.Looper.getMainLooper()) {
            showOnMain(this, text);
            return;
        }
        ScrollView scroll = new ScrollView(this);
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(15f);
        view.setPadding(40, 80, 40, 40);
        view.setTextIsSelectable(true); // текст можно скопировать
        scroll.addView(view, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT));
        setContentView(scroll);
    }

    /** Вызов из чужого потока — через отдельный класс, без анонимных. */
    static void showOnMain(final MainActivity activity, final String text) {
        activity.runOnUiThread(new ShowTask(activity, text));
    }
}
