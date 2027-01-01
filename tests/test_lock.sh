#!/bin/sh
# Своя разметка экрана блокировки не должна потерять ничего, что нужно gtklock: иначе не войти.
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
command -v gresource >/dev/null && [ -x /usr/bin/gtklock ] || { echo "пропуск: нет gtklock"; exit 0; }
ids() { grep -o '<object [^>]*>' | sed 's/class="\([^"]*\)"\(.*\)id="\([^"]*\)"/\3 \1/; s/id="\([^"]*\)"\(.*\)class="\([^"]*\)"/\1 \3/' | grep -v '^<object' | sort; }
gresource extract /usr/bin/gtklock /gtklock/gtklock.ui | ids > /tmp/lock-built-in.$$
ids < "$repo/gtklock/layout.ui" > /tmp/lock-ours.$$
trap 'rm -f /tmp/lock-built-in.$$ /tmp/lock-ours.$$' EXIT
diff /tmp/lock-built-in.$$ /tmp/lock-ours.$$ >/dev/null || { echo "разные элементы экрана блокировки"; diff /tmp/lock-built-in.$$ /tmp/lock-ours.$$; exit 1; }
grep -q 'handler="window_pw_check"' "$repo/gtklock/layout.ui" || { echo "пропал обработчик window_pw_check"; exit 1; }
echo "экран блокировки: ok"
