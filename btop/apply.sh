#!/bin/sh
# Ставит тему btop. btop при выходе переписывает свои настройки: запущенному выбрать тему в меню.
set -eu
src=$(cd "$(dirname "$0")" && pwd)
dir=$HOME/.config/btop
mkdir -p "$dir/themes"
cp "$src/chernila.theme" "$dir/themes/chernila.theme"
[ -f "$dir/btop.conf" ] || : > "$dir/btop.conf"
if grep -q '^color_theme *=' "$dir/btop.conf"; then
    sed -i 's|^color_theme *=.*|color_theme = "chernila"|' "$dir/btop.conf"
else
    echo 'color_theme = "chernila"' >> "$dir/btop.conf"
fi
