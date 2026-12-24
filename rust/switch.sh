#!/bin/sh
# Переключает «Рабочий стол» между Python и Rust.
#   ./rust/switch.sh rust     поставить оболочку на Rust и сделать её автозапуском
#   ./rust/switch.sh python   вернуть Python-версию (откат)
#   ./rust/switch.sh status   что сейчас запущено и что стоит в автозапуске
# Данные не затрагиваются: обе версии читают одну папку ~/Desk. Конфиг sway перед правкой копируется.
# NO_START=1 — только конфиг, без перезапуска стола; NO_BUILD=1 — не собирать; RUST_BIN=путь — готовый бинарник.
set -eu
src=$(cd "$(dirname "$0")/.." && pwd)
app=$HOME/.config/sway/chernila/desk-app
conf=$HOME/.config/sway/config.d/99-zz-chernila.conf
bak=$conf.python-backup
lock=${XDG_RUNTIME_DIR:-/tmp}/chernila-app.lock
py='~/.config/sway/chernila/desk-app/app.py'
rs='~/.config/sway/chernila/desk-app/chernila-desk'

[ -f "$conf" ] || { echo "Нет $conf: сначала ./install.sh" >&2; exit 1; }

running() {
    pid=$(cat "$lock" 2>/dev/null || true)
    [ -n "$pid" ] && grep -qaE 'chernila-desk|app\.py' "/proc/$pid/cmdline" 2>/dev/null && echo "$pid"
}

stop_desk() {
    pid=$(running || true)
    [ -n "$pid" ] || return 0
    kill "$pid"
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        kill -0 "$pid" 2>/dev/null || return 0
        sleep 0.5
    done
    echo "Стол (pid $pid) не завершился" >&2
    exit 1
}

start_desk() {
    [ -z "${NO_START:-}" ] || return 0
    stop_desk
    if swaymsg -t get_version >/dev/null 2>&1; then
        swaymsg exec "$1" >/dev/null
    else
        nohup "$1" >/dev/null 2>&1 &
    fi
}

case "${1:-status}" in
rust)
    bin=${RUST_BIN:-$src/rust/target/release/chernila-desk}
    if [ ! -x "$bin" ]; then
        [ -z "${NO_BUILD:-}" ] || { echo "Нет $bin" >&2; exit 1; }
        command -v cargo >/dev/null || { echo "Нужен cargo (пакет rust)" >&2; exit 1; }
        (cd "$src/rust" && cargo build --release -p chernila-desk)
    fi
    grep -q "desk-app/app.py\|desk-app/chernila-desk" "$conf" || { echo "В $conf нет запуска стола" >&2; exit 1; }
    [ -e "$bak" ] || cp -p "$conf" "$bak"
    mkdir -p "$app/ui"
    cp -r "$src/desk/ui/." "$app/ui/"
    cp "$bin" "$app/chernila-desk.new" && chmod +x "$app/chernila-desk.new" && mv "$app/chernila-desk.new" "$app/chernila-desk"
    sed -i "s|^exec_always $py\$|exec_always $rs|; s|$py --shot|$rs --shot|" "$conf"
    start_desk "$app/chernila-desk"
    echo "Стол на Rust. Откат: ./rust/switch.sh python"
    ;;
python)
    [ -f "$app/app.py" ] || { echo "Нет $app/app.py: сначала ./install.sh" >&2; exit 1; }
    [ -e "$bak" ] || cp -p "$conf" "$bak"
    sed -i "s|^exec_always $rs\$|exec_always $py|; s|$rs --shot|$py --shot|" "$conf"
    start_desk "$app/app.py"
    echo "Стол на Python."
    ;;
status)
    grep -E "desk-app/(app\.py|chernila-desk)" "$conf" | sed 's/^/автозапуск: /'
    pid=$(running || true)
    if [ -n "$pid" ]; then echo "запущен: pid $pid, $(tr '\0' ' ' < "/proc/$pid/cmdline")"; else echo "не запущен"; fi
    ;;
*)
    echo "Использование: $0 rust|python|status" >&2
    exit 1
    ;;
esac
