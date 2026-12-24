#!/usr/bin/env python3
"""«Рабочий стол» мышью и клавиатурой. Запускается внутри скрытого sway (tests/test_ui_desk.sh)."""
import json
import os
import pathlib
import signal
import subprocess
import sys
import time

sys.dont_write_bytecode = True
REPO = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO / "desk"))
sys.path.insert(0, str(REPO / "tests"))
import pointer  # noqa: E402
import store  # noqa: E402

HOME = pathlib.Path.home()
DATA = HOME / "Desk"
SHOTS = pathlib.Path(os.environ.get("SHOTS") or HOME)
# DESK_BIN=путь — проверить оболочку на Rust вместо desk/app.py (те же сценарии)
APP = [os.environ["DESK_BIN"]] if os.environ.get("DESK_BIN") else [sys.executable, str(REPO / "desk/app.py")]
if os.environ.get("DESK_BIN"):
    os.environ["CHERNILA_UI"] = str(REPO / "desk/ui")


def run(*args):
    subprocess.run(args, check=True, stdout=subprocess.DEVNULL)


def click(x, y):
    mouse.move(x, y)
    mouse.press(True)
    mouse.press(False)
    time.sleep(0.5)


def drag(x, y, to_x, to_y):
    mouse.move(x, y)
    mouse.press(True)
    for step in range(1, 7):
        mouse.move(x + (to_x - x) * step // 6, y + (to_y - y) * step // 6)
    mouse.press(False)
    time.sleep(0.7)


def keys(*args):
    run("wtype", "-s", "300", "-d", "15", *args)
    time.sleep(0.7)


def shot(name):
    run("grim", str(SHOTS / f"{name}.png"))


def wait(what, check):
    for _ in range(30):
        try:
            if check():
                print("  есть:", what)
                return
        except (OSError, ValueError, KeyError, IndexError):
            pass
        time.sleep(0.2)
    shot("fail")
    raise AssertionError(what)


desk = store.Store(DATA)
space = desk.spaces()[0]["id"]
desk.add_task(space, "поправить корзину сегодня 18:00 #сайт")
note = desk.add_note(space, "Созвон", "- [ ] корзина до пятницы\n- [x] макет\n\n```\nssh stage\n```\n")
desk.add_wish("монитор", "thing", 30000)
desk.update_wish(desk.add_wish("Бумажный флот", "nintendo")["id"], state="done")
desk.place(space, "tasks", [20, 20, 780, 420])
desk.place(space, f"note:{note}", [20, 470, 250, 220])
picture = HOME / "picture.png"
(HOME / "p.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" width="400" height="500">'
                            '<rect width="400" height="500" fill="#35618a"/><circle cx="200" cy="220" r="110" fill="#fffcf0"/></svg>')
run("rsvg-convert", str(HOME / "p.svg"), "-o", str(picture))
remote = HOME / "remote.git"
run("git", "init", "-q", "--bare", "-b", "main", str(remote))

folder = DATA / "spaces" / space
tasks = lambda: desk.tasks(space)
canvas = lambda: desk.canvas(space)
text = lambda: (folder / "notes" / f"{note}.md").read_text(encoding="utf-8")

log = open(SHOTS / "app.log", "w")
app = subprocess.Popen(APP, stdout=log, stderr=log)
try:
    time.sleep(4)
    mouse = pointer.Pointer()
    shot("1-overview")

    click(600, 138)
    keys("отчёт завтра 10:00", "-k", "Return")
    wait("дело из строки записи", lambda: any(t["title"] == "отчёт" and t["due"].endswith("10:00") for t in tasks()))

    drag(474, 293, 727, 450)
    wait("дело перетащено в «в работе»", lambda: any(t["column"] == "doing" for t in tasks()))

    drag(420, 665, 720, 765)
    wait("заметка передвинута по холсту", lambda: canvas()[f"note:{note}"][:2] == [320, 570])

    drag(1110, 605, 1110, 565)
    wait("карточка дел уменьшена", lambda: canvas()["tasks"][3] == 380)

    click(478, 83)
    shot("2-notes")
    click(700, 300)
    subprocess.run(["wl-copy", "-t", "image/png"], input=picture.read_bytes(), check=True)
    keys("-M", "ctrl", "-k", "v", "-m", "ctrl")
    wait("снимок вставлен в заметку", lambda: "](img/" in text())
    shot("3-note-image")

    click(83, 975)
    keys("-M", "ctrl", "-k", "v", "-m", "ctrl")
    wait("желание с картинкой из буфера", lambda: len(desk.wishes()) == 3 and desk.wishes()[2]["image"])
    keys("Остров маяков", "-k", "Tab", "4599", "-k", "Return")
    wait("название и цена сохранены по Enter",
         lambda: desk.wishes()[2]["title"] == "Остров маяков" and desk.wishes()[2]["price"] == 4599)
    shot("4-wish")

    keys("-M", "ctrl", "-k", "k", "-m", "ctrl")
    keys("корзин")
    shot("5-search")
    keys("-k", "Return")
    shot("6-task")
    keys("-k", "Escape")

    click(100, 1078)
    shot("7-settings")
    store.Sync(DATA).set_remote(str(remote))
    click(1810, 34)
    wait("отправлено в репозиторий", lambda: subprocess.run(
        ["git", "-C", str(remote), "rev-parse", "main"], capture_output=True).returncode == 0)
    time.sleep(1)
    shot("8-pushed")
    assert app.poll() is None, "приложение упало"
    app.kill()
    app.wait()

    # снимок области: вместо мыши выделение отдаёт подставной slurp
    fake = HOME / "bin"
    fake.mkdir(exist_ok=True)
    (fake / "slurp").write_text("#!/bin/sh\necho '0,0 300x200'\n")
    (fake / "slurp").chmod(0o755)
    subprocess.run(APP + ["--shot"], check=True,
                   env=dict(os.environ, PATH=f"{fake}:{os.environ['PATH']}"), stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL, timeout=30)
    wait("снимок области стал стикером", lambda: desk.stickers(space)[-1]["image"].endswith(".png"))

    # остальные страницы: кнопки нажимает сценарий внутри приложения
    (HOME / "work").mkdir(exist_ok=True)
    app = subprocess.Popen(APP + ["--test", str(REPO / "tests/desk_pages.js")],
                           stdout=subprocess.PIPE, stderr=log, text=True)
    for line in app.stdout:
        line = line.strip()
        if line.startswith("test:shot:"):
            shot(line[10:])
            continue
        assert line == "test:ok", line
        print("  есть: страницы проектов, серверов, часов, системы, календарь")
        break
    else:
        raise AssertionError("приложение закрылось раньше времени")
    assert (DATA / "work.json").exists() and (DATA / "tunnels.json").exists()
    app.kill()
    app.wait()

    # поднятый стол всегда можно убрать: Esc, другой рабочий стол, новое окно
    trace = SHOTS / "layer.log"
    app = subprocess.Popen(APP, stdout=subprocess.DEVNULL,
                           stderr=open(trace, "w"), env=dict(os.environ, WAYLAND_DEBUG="1"))
    time.sleep(4)
    layers = lambda: [line.rsplit("set_layer(", 1)[1][0] for line in trace.read_text().splitlines()
                      if "set_layer(" in line]
    app.send_signal(signal.SIGHUP)
    wait("поиск поднял стол", lambda: layers() == ["2"])
    shot("16-raised")
    keys("-k", "Escape")
    wait("один Esc опустил", lambda: layers() == ["2", "1"])
    app.send_signal(signal.SIGUSR2)
    wait("поднят клавишей", lambda: layers() == ["2", "1", "2"])
    run("swaymsg", "workspace", "number", "2")
    wait("другой стол опустил", lambda: layers() == ["2", "1", "2", "1"])
    app.send_signal(signal.SIGUSR2)
    wait("поднят снова", lambda: layers()[-1] == "2")
    run("swaymsg", "exec", "foot sleep 20")
    wait("новое окно опустило", lambda: layers()[-1] == "1" and len(layers()) == 6)
    trace.unlink()
    print("desk-app: ok")
finally:
    app.kill()
