"""Одна карточка в настоящем окне: открыть, щёлкнуть по кнопке, набрать с клавиатуры, проверить запись.

Запускается из tests/test_ui.sh внутри скрытого sway: ui_case.py <имя>.
"""
import json
import os
import pathlib
import runpy
import signal
import subprocess
import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk  # noqa: E402

sys.dont_write_bytecode = True
SWAY = pathlib.Path(__file__).resolve().parent.parent / "sway"
HOME = pathlib.Path.home()
sys.path.insert(0, str(SWAY))


def walk(widget):
    yield widget
    if isinstance(widget, Gtk.Container):
        for child in widget.get_children():
            yield from walk(child)


def window():
    """Открытая карточка: верхнее видимое окно с наибольшим числом виджетов."""
    shown = [w for w in Gtk.Window.list_toplevels() if w.get_visible() and w.get_mapped()]
    return max(shown, key=lambda w: (hasattr(w, "opened"), sum(1 for _ in walk(w))))


def click(text):
    """Как мышью: кнопка забирает фокус и нажимается."""
    def step():
        for w in walk(card[0]):
            if isinstance(w, Gtk.Button) and w.get_mapped() and (w.get_label() or "").startswith(text):
                w.grab_focus()
                w.clicked()
                return
        raise AssertionError(f"нет кнопки «{text}»")
    return step


def focus(hint):
    def step():
        next(w for w in walk(card[0]) if isinstance(w, Gtk.Entry) and w.get_mapped()
             and hint in (w.get_placeholder_text() or "")).grab_focus()
    return step


def press(text):
    return lambda: subprocess.Popen(["wtype", "-s", "200", text, "-s", "200", "-k", "Return"])


def check(what, condition):
    def step():
        assert condition(), what
    return step


def read(path):
    try:
        return json.loads((HOME / path).read_text(encoding="utf-8"))
    except OSError:
        return []


def typed():
    widget = card[0].get_focus()
    return widget.get_text() if isinstance(widget, Gtk.Entry) else ""


tasks = lambda: [(t["title"], t["sheet"]) for t in read("Notes/tasks.json")]
work = lambda: read(".config/chernila/work.json") or {"clients": [], "entries": []}
notes = lambda: [e["note"] for e in work()["entries"]]

CASES = {
    "desk": [click("Покупки"), press("молоко"), check("дело не попало в лист", lambda: ("молоко", "Покупки") in tasks()),
             click("все"), press("хлеб"), check("после кнопки «все» ввод пропал", lambda: ("хлеб", "") in tasks())],
    "projects": [click("добавить"), press(str(HOME / "shop")),
                 check("папка не добавилась", lambda: len(read(".config/chernila/projects.json")) == 1)],
    "work": [press("Ромашка 2000"), check("контора не создана", lambda: len(work()["clients"]) == 1),
             press("правки"), check("таймер не пошёл", lambda: notes() == ["правки"]),
             click("■ стоп"), press("созвон"), check("после «стоп» ввод пропал", lambda: notes() == ["правки", "созвон"]),
             click("● Ромашка"), press("макет"), check("после выбора конторы ввод пропал", lambda: "макет" in notes())],
    "agenda": [press("звонок 15:00"), check("дело из календаря не записано", lambda: ("звонок", "") in tasks()),
               click("добавить"), press("ужин"), check("после кнопки ввод пропал", lambda: ("ужин", "") in tasks())],
    "tunnels": [click("серверы"), press("srv"), check("набор не попал в форму сервера", lambda: typed() == "srv"),
                click("туннели"), click("+ добавить"), press("база"),
                check("набор не попал в форму туннеля", lambda: typed() == "база")],
    "stickers": [click("▸ Игры"), focus("+ новый лист"), press("Книги"),
                 check("лист не создан", lambda: (HOME / "Notes/Книги").is_dir())],
    "tasks": [],
    "panel": [],
}

case, card, failed = sys.argv[1], [None], []
steps = list(CASES[case])


def next_step():
    try:
        if steps:
            steps.pop(0)()
            GLib.timeout_add(900, next_step)
        else:
            Gtk.main_quit()
    except Exception as error:  # noqa: BLE001 — любая ошибка проваливает проверку
        failed.append(str(error) or repr(error))
        Gtk.main_quit()
    return False


def opened():
    card[0] = window()
    return next_step()


def run():
    name = {"desk": "board", "agenda": "calendar", "tunnels": "tools"}.get(case, case)
    with open(pathlib.Path(os.environ["XDG_RUNTIME_DIR"]) / f"chernila-{name}.pid") as f:
        GLib.timeout_add(800, lambda: os.kill(int(f_pid), signal.SIGUSR1) and False)
        f_pid = f.read()
    GLib.timeout_add(2300, opened)
    real_main()


real_main, Gtk.main = Gtk.main, run
errors = []
sys.excepthook = lambda *info: (errors.append(info), sys.__excepthook__(*info))
sys.argv = [str(SWAY / f"{case}.py")]
runpy.run_path(sys.argv[0], run_name="__main__")
if errors:
    failed.append("ошибка в программе, см. выше")
print(f"{case}: " + ("; ".join(failed) if failed else "ok"))
