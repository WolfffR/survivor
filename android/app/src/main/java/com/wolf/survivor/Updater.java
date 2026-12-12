package com.wolf.survivor;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.DialogInterface;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.util.Log;

import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/**
 * Обновление из GitHub Releases.
 *
 * Что делает: спрашивает последний релиз, сравнивает versionCode, качает APK
 * и отдаёт его системному установщику.
 *
 * Чего НЕ делает и не может: не ставит APK молча. Android требует, чтобы
 * пользователь подтвердил установку в системном диалоге — это не наша
 * прихоть, это защита ОС (установка без согласия возможна только с root).
 * Поэтому путь такой: одно нажатие в игре -> диалог «Обновить?» -> системный
 * «Установить» -> «Открыть». Три нажатия вместо «скачай файл, найди в
 * загрузках, открой».
 *
 * Почему класс отдельный и без анонимных классов: d8 в этой сборке падает
 * на анонимных внутренних классах, лямбды не компилируются без desugaring.
 */
final class Updater {

    private static final String TAG = "Survivor";
    private static final String API =
            "https://api.github.com/repos/WolfffR/survivor/releases/latest";

    private final Activity activity;
    final Handler main = new Handler(Looper.getMainLooper());
    final Activity activityRef;


    Updater(Activity activity) {
        this.activity = activity;
        this.activityRef = activity;
    }

    /** Проверить обновление в фоне и, если есть, предложить. */
    void checkInBackground(final boolean manual) {
        Thread t = new Thread(new CheckTask(this, manual), "survivor-update-check");
        t.setDaemon(true);
        t.start();
    }

    /** Предложить установку. */
    void offer(Release r, int current) {
        AlertDialog.Builder b = new AlertDialog.Builder(activity);
        b.setTitle("Есть обновление");
        b.setMessage("Установлено: " + current + "\nНовое: " + r.versionCode
                + "\n\nAPK скачается и откроется системный установщик.");
        b.setPositiveButton("Обновить", new StartDownload(this, r));
        b.setNegativeButton("Позже", (DialogInterface.OnClickListener) null);
        b.show();
    }

    /** Скачать APK и отдать установщику. */
    void downloadAndInstall(final Release r) {
        toast("Скачиваю " + r.versionCode + "…");
        Thread t = new Thread(new DownloadTask(this, r), "survivor-update-download");
        t.setDaemon(true);
        t.start();
    }

    /** Открыть системный установщик для скачанного файла. */
    void install(File apk) {
        if (apk == null || !apk.exists() || apk.length() == 0) {
            toast("Скачать не удалось");
            return;
        }
        // Android 8+: нужно разрешение «установка из неизвестных источников»
        // именно для нашего приложения. Без него установщик не откроется.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                && !activity.getPackageManager().canRequestPackageInstalls()) {
            askInstallPermission();
            pendingApk = apk;
            return;
        }
        launchInstaller(apk);
    }

    private File pendingApk;

    private void askInstallPermission() {
        AlertDialog.Builder b = new AlertDialog.Builder(activity);
        b.setTitle("Разрешить установку");
        b.setMessage("Android требует разрешить этому приложению ставить обновления. "
                + "Откроются настройки: включи «Разрешить из этого источника» и вернись.");
        b.setPositiveButton("Открыть настройки", new OpenSettingsTask(this));
        b.setNegativeButton("Отмена", (DialogInterface.OnClickListener) null);
        b.show();
    }

    void openInstallSettings() {
        try {
            Intent i = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + activity.getPackageName()));
            activity.startActivity(i);
        } catch (Throwable e) {
            toast("Открой настройки вручную: Безопасность → Установка неизвестных приложений");
        }
    }

    /** Вызывается из onResume: пользователь мог вернуться из настроек. */
    void retryPendingInstall() {
        if (pendingApk == null) return;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                && !activity.getPackageManager().canRequestPackageInstalls()) {
            return; // ещё не разрешил
        }
        File apk = pendingApk;
        pendingApk = null;
        launchInstaller(apk);
    }

    private void launchInstaller(File apk) {
        try {
            // content:// через свой ApkProvider: file:// на Android 7+
            // бросает FileUriExposedException.
            Uri uri = Uri.parse("content://" + activity.getPackageName()
                    + ".updates/" + apk.getName());
            Intent i = new Intent(Intent.ACTION_VIEW);
            i.setDataAndType(uri, "application/vnd.android.package-archive");
            i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            activity.startActivity(i);
        } catch (Throwable e) {
            Log.e(TAG, "installer failed", e);
            toast("Не смог открыть установщик");
        }
    }

    // --- сеть ---

    Release fetchLatest() throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(API).openConnection();
        c.setConnectTimeout(8000);
        c.setReadTimeout(8000);
        c.setRequestProperty("Accept", "application/vnd.github+json");
        c.setRequestProperty("User-Agent", "survivor-android");
        try {
            if (c.getResponseCode() != 200) return null;
            String body = readAll(c.getInputStream());
            JSONObject o = new JSONObject(body);
            int code = parseVersion(String.valueOf(o.optString("tag_name", "")));
            String url = null;
            org.json.JSONArray assets = o.optJSONArray("assets");
            if (assets != null) {
                for (int i = 0; i < assets.length(); i++) {
                    JSONObject a = assets.getJSONObject(i);
                    String name = a.optString("name", "");
                    if (name.equals("survivor.apk")) {
                        url = a.optString("browser_download_url", null);
                        break;
                    }
                }
            }
            if (url == null || code <= 0) return null;
            return new Release(code, url);
        } finally {
            c.disconnect();
        }
    }

    /** "v0.63" -> 63. Не смог — 0. */
    static int parseVersion(String tag) {
        try {
            int dot = tag.lastIndexOf('.');
            if (dot < 0) return 0;
            return Integer.parseInt(tag.substring(dot + 1).trim());
        } catch (Throwable e) {
            return 0;
        }
    }

    File download(String url) throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setConnectTimeout(10000);
        c.setReadTimeout(30000);
        c.setInstanceFollowRedirects(true);
        try {
            if (c.getResponseCode() != 200) throw new Exception("http " + c.getResponseCode());
            File out = new File(activity.getCacheDir(), "update.apk");
            InputStream in = c.getInputStream();
            FileOutputStream os = new FileOutputStream(out);
            try {
                byte[] buf = new byte[16384];
                int n;
                while ((n = in.read(buf)) > 0) {
                    os.write(buf, 0, n);
                }
            } finally {
                try { in.close(); } catch (Throwable ignored) {}
                try { os.close(); } catch (Throwable ignored) {}
            }
            if (out.length() < 100_000) throw new Exception("файл подозрительно мал");
            return out;
        } finally {
            c.disconnect();
        }
    }

    private static String readAll(InputStream in) throws Exception {
        java.io.ByteArrayOutputStream b = new java.io.ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        int n;
        try {
            while ((n = in.read(buf)) > 0) b.write(buf, 0, n);
        } finally {
            try { in.close(); } catch (Throwable ignored) {}
        }
        return new String(b.toByteArray(), "UTF-8");
    }

    void toast(final String text) {
        main.post(new ToastTask(activity, text));
    }

    /** Что нашли на GitHub. */
    static final class Release {
        final int versionCode;
        final String apkUrl;
        Release(int versionCode, String apkUrl) {
            this.versionCode = versionCode;
            this.apkUrl = apkUrl;
        }
    }
}
