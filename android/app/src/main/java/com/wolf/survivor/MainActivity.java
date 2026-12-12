package com.wolf.survivor;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;

/**
 * Первый запуск: проверить, что нативная часть поднялась и бой считается.
 *
 * Ничего не рисует на экране, кроме отчёта: это диагностическая сборка,
 * чтобы на телефоне было видно, живой ли Rust-код. Рендер кадра уже умеет
 * писать PNG — следующий шаг покажет его на экране.
 */
public class MainActivity extends Activity {
    private static final String TAG = "Survivor";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        StringBuilder report = new StringBuilder();
        report.append("survivor\n\n");

        int version = -1;
        try {
            version = Native.version();
            report.append("native: ok, version ").append(version).append('\n');
        } catch (UnsatisfiedLinkError e) {
            report.append("native: НЕ ЗАГРУЗИЛСЯ\n").append(e.getMessage()).append('\n');
            Log.e(TAG, "native load failed", e);
            show(report.toString());
            return;
        }

        // Контент кладём из assets во внутренний каталог: из APK читать файлы нельзя.
        File contentDir;
        try {
            contentDir = unpackContent();
            report.append("content: ").append(contentDir.getAbsolutePath()).append('\n');
        } catch (IOException e) {
            report.append("content: не распаковался\n").append(e.getMessage()).append('\n');
            Log.e(TAG, "unpack failed", e);
            show(report.toString());
            return;
        }

        int enemies = Native.enemyCount(contentDir.getAbsolutePath());
        report.append("врагов в бою: ").append(enemies).append('\n');

        File png = new File(getCacheDir(), "frame.png");
        int code = Native.renderFrame(contentDir.getAbsolutePath(), png.getAbsolutePath(),
                1, 480, 270);
        report.append("кадр: ").append(Native.describe(code));
        if (code == 0) {
            report.append(", ").append(png.length()).append(" байт");
        }
        report.append('\n');

        int[] flags = new int[2];
        if (Native.flags(flags) == 0) {
            report.append("флаги: пауза=").append(flags[0])
                  .append(" ввод закрыт=").append(flags[1]).append('\n');
        }

        Log.i(TAG, report.toString());
        show(report.toString());
    }

    /**
     * Окно ушло из виду. Две вещи, и они не связаны:
     *  - сим ставится на паузу (в фоне бой не крутится);
     *  - ввод закрывается и зажатый стик сбрасывается, иначе на возврате
     *    герой идёт сам без пальца.
     */
    @Override
    protected void onPause() {
        super.onPause();
        Native.setPaused(true);
        Native.focus(false);
    }

    /** Окно вернулось: ввод открыт, сим идёт. Направление за нас не восстанавливается. */
    @Override
    protected void onResume() {
        super.onResume();
        Native.focus(true);
        Native.setPaused(false);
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
            try (InputStream in = getAssets().open("content/" + name);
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

    private void show(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(18f);
        view.setPadding(48, 96, 48, 48);
        setContentView(view);
    }
}
