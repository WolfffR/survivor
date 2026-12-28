#!/usr/bin/env bash
# Сборка debug-APK без gradle: aapt2 -> javac -> d8 -> zipalign -> apksigner.
# Каждый шаг проверяется по результату, а не по коду возврата предыдущего.
set -euo pipefail

SDK=${ANDROID_HOME:-/opt/android-sdk}
BT="$SDK/build-tools/34.0.0"
PLATFORM="$SDK/platforms/android-34/android.jar"
PROJ=$(cd "$(dirname "$0")" && pwd)
AND="$PROJ/android"
BUILD="$PROJ/.android-build"
PKG=com.wolf.survivor
PKG_PATH=${PKG//./\/}
MIN_SDK=28
TARGET_SDK=34

[ -x "$BT/aapt2" ] || { echo "нет aapt2 в $BT" >&2; exit 2; }
[ -f "$PLATFORM" ] || { echo "нет android.jar: $PLATFORM" >&2; exit 2; }

# Замок от ДВУХ одновременных сборок.
#
# Симптом был такой: aapt2 падал с "failed to open file: No such file or
# directory" на файле, который существует. Причина не в aapt2: второй
# build_apk.sh начинался с очистки $BUILD и стирал каталог под первым.
# Сборка долгая, её легко запустить дважды (хук + руками), поэтому замок —
# и берётся он ДО очистки, иначе она успевает сработать.
LOCK="$PROJ/.build.lock"
exec 9>"$LOCK"
if ! flock -n 9; then
    echo "другая сборка уже идёт (замок $LOCK), жду" >&2
    flock 9
fi

rm -rf "$BUILD"
mkdir -p "$BUILD"/{res,compiled,classes,dex,apk}

# Пересборка нативной части — ДО создания каталогов сборки.
# Раньше это стояло посреди скрипта, а build_android.sh создаёт свой рабочий
# каталог внутри $BUILD: вызов после rm -rf оставлял скрипт без каталога
# («cd: .android-build: No such file or directory»).
# Ещё одна причина держать это здесь: готовая .so из target/ молча устаревает,
# и правки Rust не попадают в APK — выглядит как «код изменён, поведение то же».
SO_AARCH64="$PROJ/target/aarch64-linux-android/release/libsurvivor.so"
NEEDS_REBUILD=0
if [ ! -f "$SO_AARCH64" ]; then
    NEEDS_REBUILD=1
elif [ -n "$(find "$PROJ/src" "$PROJ/Cargo.toml" -newer "$SO_AARCH64" 2>/dev/null | head -1)" ]; then
    NEEDS_REBUILD=1
fi
if [ "$NEEDS_REBUILD" = "1" ]; then
    echo "пересобираю libsurvivor.so (исходники новее)"
    "$PROJ/build_android.sh" >/tmp/survivor-ndk.log 2>&1 || {
        echo "build_android.sh упал, см. /tmp/survivor-ndk.log" >&2
        tail -20 /tmp/survivor-ndk.log >&2
        exit 7
    }
fi

# Версия растёт сама: versionCode = число коммитов, versionName = 0.<N>.
# Без растущего versionCode Android откажется ставить обновление поверх.
COMMITS=$(git -C "$PROJ" rev-list --count HEAD)
BUILD_NUM=${BUILD_NUM:-$COMMITS}
MANIFEST="$BUILD/AndroidManifest.xml"
sed -e "s/android:versionCode=\"[0-9]*\"/android:versionCode=\"$BUILD_NUM\"/" \
    -e "s/android:versionName=\"[^\"]*\"/android:versionName=\"0.$BUILD_NUM\"/" \
    "$AND/app/src/main/AndroidManifest.xml" > "$MANIFEST"
# Изолированный тестовый APK с другим идентификатором и без сети.
if [ "${PREVIEW:-0}" = "1" ]; then
    sed -i -e 's/package="com.wolf.survivor"/package="com.wolf.survivor.preview"/' \
        -e 's/android:name="\./android:name="com.wolf.survivor./' \
        -e 's/com.wolf.survivor.updates/com.wolf.survivor.preview.updates/' \
        -e '/<uses-permission/d' "$MANIFEST"
fi
grep -q "versionCode=\"$BUILD_NUM\"" "$MANIFEST" || { echo "версия не проставилась" >&2; exit 11; }
echo "версия: $BUILD_NUM (0.$BUILD_NUM)"

# Версия в НАЗВАНИИ приложения: подпись под иконкой = "Survivor 0.N".
# Копия res во временный каталог, чтобы не менять исходник в репозитории.
RES_SRC="$AND/app/src/main/res"
RES="$BUILD/res"
rm -rf "$RES"
cp -r "$RES_SRC" "$RES"
sed -i "s|<string name=\"app_name\">[^<]*</string>|<string name=\"app_name\">Survivor 0.$BUILD_NUM</string>|" \
    "$RES/values/strings.xml"
grep -q "Survivor 0.$BUILD_NUM" "$RES/values/strings.xml" \
  || { echo "версия не попала в название" >&2; exit 13; }
if [ "${PREVIEW:-0}" = "1" ]; then
    sed -i "s/Survivor 0.$BUILD_NUM/Outworld · Испытания/" "$RES/values/strings.xml"
fi

# 1. Ресурсы: манифест + res -> бинарный APK-контейнер
mkdir -p "$AND/app/src/main/res"

FLATS=""
if [ -n "$(find "$RES" -name '*.xml' -print -quit 2>/dev/null)" ]; then
  "$BT/aapt2" compile --dir "$RES" -o "$BUILD/compiled"
  FLATS=$(find "$BUILD/compiled" -name '*.flat' -printf '%p ')
  [ -n "$FLATS" ] || { echo "aapt2 compile не дал .flat" >&2; exit 3; }
fi

# shellcheck disable=SC2086
"$BT/aapt2" link \
  -o "$BUILD/apk/base.apk" \
  -I "$PLATFORM" \
  --manifest "$MANIFEST" \
  --min-sdk-version "$MIN_SDK" \
  --target-sdk-version "$TARGET_SDK" \
  -A "$AND/app/src/main/assets" \
  --java "$BUILD/gen" \
  --auto-add-overlay \
  $FLATS

[ -f "$BUILD/apk/base.apk" ] || { echo "aapt2 link не дал base.apk" >&2; exit 3; }

# 2. Java: R.java (сгенерирован aapt2) + наш код -> .class
JAVA_SRC=("$AND/app/src/main/java/$PKG_PATH"/*.java)
[ ${#JAVA_SRC[@]} -gt 0 ] || { echo "нет java-исходников" >&2; exit 4; }
javac -source 8 -target 8 -encoding UTF-8 \
  -bootclasspath "$PLATFORM" \
  -classpath "$PLATFORM" \
  -d "$BUILD/classes" \
  "${JAVA_SRC[@]}"

[ -d "$BUILD/classes/$PKG_PATH" ] || { echo "javac ничего не скомпилировал" >&2; exit 5; }

# 3. dex
"$BT/d8" --min-api "$MIN_SDK" --lib "$PLATFORM" \
  --output "$BUILD/dex" \
  $(find "$BUILD/classes" -name '*.class')

[ -f "$BUILD/dex/classes.dex" ] || { echo "d8 не дал classes.dex" >&2; exit 6; }

# 4. Собрать APK: base + classes.dex + нативная библиотека
cp "$BUILD/apk/base.apk" "$BUILD/apk/unsigned.apk"
(cd "$BUILD/dex" && zip -q "$BUILD/apk/unsigned.apk" classes.dex)

SO="$PROJ/target/aarch64-linux-android/release/libsurvivor.so"
[ -f "$SO" ] || { echo "нет libsurvivor.so, сначала build_android.sh" >&2; exit 7; }
mkdir -p "$BUILD/lib/arm64-v8a"
cp "$SO" "$BUILD/lib/arm64-v8a/libsurvivor.so"
# zip запускать из $BUILD, а не из $BUILD/lib: иначе в архив уходит
# arm64-v8a/... без префикса lib/, и Android ищет .so в lib/arm64-v8a/
# -> dlopen("libsurvivor.so") fails with "not found".
(cd "$BUILD" && zip -q "$BUILD/apk/unsigned.apk" lib/arm64-v8a/libsurvivor.so)

# x86_64 нужна только для запуска на эмуляторе: телефон её не использует,
# но без неё проверить приложение на сервере невозможно.
SO_X86="$PROJ/target/x86_64-linux-android/release/libsurvivor.so"
if [ -f "$SO_X86" ]; then
  mkdir -p "$BUILD/lib/x86_64"
  cp "$SO_X86" "$BUILD/lib/x86_64/libsurvivor.so"
  (cd "$BUILD" && zip -q "$BUILD/apk/unsigned.apk" lib/x86_64/libsurvivor.so)
  echo "в APK: arm64-v8a + x86_64 (вторая для эмулятора)"
else
  echo "в APK только arm64-v8a (x86_64 нет: эмулятор не проверит)"
fi

# 5. Подпись debug-ключом (создаётся один раз)
KS=${HOME}/.android/debug.keystore
if [ ! -f "$KS" ]; then
  mkdir -p "$(dirname "$KS")"
  keytool -genkeypair -v -keystore "$KS" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
fi

"$BT/zipalign" -f 4 "$BUILD/apk/unsigned.apk" "$BUILD/apk/aligned.apk"
# v1+v2+v3 явно: разные установщики и версии Android требуют разных схем.
# По умолчанию apksigner ограничивается v3 (по minSdk), а часть файловых
# менеджеров и старых установщиков без v2 отказывается ставить APK.
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android \
  --min-sdk-version "$MIN_SDK" \
  --v1-signing-enabled true --v2-signing-enabled true --v3-signing-enabled true \
  --out "$PROJ/survivor-debug.apk" "$BUILD/apk/aligned.apk"

[ -f "$PROJ/survivor-debug.apk" ] || { echo "APK не создан" >&2; exit 8; }

# 6. Проверка результата: подпись, содержимое, ABI
echo "--- проверка ---"
VERIFY=$("$BT/apksigner" verify --verbose "$PROJ/survivor-debug.apk" 2>/dev/null)
echo "$VERIFY" | grep -E 'Verifies|scheme' | head -5
# Достаточно любой схемы, которую понимает minSdk: для API 28 это v2 или v3.
# apksigner при включённой v3 не пишет v2 — это нормально и не ошибка.
echo "$VERIFY" | grep -q 'Verifies' \
  || { echo "APK не подписан — установка не пройдёт" >&2; exit 10; }
echo "$VERIFY" | grep -qE 'v2 scheme .*: true|v3 scheme .*: true' \
  || { echo "нет ни v2, ни v3 — Android 8+ не установит" >&2; exit 10; }
unzip -l "$PROJ/survivor-debug.apk" | grep -E 'classes.dex|libsurvivor.so|AndroidManifest' || {
  echo "в APK нет обязательных файлов" >&2; exit 9; }
# .so ОБЯЗАНА лежать под lib/<abi>/ — иначе Android не найдёт её при dlopen.
unzip -l "$PROJ/survivor-debug.apk" | grep -q ' lib/[a-z0-9_-]*/libsurvivor.so' || {
  echo "libsurvivor.so лежит не под lib/<abi>/ — dlopen скажет not found" >&2
  unzip -l "$PROJ/survivor-debug.apk" | grep '\.so' >&2
  exit 12; }
echo "ok: $PROJ/survivor-debug.apk ($(du -h "$PROJ/survivor-debug.apk" | cut -f1))"
