#!/bin/sh
# Переключение Python <-> Rust правит только конфиг sway и делает его копию; стол не запускается.
set -eu
src=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d); trap 'rm -rf "${tmp:?}"' EXIT
export HOME=$tmp/home NO_START=1 NO_BUILD=1 XDG_RUNTIME_DIR=$tmp/run
mkdir -p "$HOME/.config/sway/config.d" "$HOME/.config/sway/chernila/desk-app" "$XDG_RUNTIME_DIR"
conf=$HOME/.config/sway/config.d/99-zz-chernila.conf
cp "$src/sway/desk-app.conf" "$conf"
printf '#!/bin/sh\necho rust\n' > "$tmp/bin"; chmod +x "$tmp/bin"
: > "$HOME/.config/sway/chernila/desk-app/app.py"
export RUST_BIN=$tmp/bin
orig=$(cat "$conf")
"$src/rust/switch.sh" rust >/dev/null
grep -q '^exec_always ~/.config/sway/chernila/desk-app/chernila-desk$' "$conf" || { echo "автозапуск не переписан"; exit 1; }
grep -q 'chernila-desk --shot' "$conf" || { echo "снимок не переписан"; exit 1; }
! grep -q 'app.py' "$conf" || { echo "остался app.py"; exit 1; }
[ -x "$HOME/.config/sway/chernila/desk-app/chernila-desk" ] || { echo "бинарник не установлен"; exit 1; }
[ -f "$HOME/.config/sway/chernila/desk-app/ui/index.html" ] || { echo "интерфейс не скопирован"; exit 1; }
[ "$(cat "$conf.python-backup")" = "$orig" ] || { echo "копия конфига не совпала с исходным"; exit 1; }
"$src/rust/switch.sh" rust >/dev/null   # повторный запуск безопасен
"$src/rust/switch.sh" status | grep -q 'chernila-desk' || { echo "status не показал Rust"; exit 1; }
"$src/rust/switch.sh" python >/dev/null
[ "$(cat "$conf")" = "$orig" ] || { echo "откат не вернул конфиг"; exit 1; }
echo "переключение Python/Rust: ok"
