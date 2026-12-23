#!/bin/sh
# Установка и откат на чужой «чистой» домашней папке: настоящие настройки не трогаются.
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d); trap 'rm -rf "${tmp:?}"' EXIT
skel=/etc/skel/.config/sway
[ -f "$skel/config" ] || { echo "пропуск: нет $skel (нужен Manjaro Sway)"; exit 0; }
run() { HOME=$tmp/home NO_RELOAD=1 "$repo/$1" ${2:-} >"$tmp/log" 2>&1 || { cat "$tmp/log"; echo "упал $1"; exit 1; }; }

mkdir -p "$tmp/home/.config/foot" "$tmp/home/.config/mako" "$tmp/home/.config/gtk-4.0"
cp -a "$skel" "$tmp/home/.config/sway"
echo 'моё foot' > "$tmp/home/.config/foot/foot.ini"
echo 'моё mako' > "$tmp/home/.config/mako/config"
echo '/* моё gtk */' > "$tmp/home/.config/gtk-4.0/gtk.css"
cp -a "$tmp/home/.config" "$tmp/before"

run install.sh
run install.sh  # повторная установка не портит копию
for f in desk drawer work workdata agenda projects stickers tunnels servers tasks panel; do
    [ -f "$tmp/home/.config/sway/chernila/$f.py" ] || { echo "не установлен $f.py"; exit 1; }
done
for f in app.py store.py system.py ui/index.html ui/js/shell/main.js ui/js/pages/debts.js ui/css/base.css; do
    [ -f "$tmp/home/.config/sway/chernila/desk-app/$f" ] || { echo "не установлен desk-app/$f"; exit 1; }
done
conf=$tmp/home/.config/sway/config.d/99-zz-chernila.conf
grep -q 'desk-app/app.py' "$conf" && ! grep -q 'chernila/stickers.py' "$conf" || { echo "не тот стол в конфиге"; exit 1; }
if HOME=$tmp/home sway -C -c "$tmp/home/.config/sway/config" 2>&1 | grep -i 'overwriting.*chernila'; then echo "занятая клавиша"; exit 1; fi
if HOME=$tmp/home sway -C -c "$tmp/home/.config/sway/config" 2>&1 | grep -i 'error'; then echo "ошибка в конфиге sway"; exit 1; fi
run install.sh --widgets
grep -q 'chernila/stickers.py' "$conf" && ! grep -q 'desk-app' "$conf" || { echo "--widgets не вернул карточки"; exit 1; }
run install.sh
run restore.sh
diff -r "$tmp/before" "$tmp/home/.config" || { echo "откат вернул не всё"; exit 1; }
echo "установка и откат: ok"
