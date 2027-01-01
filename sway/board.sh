#!/bin/sh
# Super+O: показать или спрятать доску
if swaymsg -t get_tree | grep -q '"com.github.flxzt.rnote"'; then
    exec swaymsg '[app_id="com.github.flxzt.rnote"] scratchpad show'
fi
# Без загрузчика SVG (gdk-pixbuf2-noglycin) Rnote падает на своих курсорах:
# подменяем их PNG-копиями только для этого запуска.
res=/com/github/flxzt/rnote/icons/scalable/actions
dir="${XDG_CACHE_HOME:-$HOME/.cache}/chernila-rnote"
if command -v rsvg-convert >/dev/null; then
    mkdir -p "$dir"
    for name in $(grep -ao 'cursor-[a-z]*-[a-z]*' /usr/bin/rnote | sort -u) cursor-crosshair cursor-invisible; do
        r=3; [ "$name" = cursor-invisible ] && r=0
        [ -f "$dir/$name.svg" ] || printf '<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle cx="16" cy="16" r="%s" fill="#da702c" stroke="none"/></svg>' $r |
            rsvg-convert -o "$dir/$name.svg"
    done
    export G_RESOURCE_OVERLAYS="$res=$dir"
fi
# Rnote по умолчанию пишет чёрным: на тёмном холсте заменяем чёрный на кремовый
s=com.github.flxzt.rnote
if [ "$(gsettings get $s color-scheme)" = "'force-dark'" ]; then
    old=$(gsettings get $s engine-config)
    new=$(printf '%s' "$old" | sed -E 's/"(stroke_color|color)":\{"r":0\.0,"g":0\.0,"b":0\.0,"a":1\.0\}/"\1":{"r":0.808,"g":0.804,"b":0.765,"a":1.0}/g')
    [ "$old" = "$new" ] || gsettings set $s engine-config "$new"
fi
exec rnote
