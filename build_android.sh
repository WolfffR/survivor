#!/usr/bin/env bash
# Сборка libsurvivor.so под Android (arm64). Проверяет результат, а не только код возврата.
set -euo pipefail

NDK=${ANDROID_NDK_HOME:-/opt/android-ndk/android-ndk-r27c}
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
API=28
TARGET=aarch64-linux-android
PROJ=$(cd "$(dirname "$0")" && pwd)

[ -d "$NDK" ] || { echo "нет NDK в $NDK" >&2; exit 2; }
[ -x "$TOOLCHAIN/aarch64-linux-android${API}-clang" ] || { echo "нет clang для API $API" >&2; exit 2; }

export PATH="$HOME/.cargo/bin:$PATH"
export AR="$TOOLCHAIN/llvm-ar"
export CC_aarch64_linux_android="$TOOLCHAIN/aarch64-linux-android${API}-clang"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"

cd "$PROJ"
cargo build --release --target "$TARGET" --lib

# x86_64 нужна эмулятору и проверке JNI-символов на хосте. Раньше она
# собиралась отдельно и отставала от arm64: тест по символам проверял
# УСТАРЕВШУЮ библиотеку и падал на новых методах.
TARGET_X64=x86_64-linux-android
export CC_x86_64_linux_android="$TOOLCHAIN/x86_64-linux-android${API}-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$CC_x86_64_linux_android"
cargo build --release --target "$TARGET_X64" --lib

SO="target/$TARGET/release/libsurvivor.so"
[ -f "$SO" ] || { echo "сборка не дала $SO" >&2; exit 3; }

# Проверяем, что это действительно arm64 под Android, а не хостовый ELF.
if ! file "$SO" | grep -q 'ARM aarch64'; then
    echo "не arm64: $(file "$SO")" >&2
    exit 4
fi

# Экспорт C-ABI: без него .so бесполезна для приложения.
#
# Список символов снимается ОДИН раз в файл, а не проверяется через
# `llvm-readelf | grep -q`: grep -q выходит на первом совпадении и закрывает
# трубу, readelf получает SIGPIPE, и `pipefail` валит весь конвейер — проверка
# падала на живой библиотеке с «не экспортируется survivor_enemy_count».
# Чем больше .so, тем вероятнее: дефект проверки, а не сборки.
DYN=$(mktemp)
"$TOOLCHAIN/llvm-readelf" --dyn-syms "$SO" > "$DYN"
for sym in survivor_version survivor_render_frame survivor_enemy_count survivor_draw_rgb565 survivor_rgb565_len; do
    if ! grep -q "\b$sym\$" "$DYN"; then
        rm -f "$DYN"
        echo "не экспортируется $sym" >&2
        exit 5
    fi
done
rm -f "$DYN"

# Проверка совместимости с minSdk: каждый undefined-символ обязан быть
# в stub-библиотеках этой API. Иначе краш на устройстве при загрузке .so —
# getrandom так и вылез: есть только с API 28.
STUB="$NDK/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/aarch64-linux-android/$API"
if [ -d "$STUB" ]; then
    "$TOOLCHAIN/llvm-readelf" --dyn-syms "$SO" | awk '$7=="UND" {print $8}' | sed 's/@.*//' | sort -u > /tmp/so_undef.$$
    for lib in "$STUB"/libc.so "$STUB"/libdl.so "$STUB"/libm.so; do
        [ -f "$lib" ] || continue
        "$TOOLCHAIN/llvm-readelf" --dyn-syms "$lib" | awk '{print $8}' | sed 's/@.*//' | sort -u
    done | sort -u > /tmp/stub_syms.$$
    MISSING=$(comm -23 /tmp/so_undef.$$ /tmp/stub_syms.$$)
    rm -f /tmp/so_undef.$$ /tmp/stub_syms.$$
    if [ -n "$MISSING" ]; then
        echo "символы отсутствуют в libc/libdl API $API — краш на устройстве:" >&2
        echo "$MISSING" >&2
        exit 6
    fi
    echo "символы: все разрешаются в API $API"
fi

# JNI: каждый `native`-метод Native.java обязан иметь символ Java_<класс>_<метод>.
# Без этой проверки .so экспортировала только C-ABI: APK собиралась и
# подписывалась, а первый же вызов на телефоне падал UnsatisfiedLinkError.
JAVA_SRC="$PROJ/android/app/src/main/java/com/wolf/survivor/Native.java"
[ -f "$JAVA_SRC" ] || { echo "нет $JAVA_SRC" >&2; exit 7; }
SYMS=$(mktemp)
"$TOOLCHAIN/llvm-readelf" --dyn-syms "$SO" | awk 'NF>7 {print $8}' | sed 's/@.*//' | sort -u > "$SYMS"
MISSING=""
for m in $(grep -aoE 'native[[:space:]]+[^ (]+[[:space:]]+[A-Za-z0-9_]+[[:space:]]*\(' "$JAVA_SRC" \
           | sed -E 's/.*[[:space:]]([A-Za-z0-9_]+)[[:space:]]*\($/\1/'); do
    grep -qx "Java_com_wolf_survivor_Native_$m" "$SYMS" || MISSING="$MISSING $m"
done
NATIVE_COUNT=$(grep -c 'native' "$JAVA_SRC" || true)
# grep -c без совпадений выходит с 1, а `set -e` на этом убил бы скрипт
# молча — поэтому || true: ноль символов это ответ «нет JNI», а не ошибка grep.
EXPORTED=$(grep -c 'Java_com_wolf_survivor_Native_' "$SYMS" || true)
if [ -n "$MISSING" ]; then
    echo "JNI: в .so нет символов для native-методов:$MISSING (экспортировано: $EXPORTED)" >&2
    echo "приложение упадёт UnsatisfiedLinkError на первом вызове" >&2
    exit 8
fi
echo "JNI: $EXPORTED символов из $NATIVE_COUNT строк с native — все на месте"

echo "ok: $SO ($(du -h "$SO" | cut -f1)) $(file "$SO" | cut -d, -f2-4)"
