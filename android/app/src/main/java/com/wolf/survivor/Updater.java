package com.wolf.survivor;

import android.app.Activity;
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
 * Обновление из GitHub Releases — БЕЗ диалогов.
 *
 * Прошлая версия падала при нажатии кнопки: AlertDialog строился, когда
 * активность уже не была главной, и ронял приложение. Здесь диалогов нет:
 * весь ход и результат идут строкой на экране игры и в лог. Единственное
 * системное окно — установщик, его показывает сама ОС.
 *
 * Чего НЕ делает и не может: не ставит APK молча. Android требует
 * подтверждения установки — защита ОС, без root не обойти.
 */
final class Updater {

    private static final String TAG = "Survivor";
    /**
     * Стабильная ссылка на последний релиз. Отдаёт 302, и в заголовке
     * `Location` лежит тег версии (`…/download/v0.83/survivor.apk`).
     * Значит версию можно узнать, НЕ обращаясь к api.github.com.
     */
    private static final String LATEST_URL =
            "https://github.com/WolfffR/survivor/releases/latest/download/survivor.apk";
    /**
     * Запасной путь через API.
     *
     * НЕ основной: `api.github.com` даёт 60 запросов в час на IP, а мобильный
     * оператор держит абонентов за CGNAT — общий адрес на тысячи устройств.
     * Лимит выжирается мгновенно, и приходит 403 «API rate limit exceeded».
     * Именно это и видел владелец при нажатии кнопки обновления.
     */
    private static final String API =
            "https://api.github.com/repos/WolfffR/survivor/releases/latest";

    private final Activity activity;
    final Handler main = new Handler(Looper.getMainLooper());
    private volatile File pendingApk;
    private volatile boolean busy;

    Updater(Activity activity) {
        this.activity = activity;
    }

    /** Нужен задачам, чтобы узнать версию установленного APK. */
    Activity activity() {
        return activity;
    }

    /** Так экран игры узнаёт, что показать. */
    interface Status {
        void onStatus(String text);
    }

    private volatile Status status;

    void setStatusSink(Status s) {
        this.status = s;
    }

    void say(String text) {
        Log.i(TAG, "update: " + text);
        Status s = status;
        if (s != null) s.onStatus(text);
    }

    void setBusyDone() {
        busy = false;
    }

    /** Одно нажатие: проверить, скачать, открыть установщик. */
    void checkAndInstall() {
        if (busy) {
            say("уже обновляюсь…");
            return;
        }
        busy = true;
        Thread t = new Thread(new CheckTask(this), "survivor-update");
        t.setDaemon(true);
        t.start();
    }

    /** Вызывается из onResume: пользователь мог вернуться из настроек. */
    void retryPendingInstall() {
        File apk = pendingApk;
        if (apk == null) return;
        // Пользователь вернулся из настроек — пробуем снова без условий.
        pendingApk = null;
        launchInstaller(apk);
    }

    /**
     * Запуск установщика из ЛЮБОГО потока: перекидывает на главный.
     * Внутри уже идёт launchInstaller — раньше этот метод звал сам себя
     * через InstallTask и зацикливался, из-за чего кнопка работала через раз.
     */
    void install(File apk) {
        if (apk == null || !apk.exists() || apk.length() < 100_000) {
            say("скачать не удалось");
            busy = false;
            return;
        }
        // Не проверять canRequestPackageInstalls заранее: false значит лишь
        // «источник не разрешён», и система сама предложит это разрешить.
        main.post(new InstallTask(this, apk));
    }

    /** Уже на главном потоке: открыть установщик. */
    void openInstallerNow(File apk) {
        if (apk == null || !apk.exists() || apk.length() < 100_000) {
            say("скачать не удалось");
            busy = false;
            return;
        }
        launchInstaller(apk);
    }

    void openInstallSettings() {
        try {
            Intent i = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + activity.getPackageName()));
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            activity.startActivity(i);
        } catch (Throwable e) {
            say("открой: Настройки → Установка неизвестных приложений");
        }
    }

    private void launchInstaller(File apk) {
        // content:// через свой ApkProvider: file:// на Android 7+
        // бросает FileUriExposedException.
        Uri uri = Uri.parse("content://" + activity.getPackageName()
                + ".updates/" + apk.getName());
        Intent i = new Intent(Intent.ACTION_VIEW);
        i.setDataAndType(uri, "application/vnd.android.package-archive");
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);

        // Опус: canRequestPackageInstalls() == false означает «источник не
        // разрешён», а НЕ «экран установщика не откроется». Поэтому сначала
        // пробуем открыть: система сама покажет свой экран и предложит
        // разрешение. Решать за неё — терять установку на ровном месте.
        if (i.resolveActivity(activity.getPackageManager()) == null) {
            say("нет установщика APK на устройстве");
            busy = false;
            return;
        }
        try {
            activity.startActivity(i);
            say("открыл установщик");
            pendingApk = apk;   // вернулись из настроек — попробуем ещё раз
        } catch (Throwable e) {
            Log.e(TAG, "installer failed", e);
            // Вот теперь причина настоящая: пробуем через настройки.
            say("нет разрешения — открываю настройки");
            pendingApk = apk;
            openInstallSettings();
        }
        busy = false;
    }

    // --- сеть ---

    /**
     * Узнать последний релиз БЕЗ api.github.com.
     *
     * Почему не через API: `api.github.com` даёт 60 запросов в час на IP.
     * Мобильный оператор держит абонентов за CGNAT — один адрес на тысячи
     * устройств, — лимит выжирается мгновенно, и приходит 403 «API rate limit
     * exceeded». Владелец видел именно это.
     *
     * GitHub отдаёт по стабильной ссылке 302, и в `Location` стоит
     * `…/releases/download/v0.83/survivor.apk`. Версия читается из тега в этом
     * заголовке, а сам адрес оттуда же — то есть хватает ОДНОГО запроса,
     * который всё равно нужен для скачивания. Лимита на такие запросы нет.
     *
     * @return последний релиз с версией и прямой ссылкой на файл
     * @throws Exception если ни редирект, ни запасной путь не дали версию
     */
    Release fetchLatest() throws Exception {
        try {
            String tag = tagFromRedirect(LATEST_URL);
            if (tag != null) {
                int ver = parseVersion(tag);
                if (ver > 0) {
                    // Адрес берём из того же редиректа: он и есть прямая ссылка
                    // на файл этой версии, без второго обращения к сети.
                    String direct = resolvedUrl;
                    if (direct != null) {
                        return new Release(ver, direct);
                    }
                    return new Release(ver, LATEST_URL);
                }
            }
        } catch (Throwable ignored) {
            // Сеть не дала редирект — пробуем запасной путь ниже.
        }
        return fetchLatestViaApi();
    }

    /** Прямой адрес файла, полученный из последнего редиректа. */
    private volatile String resolvedUrl;

    /**
     * Заголовок Location после редиректа стабильной ссылки.
     * Возвращает тег (`v0.83`) или null, если редиректа не было.
     */
    private String tagFromRedirect(String url) throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setConnectTimeout(8000);
        c.setReadTimeout(8000);
        // Редирект НЕ идём: нужен именно заголовок, а не файл на 1.1 МБ.
        c.setInstanceFollowRedirects(false);
        c.setRequestMethod("GET");
        c.setRequestProperty("User-Agent", "survivor-android");
        try {
            int rc = c.getResponseCode();
            if (rc >= 300 && rc < 400) {
                String loc = c.getHeaderField("Location");
                if (loc != null) {
                    resolvedUrl = loc;
                    // Тег — предпоследний сегмент пути: .../download/v0.83/file.apk
                    String[] parts = loc.split("/");
                    for (int i = parts.length - 1; i >= 0; i--) {
                        if (parts[i].startsWith("v") && parseVersion(parts[i]) > 0) {
                            return parts[i];
                        }
                    }
                }
            }
        } finally {
            c.disconnect();
        }
        return null;
    }

    /** Запасной путь: официальный API. Работает, пока не выбран лимит пула. */
    private Release fetchLatestViaApi() throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(API).openConnection();
        c.setConnectTimeout(8000);
        c.setReadTimeout(8000);
        c.setRequestProperty("Accept", "application/vnd.github+json");
        c.setRequestProperty("User-Agent", "survivor-android");
        try {
            int rc = c.getResponseCode();
            if (rc == 403 || rc == 429) {
                // Отдельный текст: иначе «github http 403» ничего не объясняет
                // и выглядит как поломка приложения, а не как лимит адреса.
                throw new Exception("лимит GitHub на этот адрес — попробуй позже");
            }
            if (rc != 200) throw new Exception("github http " + rc);
            String body = readAll(c.getInputStream());
            JSONObject o = new JSONObject(body);
            int ver = parseVersion(o.optString("tag_name", ""));
            String url = null;
            org.json.JSONArray assets = o.optJSONArray("assets");
            if (assets != null) {
                for (int i = 0; i < assets.length(); i++) {
                    JSONObject a = assets.getJSONObject(i);
                    if ("survivor.apk".equals(a.optString("name", ""))) {
                        url = a.optString("browser_download_url", null);
                        break;
                    }
                }
            }
            if (url == null) throw new Exception("в релизе нет survivor.apk");
            if (ver <= 0) throw new Exception("непонятный тег релиза");
            return new Release(ver, url);
        } finally {
            c.disconnect();
        }
    }

    /** "v0.64" -> 64. Не смог — 0. */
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
        c.setRequestProperty("User-Agent", "survivor-android");
        try {
            int rc = c.getResponseCode();
            if (rc != 200) throw new Exception("download http " + rc);
            File out = new File(activity.getCacheDir(), "update.apk");
            InputStream in = c.getInputStream();
            FileOutputStream os = new FileOutputStream(out);
            try {
                byte[] buf = new byte[16384];
                int n;
                long total = 0;
                while ((n = in.read(buf)) > 0) {
                    os.write(buf, 0, n);
                    total += n;
                }
                if (total < 100_000) throw new Exception("файл слишком мал: " + total);
            } finally {
                try { in.close(); } catch (Throwable ignored) {}
                try { os.close(); } catch (Throwable ignored) {}
            }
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
