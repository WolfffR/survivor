package com.wolf.survivor;

import java.io.File;
import java.io.FileOutputStream;
import java.io.PrintWriter;
import java.io.StringWriter;

/**
 * Запись отчёта о падении в файл.
 *
 * Отдельный класс, а не внутренний в MainActivity: d8 в этой версии сборки
 * падает с внутренней ошибкой на анонимных классах (NullPointerException
 * в R8 при обработке MainActivity$1.class). Отдельный файл обходит баг
 * и заодно держит разбор падений подальше от активности.
 */
final class CrashLog {
    static final String FILE_NAME = "survivor-crash.txt";

    private CrashLog() {}

    /** Куда писать: внешний каталог приложения доступен по кабелю. */
    static File file(java.io.File externalDir, java.io.File internalDir) {
        if (externalDir != null) {
            return new File(externalDir, FILE_NAME);
        }
        return new File(internalDir, FILE_NAME);
    }

    static void write(File f, String text) {
        try {
            File parent = f.getParentFile();
            if (parent != null && !parent.exists()) parent.mkdirs();
            FileOutputStream os = new FileOutputStream(f, false);
            try {
                os.write(text.getBytes("UTF-8"));
            } finally {
                os.close();
            }
        } catch (Throwable ignored) {
            // писать некуда — остаётся logcat и экран
        }
    }

    static String stack(Throwable e) {
        if (e == null) return "(нет исключения)\n";
        StringWriter sw = new StringWriter();
        e.printStackTrace(new PrintWriter(sw));
        return sw.toString();
    }
}
