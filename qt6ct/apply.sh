#!/bin/sh
# Цвета и значки для обычных Qt-программ (файловый менеджер и другие).
# Шрифты и прочие настройки qt6ct не трогаются.
set -eu
variant=$1
src=$(cd "$(dirname "$0")" && pwd)
dir=$HOME/.config/qt6ct
conf=$dir/qt6ct.conf
mkdir -p "$dir/colors"
cp "$src/$variant.conf" "$dir/colors/chernila.conf"
[ -f "$conf" ] || printf '[Appearance]\n' > "$conf"
if [ "$variant" = ink ]; then icons=chernila-folders; else icons=Papirus-Light-Maia; fi
for kv in "color_scheme_path=$dir/colors/chernila.conf" custom_palette=true "icon_theme=$icons" style=Fusion; do
    key=${kv%%=*}
    if grep -q "^$key=" "$conf"; then sed -i "s|^$key=.*|$kv|" "$conf"
    else sed -i "s|^\[Appearance\]\$|&\n$kv|" "$conf"; fi
done
