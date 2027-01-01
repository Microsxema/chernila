#!/bin/sh
# Замер ресурсов запущенного «Рабочего стола» и его служб: память, процессор в покое, потоки, открытые файлы.
# Только чтение из /proc. Использование: sh tests/measure_resources.sh [секунды, по умолчанию 10]
set -eu
secs=${1:-10}
tick=$(getconf CLK_TCK)

# «имя PID» для окна и его дочерних служб (по имени исполняемого файла и аргументу роли)
list() {
    for pid in $(pgrep -x chernila-desk) $(pgrep -f "chernila-backend (data|git|system|events) "); do
        [ -r "/proc/$pid/stat" ] || continue
        role=$(tr '\0' ' ' < "/proc/$pid/cmdline" | awk '{ if ($0 ~ /chernila-backend/) print $2; else print "desk" }')
        echo "$role $pid"
    done
}
cpu() { awk '{ print $14 + $15 }' "/proc/$1/stat"; }

before=$(list | while read -r role pid; do echo "$role $pid $(cpu "$pid")"; done)
sleep "$secs"
printf '%-8s %7s %9s %8s %7s %6s\n' служба PID "RSS, МБ" "CPU, %" потоки файлы
echo "$before" | while read -r role pid start; do
    [ -r "/proc/$pid/stat" ] || continue
    end=$(cpu "$pid")
    rss=$(awk '/VmRSS/ { printf "%.1f", $2 / 1024 }' "/proc/$pid/status")
    threads=$(awk '/Threads/ { print $2 }' "/proc/$pid/status")
    files=$(ls "/proc/$pid/fd" 2>/dev/null | wc -l)
    load=$(awk -v d=$((end - start)) -v t="$tick" -v s="$secs" 'BEGIN { printf "%.2f", d / t / s * 100 }')
    printf '%-8s %7s %9s %8s %7s %6s\n' "$role" "$pid" "$rss" "$load" "$threads" "$files"
done
