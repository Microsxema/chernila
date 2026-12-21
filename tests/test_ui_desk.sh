#!/bin/sh
# «Рабочий стол» в скрытом sway с пустой домашней папкой. SHOTS=папка — оставить снимки.
set -eu
tests=$(cd "$(dirname "$0")" && pwd)
for p in wtype wl-copy grim rsvg-convert; do command -v "$p" >/dev/null || { echo "пропуск: нет $p"; exit 0; }; done
tmp=$(mktemp -d); trap 'rm -rf "${tmp:?}"' EXIT
home=$tmp/home; run=$tmp/run; shots=${SHOTS:-$tmp}
mkdir -p "$home" "$run" "$shots"; chmod 700 "$run"
printf 'output HEADLESS-1 resolution 1920x1200\nexec sh %s/go.sh\n' "$run" > "$run/sway.conf"
printf 'python3 %s/ui_desk.py >%s/log 2>&1\nswaymsg exit\n' "$tests" "$run" > "$run/go.sh"
env -u WAYLAND_DISPLAY -u SWAYSOCK -u DISPLAY -u I3SOCK -u XDG_CONFIG_HOME HOME="$home" SHOTS="$shots" XDG_RUNTIME_DIR="$run" \
    PYTHONDONTWRITEBYTECODE=1 WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    timeout 90 dbus-run-session sway -c "$run/sway.conf" >"$run/sway.log" 2>&1 </dev/null || true
cat "$run/log" 2>/dev/null
grep -qx "desk-app: ok" "$run/log" 2>/dev/null || { echo "desk-app: ПРОВАЛ"; tail -15 "$shots/app.log" 2>/dev/null; exit 1; }
