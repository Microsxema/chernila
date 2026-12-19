#!/bin/sh
# делает ~/Notes хранилищем Obsidian в цветах темы; существующее не перезаписывает
set -eu
src=$(cd "$(dirname "$0")" && pwd)
vault="$HOME/Notes"
mkdir -p "$vault/.obsidian/snippets" "$vault/Алгоритмы" "$vault/Работа" "$vault/Идеи"
cp "$src/chernila.css" "$vault/.obsidian/snippets/chernila.css"
mkdir -p "$vault/.obsidian/themes/chernila"
cp "$src/chernila.css" "$vault/.obsidian/themes/chernila/theme.css"
printf '{ "name": "chernila", "version": "1.0.0", "minAppVersion": "1.0.0", "author": "Microsxema" }\n' \
    > "$vault/.obsidian/themes/chernila/manifest.json"
[ -f "$vault/.obsidian/appearance.json" ] ||
    printf '{ "theme": "obsidian", "accentColor": "#da702c", "enabledCssSnippets": ["chernila"] }\n' > "$vault/.obsidian/appearance.json"
[ -f "$vault/Алгоритмы/Сортировка вставками.md" ] || cp "$src/example.md" "$vault/Алгоритмы/Сортировка вставками.md"
