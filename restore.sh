#!/bin/sh
# Возвращает настройки, которые были до первой установки
set -eu
cfg=$HOME/.config
bak=$HOME/.config-backup-chernila
[ -d "$bak" ] || { echo "Копии $bak нет" >&2; exit 1; }

for f in sway/config sway/config.d/99-zz-chernila.conf sway/definitions.d/99-zz-chernila.conf sway/themes/chernila-ink/theme.conf \
         sway/themes/chernila-paper/theme.conf waybar/style.css waybar/config.jsonc waybar/chernila-tray.jsonc sway/chernila/power.sh sway/chernila/autobright.sh sway/chernila/board.sh sway/chernila/network.sh sway/chernila/stickers.py sway/chernila/panel.py sway/chernila/tunnels.py sway/chernila/tasks.py sway/chernila/desk.py sway/chernila/drawer.py sway/chernila/servers.py sway/chernila/projects.py sway/chernila/agenda.py sway/chernila/work.py sway/chernila/workdata.py mako/config gtk-4.0/gtk.css btop/btop.conf btop/themes/chernila.theme sway/chernila/numbers.sh sway/chernila/icons/happ.png sway/chernila/icons/telegram.png sway/chernila/icons/flameshot.png nwg-wrapper/help.sh nwg-wrapper/style.css rofi/config.rasi terminator/config foot/foot-theme.ini lxqt/lxqt.conf qt6ct/qt6ct.conf qt6ct/colors/chernila.conf wlsunset/config flameshot/flameshot.ini zathura/zathurarc gtklock/config.ini gtklock/layout.ui gtklock/style.css; do
    if [ -e "$bak/$f" ]; then cp -a "$bak/$f" "$cfg/$f"; else rm -f "$cfg/$f"; fi
done
if [ -e "$bak/help-was-shown" ]; then rm -f "$HOME/.local/help_disabled"; fi
rm -rf "${cfg:?}/sway/chernila/desk-app"  # до цикла: иначе папку chernila не убрать
for d in gtk-4.0 btop/themes btop mako zathura flameshot gtklock wlsunset sway/chernila/icons sway/themes/chernila-ink sway/themes/chernila-paper sway/themes sway/chernila sway/config.d sway/definitions.d terminator foot lxqt nwg-wrapper qt6ct/colors qt6ct rofi waybar; do
    [ -d "$bak/$d" ] || rmdir "$cfg/$d" 2>/dev/null || true  # что было до нас, остаётся
done
rm -rf "$HOME/.local/share/icons/chernila-folders" "$HOME/.themes/chernila-ink"
mv "$bak" "$bak.restored-$(date +%Y%m%d-%H%M%S)"

[ -n "${NO_RELOAD:-}" ] || { swaymsg reload; systemctl --user restart waybar; systemctl --user try-restart mako; }
echo "Старые настройки возвращены"

if [ -z "${NO_RELOAD:-}" ] && command -v rnote >/dev/null; then
    for k in color-scheme active-stroke-color document-config-preset engine-config workspace-list \
             colorpicker-color-1 colorpicker-color-2 colorpicker-color-4 colorpicker-color-5 \
             colorpicker-color-6 colorpicker-color-7 colorpicker-color-8 colorpicker-color-9; do
        gsettings reset com.github.flxzt.rnote "$k"
    done
fi
[ -n "${NO_RELOAD:-}" ] || pkill -f '^[^ ]*(python3 [^ ]*sway/chernila/(stickers|panel|tunnels|tasks|desk|projects|agenda|work)\.py|sway/chernila/desk-app/(chernila-desk|app\.py))' || true
