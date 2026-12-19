#!/bin/sh
# цвета Flameshot; apply.sh ink|paper. Остальные настройки не трогаем.
set -eu
f="$HOME/.config/flameshot/flameshot.ini"
if [ "$1" = paper ]; then ui='#bc5215'; contrast='#100f0f'; else ui='#da702c'; contrast='#282726'; fi
mkdir -p "${f%/*}"
[ -f "$f" ] || printf '[General]\n' > "$f"
grep -q '^\[General\]' "$f" || printf '[General]\n' >> "$f"
for line in "uiColor=$ui" "contrastUiColor=$contrast" \
            'userColors=picker, #d14d41, #da702c, #d0a215, #879a39, #3aa99f, #4385be, #8b7ec8, #ce5d97, #fffcf0, #100f0f'; do
    key=${line%%=*}
    if grep -q "^$key=" "$f"; then sed -i "s|^$key=.*|$line|" "$f"; else sed -i "/^\[General\]/a $line" "$f"; fi
done
