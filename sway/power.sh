#!/bin/bash
# Меню выключения: крупные значки. Порядок: блокировка, сон, гибернация,
# перезагрузка, выключение, выход из Sway.
wall=${1:-#1c1b1a}
fg="#cecdc3"; sel="#da702c"
choice=$(printf '\uf023\n\uf236\n\uf2db\n\uf01e\n\uf011\n\uf08b\n' | rofi -dmenu -format i -no-custom -p "" -theme-str "
window   { fullscreen: true; background-color: $wall; }
mainbox  { padding: 38% 5% 0; children: [ listview ]; }
listview { columns: 6; lines: 1; flow: horizontal; }
element  { padding: 20px; text-color: $fg; }
element-text { font: \"JetBrainsMono NF 80\"; horizontal-align: 0.5; text-color: inherit; }
element selected { text-color: $sel; }
") || exit 0
# shellcheck disable=SC2016  # $purge_cliphist раскрывает sway, не shell
case $choice in [345]) swaymsg 'exec $purge_cliphist' >/dev/null ;; esac
case $choice in
    0) exec /usr/share/sway/scripts/lock.sh ;;
    1) exec systemctl sleep ;;
    2) exec systemctl hibernate ;;
    3) exec systemctl reboot ;;
    4) exec systemctl poweroff ;;
    5) exec swaymsg exit ;;
esac
