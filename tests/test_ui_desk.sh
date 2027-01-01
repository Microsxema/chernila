#!/bin/sh
# «Рабочий стол» на GTK4 в скрытом sway с пустой домашней папкой: обход всех страниц и поведение слоя по сигналам.
# SHOTS=папка — оставить снимки. DESK_BIN=путь — проверить другой бинарник.
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
bin=${DESK_BIN:-$repo/rust/target/release/chernila-desk}
[ -x "$bin" ] || { echo "нет $bin: cd rust && cargo build --release -p chernila-desk -p chernila-backend"; exit 1; }
[ -x "$(dirname "$bin")/chernila-backend" ] || { echo "Рядом с chernila-desk нужен chernila-backend"; exit 1; }
command -v grim >/dev/null || { echo "пропуск: нет grim"; exit 0; }
tmp=$(mktemp -d); trap 'rm -rf "${tmp:?}"' EXIT
home=$tmp/home; run=$tmp/run; shots=${SHOTS:-$tmp}
mkdir -p "$home/work" "$run" "$shots"; chmod 700 "$run"
printf 'output HEADLESS-1 resolution 1920x1200\nexec sh %s/go.sh\n' "$run" > "$run/sway.conf"
cat > "$run/go.sh" <<EOT
export GSK_RENDERER=ngl GTK_A11Y=none GIO_USE_VFS=local
# 1. каждая страница открывается без паник
for page in overview tasks notes wish debts projects servers work system search settings; do
    CHERNILA_START=\$page "$bin" --window 2>>"$shots/app.log" &
    p=\$!
    sleep 3
    if kill -0 \$p 2>/dev/null; then grim "$shots/\$page.png"; else echo "  сбой: \$page упала при запуске" >> "$run/log"; fi
    kill \$p 2>/dev/null; wait \$p 2>/dev/null
done
[ -f "$run/log" ] || { echo "  есть: все страницы открываются" > "$run/log"; echo pages-ok > "$run/pages"; }
# 2. слой под окнами: запуск, подъём и опускание сигналами, выход
"$bin" 2>>"$shots/app.log" &
sleep 4
pid=\$(cat "$run/chernila-app.lock" 2>/dev/null || true)
[ -n "\$pid" ] && kill -USR2 "\$pid" && sleep 1 && grim "$shots/raised.png" && kill -USR2 "\$pid" && sleep 1 && kill -0 "\$pid" && echo "  есть: поднят и опущен сигналом" >> "$run/log" && echo layer-ok > "$run/layer"
kill "\$pid" 2>/dev/null
swaymsg exit
EOT
env -u WAYLAND_DISPLAY -u SWAYSOCK -u DISPLAY -u I3SOCK -u XDG_CONFIG_HOME -u DESK_DATA -u XDG_STATE_HOME -u XDG_CACHE_HOME -u XDG_DATA_HOME HOME="$home" XDG_RUNTIME_DIR="$run" \
    WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    timeout 120 dbus-run-session sway -c "$run/sway.conf" >"$run/sway.log" 2>&1 </dev/null || true
cat "$run/log" 2>/dev/null
if [ -f "$run/pages" ] && [ -f "$run/layer" ] && ! grep -qE "panicked" "$shots/app.log" 2>/dev/null && ! grep -qE "ERROR" "$home/.local/state/chernila/desk.log" 2>/dev/null; then
    echo "desk-app: ok"
else
    echo "desk-app: ПРОВАЛ"; tail -15 "$shots/app.log"; tail -5 "$home/.local/state/chernila/desk.log" 2>/dev/null; exit 1
fi
