package com.wolf.survivor;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileNotFoundException;

/**
 * Отдаёт скачанный APK установщику через content://.
 *
 * Зачем свой, а не androidx.core.FileProvider: androidx в этой сборке нет
 * (собираем без gradle и без зависимостей), а тащить целую библиотеку ради
 * одного провайдера — лишние сотни килобайт и риск несовместимости.
 *
 * Почему content://, а не file://: с Android 7 передача file:// в чужое
 * приложение бросает FileUriExposedException — установщик не открылся бы.
 */
public final class ApkProvider extends ContentProvider {

    /** Права не проверяем: провайдер не exported, доступ только по grant. */
    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        File f = resolve(uri);
        return ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection,
                        String[] selectionArgs, String sortOrder) {
        File f;
        try {
            f = resolve(uri);
        } catch (FileNotFoundException e) {
            return null;
        }
        // Установщику нужно имя и размер: без них он ругается на битый пакет.
        String[] cols = projection != null ? projection
                : new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        MatrixCursor c = new MatrixCursor(cols, 1);
        Object[] row = new Object[cols.length];
        for (int i = 0; i < cols.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(cols[i])) {
                row[i] = f.getName();
            } else if (OpenableColumns.SIZE.equals(cols[i])) {
                row[i] = f.length();
            } else {
                row[i] = null;
            }
        }
        c.addRow(row);
        return c;
    }

    @Override
    public String getType(Uri uri) {
        return "application/vnd.android.package-archive";
    }

    /** Только файлы из cache/ этого приложения: имя берём из последнего сегмента. */
    private File resolve(Uri uri) throws FileNotFoundException {
        String name = uri.getLastPathSegment();
        if (name == null || name.contains("..") || name.contains("/")) {
            throw new FileNotFoundException("плохое имя: " + name);
        }
        File base = getContext().getCacheDir();
        File f = new File(base, name);
        if (!f.exists()) {
            throw new FileNotFoundException(f.getAbsolutePath());
        }
        return f;
    }

    // --- запись не поддерживается: только чтение APK ---

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException("только чтение");
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("только чтение");
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("только чтение");
    }
}
