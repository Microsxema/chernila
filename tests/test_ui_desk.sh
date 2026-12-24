#!/bin/sh
# «Рабочий стол» в скрытом sway с пустой домашней папкой: страницы (tests/desk_pages.js) и поведение слоя по сигналам.
# SHOTS=папка — оставить снимки. DESK_BIN=путь — проверить другой бинарник.
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
bin=${DESK_BIN:-$repo/rust/target/release/chernila-desk}
[ -x "$bin" ] || { echo "нет $bin: cd rust && cargo build --release -p chernila-desk"; exit 1; }
for p in grim; do command -v "$p" >/dev/null || { echo "пропуск: нет $p"; exit 0; }; done
tmp=$(mktemp -d); trap 'rm -rf "${tmp:?}"' EXIT
home=$tmp/home; run=$tmp/run; shots=${SHOTS:-$tmp}
mkdir -p "$home/work" "$run" "$shots"; chmod 700 "$run"
printf 'output HEADLESS-1 resolution 1920x1200\nexec sh %s/go.sh\n' "$run" > "$run/sway.conf"
cat > "$run/go.sh" <<EOT
export CHERNILA_UI=$repo/desk/ui
# 1. страницы: сценарий внутри приложения
"$bin" --window --test "$repo/tests/desk_pages.js" 2>"$shots/app.log" | while read -r line; do
    case "\$line" in
        test:shot:*) grim "$shots/\${line#test:shot:}.png" ;;
        test:ok) echo "  есть: страницы проектов, серверов, часов, системы, календарь" >> "$run/log"; echo pages-ok > "$run/pages" ;;
        *) echo "  сбой: \$line" >> "$run/log"; break ;;
    esac
done
# 2. слой под окнами: запуск, подъём и опускание сигналами, выход
"$bin" 2>>"$shots/app.log" &
sleep 4
pid=\$(cat "$run/chernila-app.lock" 2>/dev/null || true)
[ -n "\$pid" ] && kill -USR2 "\$pid" && sleep 1 && grim "$shots/raised.png" && kill -USR2 "\$pid" && sleep 1 && kill -0 "\$pid" && echo "  есть: поднят и опущен сигналом" >> "$run/log" && echo layer-ok > "$run/layer"
kill "\$pid" 2>/dev/null
swaymsg exit
EOT
env -u WAYLAND_DISPLAY -u SWAYSOCK -u DISPLAY -u I3SOCK -u XDG_CONFIG_HOME HOME="$home" XDG_RUNTIME_DIR="$run" \
    WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    timeout 120 dbus-run-session sway -c "$run/sway.conf" >"$run/sway.log" 2>&1 </dev/null || true
cat "$run/log" 2>/dev/null
if [ -f "$run/pages" ] && [ -f "$run/layer" ] && ! grep -qE "ERROR|panicked" "$home/.local/state/chernila/desk.log" 2>/dev/null; then
    echo "desk-app: ok"
else
    echo "desk-app: ПРОВАЛ"; tail -15 "$shots/app.log"; tail -5 "$home/.local/state/chernila/desk.log" 2>/dev/null; exit 1
fi
