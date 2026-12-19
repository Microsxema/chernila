#!/bin/sh
# Рабочие столы только с номерами: останавливает значки (sworkstyle)
sleep 2
systemctl --user stop sworkstyle 2>/dev/null
swaymsg -t get_workspaces | jq -r '.[].name | select(test("^[0-9]+:"))' |
while IFS= read -r name; do
    swaymsg "rename workspace \"$name\" to ${name%%:*}"
done
