#!/bin/sh
# Проверяет рабочие сценарии GTK4 в отдельной сессии Sway.
# SHOTS=папка сохраняет снимки, иначе они удаляются вместе с тестовыми данными.
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
for tool in cargo dbus-run-session grim jq sway swaymsg timeout; do
    command -v "$tool" >/dev/null || { echo "Для сценариев GTK4 нужен $tool"; exit 1; }
done

tmp=$(mktemp -d)
trap 'rm -rf "${tmp:?}"' EXIT
# Не активировать системные порталы и монтирования внутри временной папки теста.
cat > "$tmp/dbus.conf" <<'XML'
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
XML
mkdir -p "${SHOTS:-$tmp/shots}"
shots=$(cd "${SHOTS:-$tmp/shots}" && pwd)
(cd rust && cargo build -p chernila-backend --message-format=json) > "$tmp/services.jsonl"
backend=$(jq -er 'select(.reason == "compiler-artifact" and .target.name == "chernila-backend" and .executable != null) | .executable' "$tmp/services.jsonl")
test -x "$backend"
(cd rust && cargo test -p chernila-desk --bin chernila-desk --no-run --message-format=json) > "$tmp/build.jsonl"
bin=$(jq -er 'select(.reason == "compiler-artifact" and .target.name == "chernila-desk" and .profile.test) | .executable' "$tmp/build.jsonl")
test -x "$bin"

mkdir "$tmp/bin"
cat > "$tmp/bin/webstorm" <<'SH'
#!/bin/sh
printf '%s\n' "$0" "$PWD" "$@" >> "$HOME/launch.log"
SH
chmod +x "$tmp/bin/webstorm"
for name in goland rustrover claude codex terminator pcmanfm-qt; do
    ln -s webstorm "$tmp/bin/$name"
done
# Размеры окна независимы (у каждого своя сессия Sway и своя папка), поэтому идут параллельно; отчёт выводится по порядку.
run_size() {
    size=$1
    run="$tmp/$size"
    mkdir -m 700 "$run" "$run/home"
    printf 'output HEADLESS-1 resolution %s\nexec sh %s/check.sh\n' "$size" "$run" > "$run/sway.conf"
    cat > "$run/check.sh" <<'SH'
#!/bin/sh
set -eu
trap 'swaymsg exit >/dev/null' EXIT
if "$CHERNILA_TEST_BIN" --ignored --exact pages::workflow_tests::project_and_debt_workflows --nocapture > "$XDG_RUNTIME_DIR/test.log" 2>&1 &&
    grep -q '1 passed' "$XDG_RUNTIME_DIR/test.log"; then
    touch "$XDG_RUNTIME_DIR/passed"
fi
SH
    env -u WAYLAND_DISPLAY -u SWAYSOCK -u DISPLAY -u I3SOCK -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u DESK_DATA -u XDG_STATE_HOME -u XDG_CACHE_HOME \
        HOME="$run/home" XDG_RUNTIME_DIR="$run" PATH="$tmp/bin:$PATH" \
        CHERNILA_TEST_BACKEND="$backend" CHERNILA_TEST_SIZE="$size" CHERNILA_TEST_SHOTS="$shots" CHERNILA_TEST_BIN="$bin" \
        GTK_A11Y=none GIO_USE_VFS=local GSK_RENDERER=ngl WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
        timeout 120s dbus-run-session --config-file="$tmp/dbus.conf" sway -c "$run/sway.conf" > "$run/sway.log" 2>&1 </dev/null || true
    if [ ! -f "$run/passed" ]; then
        cat "$run/test.log" 2>/dev/null || tail -20 "$run/sway.log"
        return 1
    fi
    if grep -Ei 'Gtk-CRITICAL|Theme parser error' "$run/test.log"; then
        return 1
    fi
    echo "Сценарии проектов, подключений и долгов, $size: пройдены"
}
pids=""
for size in ${SIZES:-1920x1200 1280x800 900x700 760x600}; do
    run_size "$size" > "$tmp/report-$size.txt" 2>&1 &
    pids="$pids $!"
done
failed=0
for pid in $pids; do
    wait "$pid" || failed=1
done
for size in ${SIZES:-1920x1200 1280x800 900x700 760x600}; do
    grep -v "Failed to show notification" "$tmp/report-$size.txt" || true
done
exit "$failed"
