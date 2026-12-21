#!/bin/sh
# Кнопка авто-яркости (служба wluma). «toggle» переключает, без аргумента — состояние для waybar.
if [ "${1:-}" = toggle ]; then
    if systemctl --user is-active --quiet wluma; then
        systemctl --user disable --now wluma
    else
        systemctl --user enable --now wluma
    fi
    pkill -U "$(id -u)" -RTMIN+9 -x waybar
    exit 0
fi
command -v wluma >/dev/null || exit 0
if systemctl --user is-active --quiet wluma; then
    echo '{"alt":"on","class":"on","tooltip":"авто-яркость включена"}'
else
    echo '{"alt":"off","class":"off","tooltip":"авто-яркость выключена"}'
fi
