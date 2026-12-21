#!/bin/sh
# chernila: карточка клавиш в левом нижнем углу; Super+? прячет и возвращает
chip() { printf '<span background="#403e3c" foreground="#fffcf0"> %s </span>' "$1"; }
head() { printf '\n<span foreground="#878580" size="small" letter_spacing="1500">%s</span>\n' "$1"; }
# row ОТСТУП ОПИСАНИЕ КЛАВИША… — отступ выравнивает описания в столбик
row() {
    pad=$1; text=$2; shift 2; sep=
    for k in "$@"; do printf '%s' "$sep"; chip "$k"; sep=' '; done
    printf '%s<span foreground="#b7b5ac">%s</span>\n' "$pad" "$text"
}
gap() { printf '<span size="4000"> </span>\n'; }
# row, но с воздухом между строками
key() { row "$@"; gap; }

printf '<span foreground="#da702c" size="x-large"><b>chernila</b></span>  <span foreground="#878580">клавиши</span>\n'
head "ПРОГРАММЫ"
key "      " "терминал"       "Super" "Enter"
key "          " "меню программ"  "Super" "D"
key "  " "закрыть окно"   "Super" "Shift" "Q"
head "ОКНА И СТОЛЫ"
key "          " "на весь экран"  "Super" "F"
key "        " "рабочий стол"   "Super" "1…5"
key "      " "отступы"        "Super" "X" "Z"
key "          " "доска для рисунков" "Super" "O"
key "          " "поиск по всему" "Super" "I"
key "          " "стол поверх окон" "Super" "ё"
key "      " "снимок в стикер" "Super" "Print"
head "СИСТЕМА"
key "              " "снимок экрана"  "Print"
key "  " "выключение"     "Super" "Shift" "E"
row "          " "скрыть эту карточку" "Super" "?"
