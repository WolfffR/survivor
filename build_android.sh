#!/usr/bin/env bash
# Сборка libsurvivor.so под Android (arm64). Проверяет результат, а не только код возврата.
set -euo pipefail

NDK=${ANDROID_NDK_HOME:-/opt/android-ndk/android-ndk-r27c}
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
API=28
TARGET=aarch64-linux-android
PROJ=/root/projects/survivor

[ -d "$NDK" ] || { echo "нет NDK в $NDK" >&2; exit 2; }
[ -x "$TOOLCHAIN/aarch64-linux-android${API}-clang" ] || { echo "нет clang для API $API" >&2; exit 2; }

export PATH="/root/.cargo/bin:$PATH"
export AR="$TOOLCHAIN/llvm-ar"
export CC_aarch64_linux_android="$TOOLCHAIN/aarch64-linux-android${API}-clang"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"

cd "$PROJ"
cargo build --release --target "$TARGET" --lib

SO="target/$TARGET/release/libsurvivor.so"
[ -f "$SO" ] || { echo "сборка не дала $SO" >&2; exit 3; }

# Проверяем, что это действительно arm64 под Android, а не хостовый ELF.
if ! file "$SO" | grep -q 'ARM aarch64'; then
    echo "не arm64: $(file "$SO")" >&2
    exit 4
fi

# Экспорт C-ABI: без него .so бесполезна для приложения.
for sym in survivor_version survivor_render_frame survivor_enemy_count; do
    if ! "$TOOLCHAIN/llvm-readelf" --dyn-syms "$SO" | grep -q "$sym"; then
        echo "не экспортируется $sym" >&2
        exit 5
    fi
done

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

echo "ok: $SO ($(du -h "$SO" | cut -f1)) $(file "$SO" | cut -d, -f2-4)"
