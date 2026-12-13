#!/usr/bin/env bash
# Публикация APK в GitHub Releases. После неё телефон скачивает обновление
# по одной и той же ссылке /releases/latest/download/survivor.apk
#
# Запуск: publish_apk.sh [--dry-run]
# Коды: 0 ок, 2 нет APK, 3 нет токена, 4 GitHub отказал, 5 verify провалился
set -euo pipefail

PROJ=/root/projects/survivor
REPO=WolfffR/survivor
APK="$PROJ/survivor-debug.apk"
DRY=${1:-}

[ -f "$APK" ] || { echo "нет $APK, сначала build_apk.sh" >&2; exit 2; }

# Токен: файл или .env. Не печатаем его ни при каких условиях.
TOK=""
if [ -f /tmp/ghtok ]; then TOK=$(tr -d '\r\n' < /tmp/ghtok); fi
if [ -z "$TOK" ] && [ -f "$HOME/.hermes/.env" ]; then
  TOK=$(grep -oP '^GITHUB_TOKEN=\K.*' "$HOME/.hermes/.env" | tr -d '"'"'"'\r\n' | head -1)
fi
[ -n "$TOK" ] || { echo "нет GITHUB_TOKEN" >&2; exit 3; }

# Версия берётся из самого APK, а не из git: их расхождение — ошибка сборки.
BT=/opt/android-sdk/build-tools/34.0.0
VER=$("$BT/aapt2" dump badging "$APK" 2>/dev/null | grep -oP "versionCode='\K[0-9]+" | head -1)
[ -n "$VER" ] || { echo "не смог прочитать versionCode из APK" >&2; exit 5; }
TAG="v0.$VER"
NAME="survivor-$VER.apk"
SHA=$(sha256sum "$APK" | cut -d' ' -f1)
SIZE=$(stat -c%s "$APK")

echo "APK: версия $VER ($SIZE байт), sha256 ${SHA:0:16}…"
echo "тег: $TAG, файл: $NAME"

if [ "$DRY" = "--dry-run" ]; then
  echo "dry-run: загружать не стал бы"
  echo "ссылка была бы: https://github.com/$REPO/releases/download/$TAG/$NAME"
  exit 0
fi

API="https://api.github.com/repos/$REPO"
H=(-H "Authorization: Bearer $TOK" -H "Accept: application/vnd.github+json")

# --- релиз: переиспользуем, если тег уже есть; иначе создаём
RID=$(curl -s "${H[@]}" "$API/releases/tags/$TAG" | python3 -c "import json,sys; print(json.load(sys.stdin).get('id',''))")
if [ -z "$RID" ]; then
  RID=$(curl -s -X POST "${H[@]}" "$API/releases" \
    -d "{\"tag_name\":\"$TAG\",\"name\":\"survivor $VER\",\"body\":\"versionCode $VER\nsha256 $SHA\nСкачать: survivor.apk (последний) или $NAME (эта версия)\"}" \
    | python3 -c "import json,sys; d=json.load(sys.stdin); print(d.get('id',''))")
  [ -n "$RID" ] || { echo "GitHub не создал релиз" >&2; exit 4; }
  echo "релиз создан: $RID"
else
  echo "релиз уже есть: $RID (перезалью файл)"
fi

# --- загрузка asset: сносим одноимённый, чтобы не было 422
AID=$(curl -s "${H[@]}" "$API/releases/$RID/assets" \
  | python3 -c "
import json,sys
for a in json.load(sys.stdin):
    if a['name']=='$NAME': print(a['id'])")
if [ -n "$AID" ]; then
  curl -s -X DELETE "${H[@]}" "$API/releases/assets/$AID" >/dev/null
  echo "старый asset $AID удалён"
fi

UP="https://uploads.github.com/repos/$REPO/releases/$RID/assets"
CODE=$(curl -s -o /tmp/pub_asset.json -w '%{http_code}' -X POST "${H[@]}" \
  -H "Content-Type: application/vnd.android.package-archive" \
  --data-binary "@$APK" "$UP?name=$NAME")
if [ "$CODE" != "201" ]; then
  echo "загрузка провалилась: http $CODE" >&2
  head -c 300 /tmp/pub_asset.json >&2; echo >&2
  exit 4
fi

# --- постоянная ссылка: копия с именем survivor.apk в том же релизе.
# Перед загрузкой снести старую копию: GitHub отвечает 422 на дубль имени.
AID2=$(curl -s "${H[@]}" "$API/releases/$RID/assets" \
  | python3 -c "
import json,sys
for a in json.load(sys.stdin):
    if a['name']=='survivor.apk': print(a['id'])")
if [ -n "$AID2" ]; then
  curl -s -X DELETE "${H[@]}" "$API/releases/assets/$AID2" >/dev/null
fi
CODE2=$(curl -s -o /dev/null -w '%{http_code}' -X POST "${H[@]}" \
  -H "Content-Type: application/vnd.android.package-archive" \
  --data-binary "@$APK" "$UP?name=survivor.apk")
[ "$CODE2" = "201" ] || { echo "ОШИБКА: постоянная ссылка не обновилась (http $CODE2)" >&2; exit 4; }

# --- проверка: скачать без авторизации и сверить размер
# ?nocache=$VER обязателен: CDN отдаёт закэшированный /latest/download,
# и без обхода проверка покажет прошлую версию.
FINAL="https://github.com/$REPO/releases/download/$TAG/$NAME"
DL=$(curl -sL -o /tmp/pub_check.apk -w '%{http_code}' "$FINAL?nocache=$VER")
GOT=$(stat -c%s /tmp/pub_check.apk 2>/dev/null || echo 0)
if [ "$DL" != "200" ] || [ "$GOT" != "$SIZE" ]; then
  echo "ПРОВЕРКА ПРОВАЛИЛАСЬ: http $DL, размер $GOT вместо $SIZE" >&2
  echo "(если репозиторий был приватным только что — CDN кэширует 404, пересоздай релиз)" >&2
  exit 5
fi
if [ "$(sha256sum /tmp/pub_check.apk | cut -d' ' -f1)" != "$SHA" ]; then
  # CDN GitHub может отдать ЗАКЭШИРОВАННЫЙ файл по тому же пути релиза:
  # имя asset то же (survivor.apk), содержимое другое. ?nocache не спасает,
  # если кэш уже лёг. Поэтому не падаем сразу, а ПОВТОРЯЕМ с задержкой и
  # отдельным уникальным запросом.
  echo "sha256 не совпал сразу — вероятен кэш CDN, повторяю через 15 с" >&2
  sleep 15
  curl -sL -H 'Cache-Control: no-cache' -H 'Pragma: no-cache' \
    -o /tmp/pub_check2.apk "$FINAL?nocache=${VER}-$(date +%s)"
  GOT2=$(sha256sum /tmp/pub_check2.apk 2>/dev/null | cut -d' ' -f1)
  if [ "$GOT2" != "$SHA" ]; then
    echo "ПРОВЕРКА ПРОВАЛИЛАСЬ: sha256 не совпал и после повтора" >&2
    echo "  ожидалось: $SHA" >&2
    echo "  получено:  $GOT2" >&2
    exit 5
  fi
  echo "сверка прошла со второго раза (первый ответ был из кэша CDN)"
fi

# Проверяем и постоянную ссылку — по ней телефон и обновляется.
PERM="https://github.com/$REPO/releases/latest/download/survivor.apk"
DLP=$(curl -sL -o /tmp/perm_check.apk -w '%{http_code}' "$PERM?nocache=$VER")
GOTP=$(stat -c%s /tmp/perm_check.apk 2>/dev/null || echo 0)
if [ "$DLP" = "200" ] && [ "$(sha256sum /tmp/perm_check.apk | cut -d' ' -f1)" = "$SHA" ]; then
  echo "постоянная ссылка отдаёт эту же версию"
else
  # Не ошибка: CDN мог ещё не переключить /latest. Телефон получит новую
  # версию через минуту-две. Говорим честно.
  echo "внимание: /latest ещё отдаёт прошлую версию (CDN кэш), прямая ссылка верна"
fi

echo "ok: $FINAL"
echo "постоянная: $PERM"
