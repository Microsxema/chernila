#!/bin/sh
# Использование: ./install.sh            тема и приложение «Рабочий стол»
#                ./install.sh --widgets  тема и прежние отдельные карточки
set -eu
desk=app
case ${1:-} in
    "") ;;
    --widgets) desk=widgets ;;
    *) echo "Неизвестный ключ: $1" >&2; exit 1 ;;
esac
src=$(cd "$(dirname "$0")" && pwd)
cfg=$HOME/.config
bak=$HOME/.config-backup-chernila

# проверяем заранее, чтобы установка не оборвалась на середине
for p in python3 rsvg-convert swaymsg; do
    command -v "$p" >/dev/null || { echo "Нет программы $p" >&2; exit 1; }
done
python3 -c 'import gi; gi.require_version("Gtk", "3.0"); gi.require_version("GtkLayerShell", "0.1")' 2>/dev/null ||
    { echo "Нужны python-gobject, gtk3 и gtk-layer-shell" >&2; exit 1; }
[ "$desk" = widgets ] || python3 -c 'import gi; gi.require_version("WebKit2", "4.1")' 2>/dev/null ||
    { echo "Нужен webkit2gtk-4.1 (или ./install.sh --widgets)" >&2; exit 1; }

[ -f "$cfg/sway/config" ] || { echo "Нет $cfg/sway/config" >&2; exit 1; }
grep -q '^set \$theme ' "$cfg/sway/config" || { echo "В sway/config нет строки 'set \$theme'" >&2; exit 1; }

# копия делается один раз, чтобы повторный запуск не затёр исходные настройки
if [ ! -d "$bak" ]; then
    mkdir "$bak.tmp"
    for d in sway waybar rofi terminator; do
        if [ -d "$cfg/$d" ]; then cp -a "$cfg/$d" "$bak.tmp/"; fi
    done
    mv "$bak.tmp" "$bak"
fi

# keep ПАПКА ПРОВЕРКА…: копирует настройки один раз — при первой встрече и только если они ещё не наши
keep() {
    name=$1; shift
    [ ! -e "$bak/.seen/$name" ] || return 0
    if [ ! -e "$bak/$name" ] && [ -d "$cfg/$name" ] && ! "$@"; then cp -a "$cfg/$name" "$bak/"; fi
    mkdir -p "$bak/.seen"
    touch "$bak/.seen/$name"
}

keep nwg-wrapper grep -qs chernila "$cfg/nwg-wrapper/help.sh"
mkdir -p "$cfg/sway/themes" "$cfg/sway/config.d" "$cfg/sway/chernila" "$cfg/waybar" "$cfg/rofi" "$cfg/terminator"
keep foot grep -qs chernila "$cfg/foot/foot-theme.ini"
keep lxqt grep -qs chernila "$cfg/lxqt/lxqt.conf"
mkdir -p "$cfg/lxqt"
cp "$src/lxqt/lxqt.ink.conf" "$cfg/lxqt/lxqt.conf"
keep wlsunset grep -qs chernila "$cfg/wlsunset/config"
mkdir -p "$cfg/wlsunset"
cp "$src/wlsunset/config" "$cfg/wlsunset/config"
"$src/lxqt/folders.sh"
keep qt6ct test -e "$cfg/qt6ct/colors/chernila.conf"
"$src/qt6ct/apply.sh"
mkdir -p "$cfg/foot"
cp "$src/foot/foot-theme.ink.ini" "$cfg/foot/foot-theme.ini"
mkdir -p "$cfg/nwg-wrapper"
cp "$src/nwg/help.sh" "$src/nwg/style.css" "$cfg/nwg-wrapper/"
cp "$src/sway/autobright.sh" "$src/sway/power.sh" "$src/sway/board.sh" "$src/sway/network.sh" "$src/sway/numbers.sh" "$src/sway/stickers.py" "$src/sway/panel.py" "$src/sway/tunnels.py" "$src/sway/tasks.py" "$src/sway/desk.py" "$src/sway/drawer.py" "$src/sway/servers.py" "$src/sway/projects.py" "$src/sway/agenda.py" "$src/sway/work.py" "$src/sway/workdata.py" "$cfg/sway/chernila/"
mkdir -p "$cfg/sway/chernila/icons"
for n in happ telegram flameshot; do
    rsvg-convert -w 64 -h 64 "$src/icons/$n.svg" -o "$cfg/sway/chernila/icons/$n.png"
done
sed "s|\$HOME/|$HOME/|g" "$src/waybar/config.jsonc" > "$cfg/waybar/config.jsonc"
# замены значков трея — твои: существующий файл не трогаем
[ -e "$cfg/waybar/chernila-tray.jsonc" ] || sed "s|\$HOME/|$HOME/|g" "$src/waybar/chernila-tray.jsonc" > "$cfg/waybar/chernila-tray.jsonc"
cp -r "$src/themes/chernila-ink" "$cfg/sway/themes/"
rm -rf "$cfg/sway/themes/chernila-paper"  # светлый вариант из прежних версий
if [ "$desk" = app ]; then
    part=desk-app.conf
    rm -rf "${cfg:?}/sway/chernila/desk-app"
    mkdir -p "$cfg/sway/chernila/desk-app/ui"
    cp "$src/desk/app.py" "$src/desk/store.py" "$src/desk/system.py" "$cfg/sway/chernila/desk-app/"
    cp "$src/desk/ui/index.html" "$src/desk/ui/app.js" "$src/desk/ui/pages.js" "$src/desk/ui/style.css" \
        "$cfg/sway/chernila/desk-app/ui/"
    chmod +x "$cfg/sway/chernila/desk-app/app.py"
    # карточка клавиш легла бы поверх стола; Super+? возвращает её
    if [ ! -e "$HOME/.local/help_disabled" ]; then
        mkdir -p "$HOME/.local"
        touch "$HOME/.local/help_disabled" "$bak/help-was-shown"
    fi
    old='(stickers|panel|tunnels|tasks|desk|projects|agenda|work)\.py'
else
    part=widgets.conf
    old='desk-app/app\.py'
    # что записано в приложении, отдаём карточкам; прежние файлы откладываем
    data=$(PYTHONDONTWRITEBYTECODE=1 python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); import store; print(store.data_root())' "$src/desk")
    for f in projects.json servers.json tunnels.json work.json; do
        [ -f "$data/$f" ] || continue
        mkdir -p "$cfg/chernila"
        if [ -f "$cfg/chernila/$f" ]; then cp -p "$cfg/chernila/$f" "$cfg/chernila/$f.before-widgets"; fi
        cp -p "$data/$f" "$cfg/chernila/$f"
    done
fi
cat "$src/sway/99-zz-chernila.conf" "$src/sway/$part" > "$cfg/sway/config.d/99-zz-chernila.conf"
mkdir -p "$cfg/sway/definitions.d"
cp "$src/sway/definitions.conf" "$cfg/sway/definitions.d/99-zz-chernila.conf"
keep gtklock grep -qs chernila "$cfg/gtklock/style.css"
mkdir -p "$cfg/gtklock"
cp "$src/gtklock/layout.ui" "$cfg/gtklock/layout.ui"
cp "$src/gtklock/config.ini" "$cfg/gtklock/config.ini"
printf 'layout=%s\n' "$cfg/gtklock/layout.ui" >> "$cfg/gtklock/config.ini"
cp "$src/gtklock/style.ink.css" "$cfg/gtklock/style.css"
cp "$src/waybar/style.ink.css" "$cfg/waybar/style.css"
cp "$src/rofi/config.ink.rasi" "$cfg/rofi/config.rasi"
cp "$src/terminator/config.ink" "$cfg/terminator/config"
sed -i "s|^set \$theme .*|set \$theme \$HOME/.config/sway/themes/chernila-ink|" "$cfg/sway/config"

keep flameshot grep -qsE '^uiColor=#(da702c|bc5215)' "$cfg/flameshot/flameshot.ini"
"$src/flameshot/apply.sh"

keep zathura grep -qs chernila "$cfg/zathura/zathurarc"
mkdir -p "$cfg/zathura"
cp "$src/zathura/zathurarc" "$cfg/zathura/zathurarc"
"$src/obsidian/apply.sh"

keep mako grep -qs chernila "$cfg/mako/config"
mkdir -p "$cfg/mako"
cp "$src/mako/config" "$cfg/mako/config"

keep btop test -e "$cfg/btop/themes/chernila.theme"
"$src/btop/apply.sh"

# GTK-тема в наших цветах вместо бирюзовой Matcha; GTK4 читает её через ~/.config/gtk-4.0/gtk.css
if [ -d /usr/share/themes/Matcha-dark-sea ]; then
    if [ ! -e "$bak/.seen/gtk-4.0" ] && [ -f "$cfg/gtk-4.0/gtk.css" ] && ! grep -qs chernila "$cfg/gtk-4.0/gtk.css"; then
        mkdir -p "$bak/gtk-4.0"
        cp -a "$cfg/gtk-4.0/gtk.css" "$bak/gtk-4.0/"
    fi
    mkdir -p "$bak/.seen"
    touch "$bak/.seen/gtk-4.0"
    python3 "$src/gtk/build.py"
    mkdir -p "$cfg/gtk-4.0"
    printf '/* chernila */\n@import url("file://%s/.themes/chernila-ink/gtk-4.0/gtk.css");\n' "$HOME" > "$cfg/gtk-4.0/gtk.css"
fi

# настройки доски лежат в dconf, а не в файлах
if [ -z "${NO_RELOAD:-}" ] && command -v rnote >/dev/null; then "$src/rnote/apply.sh"; fi

# прежний стол останавливаем, иначе он останется поверх нового
[ -n "${NO_RELOAD:-}" ] || pkill -f "^[^ ]*python3 [^ ]*sway/chernila/$old" || true

[ -n "${NO_RELOAD:-}" ] || { swaymsg reload; systemctl --user restart waybar; systemctl --user try-restart mako; }
echo "Готово: chernila. Копия старых настроек: $bak"
