#!/bin/sh
# Каждая карточка в своём скрытом sway со своей пустой домашней папкой.
set -eu
tests=$(cd "$(dirname "$0")" && pwd)
command -v wtype >/dev/null || { echo "пропуск: нет wtype"; exit 0; }
tmp=$(mktemp -d); trap 'rm -rf "${tmp:?}"' EXIT
status=0
for case in desk projects work agenda tunnels stickers tasks panel; do
    home=$tmp/$case; run=$tmp/$case.run
    mkdir -p "$home/shop" "$home/Notes/Покупки" "$home/Notes/Игры" "$run"; chmod 700 "$run"
    printf 'output HEADLESS-1 resolution 1920x1200\nexec sh %s/go.sh\n' "$run" > "$run/sway.conf"
    printf 'python3 %s/ui_case.py %s >%s/log 2>&1\nswaymsg exit\n' "$tests" "$case" "$run" > "$run/go.sh"
    env -u WAYLAND_DISPLAY -u SWAYSOCK -u DISPLAY -u I3SOCK HOME="$home" XDG_RUNTIME_DIR="$run" PYTHONDONTWRITEBYTECODE=1 \
        WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
        timeout 60 dbus-run-session sway -c "$run/sway.conf" >"$run/sway.log" 2>&1 </dev/null || true
    if grep -qx "$case: ok" "$run/log" 2>/dev/null; then echo "$case: ok"; else status=1; echo "$case: ПРОВАЛ"; tail -15 "$run/log" 2>/dev/null; fi
done
exit $status
