#!/usr/bin/env bash
# Проверка JNI-моста в ЖИВОЙ JVM на хосте — без телефона.
#
# Берёт настоящий Native.java и настоящую libsurvivor.so, компилирует Java и
# зовёт каждый native-метод. Ловит то, чего не видит ни cargo test, ни сборка
# APK: неправильный ABI на границе, неверный порядок аргументов, падение на
# строке или массиве, возврат указателя как long.
#
# Не Android: Activity недоступны, поэтому контент — мини-фикстура, созданная
# здесь же. Бой должен быть играбельным: герой обязан реально ехать, иначе
# проверка ввода декоративна (первый прогон на content/base дал x=0 — герой
# там стоит, и «не сдвинулся» был бы ложным провалом моста, а не багом кода).
set -euo pipefail

PROJ=$(cd "$(dirname "$0")/../.." && pwd)
WORK=$(mktemp -d)
echo "рабочий каталог: $WORK (не убирается: /tmp чистится сам)"

mkdir -p "$WORK/src/com/wolf/survivor" "$WORK/out" "$WORK/content"
cp "$PROJ/android/app/src/main/java/com/wolf/survivor/Native.java" "$WORK/src/com/wolf/survivor/"
cp "$PROJ/tools/jni-host/HostCheck.java" "$WORK/src/"

cat > "$WORK/content/c.json" <<JSON
{"mod":"core","hero":{"hp":100,"speed":100},
 "classes":[{"id":"tank","hp":240,"speed":80},{"id":"glass","hp":55,"speed":120}],
 "class":"core:tank",
 "enemies":[{"id":"slime","hp":30,"speed":0}],
 "upgrades":[{"id":"sharp","effects":[{"kind":"add_damage","amount":5}]},
             {"id":"wide","effects":[{"kind":"add_damage","amount":1}]}],
 "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]},
          {"id":"w2","spawns":[{"enemy":"core:slime","count":1}]}]}
JSON

# Библиотека — свежая хостовая сборка, а не артефакт неизвестного возраста.
(cd "$PROJ" && cargo build --lib --quiet)
SO="$PROJ/target/debug/libsurvivor.so"
[ -f "$SO" ] || { echo "нет $SO" >&2; exit 2; }

# Каждый native-метод Java обязан быть экспортирован: иначе JVM упадёт
# UnsatisfiedLinkError ещё до первого проверяемого утверждения.
MISSING=""
for m in $(grep -oE 'native[[:space:]]+[^ (]+[[:space:]]+[A-Za-z0-9_]+[[:space:]]*\(' \
             "$PROJ/android/app/src/main/java/com/wolf/survivor/Native.java" \
           | sed -E 's/.*[[:space:]]([A-Za-z0-9_]+)[[:space:]]*\($/\1/'); do
    nm -D --defined-only "$SO" | grep -q "Java_com_wolf_survivor_Native_$m\$" || MISSING="$MISSING $m"
done
[ -z "$MISSING" ] || { echo "нет JNI-символов:$MISSING" >&2; exit 3; }

javac -d "$WORK/out" "$WORK/src/com/wolf/survivor/Native.java" "$WORK/src/HostCheck.java" 2>&1 \
  | grep -vE 'bootstrap class path|source value|target value|deprecat' || true
[ -f "$WORK/out/HostCheck.class" ] || { echo "javac не собрал HostCheck" >&2; exit 4; }

cp "$SO" "$WORK/out/libsurvivor.so"
java -Djava.library.path="$WORK/out" -cp "$WORK/out" HostCheck "$WORK/content" 2>&1 \
  | grep -v '^WARNING'
