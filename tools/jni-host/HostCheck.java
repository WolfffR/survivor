import com.wolf.survivor.Native;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;

/**
 * Проверка JNI-моста в живой JVM на хосте, тем же Native.java, что уедет в APK.
 * Не Android: Activity и assets недоступны, поэтому контент берём из каталога
 * проекта. Всё остальное — настоящий JNI.
 */
public class HostCheck {
    static int failed = 0;

    static void check(String what, boolean ok) {
        System.out.println((ok ? "ok   " : "FAIL ") + what);
        if (!ok) failed++;
    }

    public static void main(String[] args) throws Exception {
        String content = args[0];

        int v = Native.version();
        check("version() > 0 -> " + v, v > 0);

        int n = Native.enemyCount(content);
        check("enemyCount() считает врагов: " + n, n >= 0);

        int open = Native.open(content);
        check("open() вернул 0", open == 0);

        int[] st = new int[7];
        check("state() вернул 0", Native.state(st) == 0);
        check("state[0] = номер тика 0, получили " + st[0], st[0] == 0);
        check("state[1] = hp героя > 0, получили " + st[1], st[1] > 0);

        check("setMove(1,0) -> 0", Native.setMove(1, 0) == 0);
        check("runTo(5) -> 0", Native.runTo(5) == 0);
        Native.state(st);
        check("герой сдвинулся по x на " + st[2], st[2] > 0);
        check("state[0] = 5, получили " + st[0], st[0] == 5);

        check("setMove(2,0) отвергнут кодом 10", Native.setMove(2, 0) == 10);

        // Пауза: тик не идёт, флаг виден через flags().
        check("setPaused(true) -> 0", Native.setPaused(true) == 0);
        int[] fl = new int[2];
        check("flags() вернул 0", Native.flags(fl) == 0);
        check("flags[0] = пауза 1, получили " + fl[0], fl[0] == 1);
        int before;
        Native.state(st);
        before = st[0];
        Native.runTo(50);
        Native.state(st);
        check("на паузе тик не сдвинулся: было " + before + ", стало " + st[0], st[0] == before);
        check("пауза не закрыла ввод: setMove -> 0", Native.setMove(0, 1) == 0);
        check("setPaused(false) -> 0", Native.setPaused(false) == 0);

        // Блок ввода: свой код 14, бой при этом идёт.
        check("setInputBlocked(true) -> 0", Native.setInputBlocked(true) == 0);
        check("ввод закрыт -> 14, получили " + Native.setMove(1, 0), Native.setMove(1, 0) == 14);
        Native.state(st);
        before = st[0];
        Native.runTo(before + 2);
        Native.state(st);
        check("бой при закрытом вводе шёл: тик " + before + " -> " + st[0], st[0] == before + 2);

        // Фокус: потеря закрывает ввод и не роняет бой.
        check("setInputBlocked(false) -> 0", Native.setInputBlocked(false) == 0);
        check("focus(false) -> 0", Native.focus(false) == 0);
        check("после потери фокуса ввод закрыт", Native.setMove(1, 0) == 14);
        check("focus(true) -> 0", Native.focus(true) == 0);
        check("после возврата фокуса ввод открыт", Native.setMove(1, 0) == 0);

        // Выбор улучшения: убиваем врагов и доводим до зачистки.
        Native.setMove(0, 0);
        check("killAll() -> 0", Native.killAll() == 0);
        Native.runTo(before + 6);
        Native.state(st);
        byte[] buf = new byte[256];
        int len = Native.choiceOptions(buf, ',');
        check("choiceOptions вернул длину > 0: " + len, len > 0);
        String opts = new String(buf, 0, Math.max(len, 0), "UTF-8");
        check("в предложении есть ключ: " + opts, opts.contains(":"));

        // Прогресс героя: опыт и уровень через JNI, а не только hp.
        int[] pr = new int[3];
        check("progress() вернул 0", Native.progress(pr) == 0);
        check("уровень не отрицательный: " + pr[0], pr[0] >= 0);
        check("прогресс отвергает короткий массив: 2", Native.progress(new int[2]) == 2);

        // Рендер в кадр с копией — проверяем, что буфер реально заполнен.
        int w = 96, h = 64;
        byte[] rgb = new byte[w * h * 3];
        int code = Native.renderRgb(rgb, st[0], w, h);
        check("renderRgb -> 0, получили " + code, code == 0);
        boolean nonEmpty = false;
        for (byte b : rgb) if (b != 0) { nonEmpty = true; break; }
        check("кадр не пустой", nonEmpty);

        int[] lenOut = new int[1];
        long ptr = Native.framePtr(lenOut);
        check("framePtr дал адрес и длину " + lenOut[0], ptr != 0 && lenOut[0] == rgb.length);

        // Кадр в буфер окна RGB565: шаг строки больше ширины, хвост не трогается.
        int sw = 40, sh = 24, stride = 44;
        int need565 = Native.rgb565Len(sw, sh, stride);
        check("rgb565Len = (h-1)*stride+w: " + need565, need565 == (sh - 1) * stride + sw);
        short[] pix = new short[need565];
        java.util.Arrays.fill(pix, (short) 0x7BDE);
        int c565 = Native.drawRgb565(pix, st[0], sw, sh, stride);
        check("drawRgb565 -> 0, получили " + c565, c565 == 0);
        boolean painted = false;
        for (int i = 0; i < need565; i++) if (pix[i] != (short) 0x7BDE) { painted = true; break; }
        check("буфер окна заполнен кадром", painted);
        check("drawRgb565 отвергает stride < width: 15",
              Native.drawRgb565(pix, st[0], sw, sh, sw - 1) == 15);
        short[] tiny = new short[8];
        check("drawRgb565 на малом буфере -> 12",
              Native.drawRgb565(tiny, st[0], sw, sh, stride) == 12);

        // PNG-путь: файл действительно появляется.
        File png = File.createTempFile("survivor-jni", ".png");
        int rc = Native.renderFrame(content, png.getAbsolutePath(), 2, 80, 48);
        check("renderFrame -> 0, получили " + rc, rc == 0);
        check("PNG создан и не пуст: " + png.length() + " байт", png.length() > 0);

        // Часы кадра: тик по сумме времени, а не по числу кадров.
        Native.reset();
        check("reset() -> боя нет, часы не заведены: clockAdvance -> 19",
              Native.clockAdvance(16, new int[1]) == 19);
        check("open() снова -> 0", Native.open(content) == 0);
        int[] tickOut = new int[1];
        check("clockAdvance(16) -> 0", Native.clockAdvance(16, tickOut) == 0);
        check("частота тиков из контента > 0: " + Native.clock(new int[3]),
              Native.clock(new int[3]) == 0);
        int[] clockInfo = new int[3];
        Native.clock(clockInfo);
        check("clock() отдаёт частоту 60 по умолчанию: " + clockInfo[2], clockInfo[2] == 60);
        // Свежий бой: проверка темпа не должна наследовать 16 мс выше.
        Native.reset();
        check("open() перед замером темпа -> 0", Native.open(content) == 0);
        int t30 = 0;
        for (int i = 0; i < 30; i++) { Native.clockAdvance(33, tickOut); t30 = tickOut[0]; }
        // 30 кадров по 33 мс = 990 мс, это 59 тиков при 60 Гц.
        check("30 кадров по 33 мс -> тик 59, получили " + t30, t30 == 59);
        int t60 = 0;
        for (int i = 0; i < 60; i++) { Native.clockAdvance(16, tickOut); t60 = tickOut[0]; }
        // +960 мс к 990 = 1950 мс, это 117 тиков: FPS не удваивает скорость.
        check("итого 1950 мс -> тик 117 при любом темпе кадров, получили " + t60, t60 == 117);
        check("clockAdvance отвергает короткий массив: 2",
              Native.clockAdvance(16, new int[0]) == 2);


        // Выбор класса перед забегом: меню из контента, открытие выбранным
        // классом, отказ на чужой ключ. Это новый контракт, и он проверяется
        // на границе JNI, а не только через Rust-обёртки.
        byte[] menu = new byte[128];
        int mlen = Native.classOptions(content, menu, ',');
        String list = new String(menu, 0, Math.max(mlen, 0), "UTF-8");
        check("classOptions() даёт меню из контента: " + list,
              list.equals("core:glass,core:tank"));
        check("classOptions() с пустым массивом отдаёт длину: " + mlen,
              Native.classOptions(content, new byte[0], ',') == mlen);

        Native.reset();
        check("openWithClass(glass) -> 0", Native.openWithClass(content, "core:glass") == 0);
        byte[] cur = new byte[64];
        int clen = Native.currentClass(cur);
        check("currentClass() = core:glass, получили " + new String(cur, 0, Math.max(clen, 0), "UTF-8"),
              new String(cur, 0, Math.max(clen, 0), "UTF-8").equals("core:glass"));
        Native.state(st);
        check("hp выбранного класса 55, а не 240 из контента: " + st[1], st[1] == 55);
        Native.reset();
        check("openWithClass(ghost) отвергнут кодом 5",
              Native.openWithClass(content, "core:ghost") == 5);
        Native.reset();
        check("open() без класса играет объявленный tank",
              Native.open(content) == 0 && Native.currentClass(cur) > 0
              && new String(cur, 0, Native.currentClass(cur), "UTF-8").equals("core:tank"));

        // Сейв и загрузка: путь, которым приложение сохраняет забег.
        File save = File.createTempFile("survivor-run", ".save");
        int cs = Native.save(save.getAbsolutePath(), content);
        check("save -> 0, получили " + cs, cs == 0);
        check("файл сейва не пуст: " + save.length() + " байт", save.length() > 0);

        Native.reset();
        check("после reset() state() -> 9 (боя нет)", Native.state(st) == 9);
        int cl = Native.load(save.getAbsolutePath(), content);
        check("load -> 0, получили " + cl, cl == 0);
        check("после load() бой снова есть: " + Native.state(st), Native.state(st) == 0);
        check("чужой каталог контента -> 4",
              Native.load(save.getAbsolutePath(), content + "-нет-такого") == 4);
        check("запись сейва в несуществующий каталог -> 16",
              Native.save("/нет/каталога/run.save", content) == 16);
        check("загрузка несуществующего сейва -> 16",
              Native.load("/нет/каталога/run.save", content) == 16);

        System.out.println(failed == 0 ? "\nВСЁ ЗЕЛЁНОЕ" : "\nПРОВАЛОВ: " + failed);
        System.exit(failed == 0 ? 0 : 1);
    }
}
