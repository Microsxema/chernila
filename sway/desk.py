#!/usr/bin/env python3
"""Спокойный рабочий стол: часы, сигналы о срочном, док, доска дел и поиск по всему.

Аргументы: цвета фона, подписей, текста и акцента.
SIGHUP открывает поиск (SIGUSR1/2 заняты ящиком «дела»).
"""
import datetime
import fcntl
import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
import uuid

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
sys.dont_write_bytecode = True
import drawer  # noqa: E402
import projects  # noqa: E402
import servers  # noqa: E402
import tunnels
import workdata  # noqa: E402

NOTES = pathlib.Path.home() / "Notes"
BOARD = NOTES / "tasks.json"
COLUMNS = [("todo", "надо"), ("doing", "делаю"), ("done", "готово")]
DRAWERS = ["board", "projects", "tasks", "tools", "panel", "stickers", "calendar", "work"]
DAYS = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"]
MONTHS = "января февраля марта апреля мая июня июля августа сентября октября ноября декабря".split()
RED, YELLOW = 2, 1


def parse_task(text, now):
    """«ответить Ане #работа 22:30», «отчёт #работа 25.12 10:00» -> название, теги, срок."""
    tags = [t.lower() for t in re.findall(r"(?<!\S)#([\w-]+)", text)]
    text = re.sub(r"(?<!\S)#[\w-]+", "", text)
    due = ""
    match = re.search(r"(?<!\S)(?:(\d{1,2})\.(\d{1,2})\s+)?(\d{1,2}):(\d{2})(?!\S)", text)
    if match:
        day, month, hour, minute = (int(v) if v else None for v in match.groups())
        try:
            when = now.replace(hour=hour, minute=minute, second=0, microsecond=0)
            if day:
                when = when.replace(month=month, day=day)
                if when < now - datetime.timedelta(days=180):
                    when = when.replace(year=when.year + 1)
            due = when.isoformat(timespec="minutes")
            text = text[:match.start()] + text[match.end():]
        except ValueError:
            pass  # «99:99» — это не срок, оставляем в названии
    return {"title": " ".join(text.split()), "tags": tags, "due": due}


def load_board():
    try:
        return [{"id": str(t["id"]), "title": str(t["title"]), "tags": [str(x) for x in t["tags"]],
                 "due": str(t["due"]), "column": str(t["column"]), "sheet": str(t.get("sheet", ""))}
                for t in json.loads(BOARD.read_text(encoding="utf-8"))]
    except FileNotFoundError:
        return []
    except (ValueError, KeyError, TypeError):
        BOARD.rename(BOARD.with_suffix(".broken"))
        return []


def save_board(items):
    NOTES.mkdir(exist_ok=True)
    tmp = BOARD.with_suffix(".tmp")
    tmp.write_text(json.dumps(items, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, BOARD)


def sheets(tasks=()):
    """Листы общие для дел, стикеров и заметок: это папки в ~/Notes."""
    found = set(t["sheet"] for t in tasks if t["sheet"])
    if NOTES.is_dir():
        found |= {p.name for p in NOTES.iterdir() if p.is_dir() and p.name != "images" and not p.name.startswith(".")}
    return sorted(found)


def due_text(due, now):
    when = datetime.datetime.fromisoformat(due)
    return when.strftime("%H:%M" if when.date() == now.date() else "%d.%m %H:%M")


def output(*args):
    try:
        return subprocess.run(args, capture_output=True, text=True, timeout=10).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def read_system():
    """Медленная часть проверок: выполняется в отдельном потоке."""
    state = {"battery": None, "temp": None, "disk": shutil.disk_usage(pathlib.Path.home()).free}
    for bat in pathlib.Path("/sys/class/power_supply").glob("BAT*"):
        try:
            state["battery"] = (int((bat / "capacity").read_text()), (bat / "status").read_text().strip())
        except (OSError, ValueError):
            pass
    for zone in pathlib.Path("/sys/class/thermal").glob("thermal_zone*"):
        try:
            if (zone / "type").read_text().strip() == "x86_pkg_temp":
                state["temp"] = int((zone / "temp").read_text()) // 1000
        except (OSError, ValueError):
            pass
    state["tunnels"] = [(t, *tunnels.status(t)) for t in tunnels.load()]
    state["failed"] = [(scope, line.split()[0]) for scope in ("--system", "--user")
                       for line in output("systemctl", scope, "--failed", "--plain", "--no-legend").splitlines()
                       if line.split() and not line.startswith("chernila-tunnel-")]
    return state


def signals(tasks, state, now):
    """[(уровень, ключ, название, пояснение, вид)] — красные первыми."""
    found = []
    for t in tasks:
        if not t["due"] or t["column"] == "done":
            continue
        minutes = (datetime.datetime.fromisoformat(t["due"]) - now).total_seconds() / 60
        if minutes <= 0:
            found.append((RED, "task:" + t["id"], t["title"], f"срок был в {due_text(t['due'], now)}", ("task", t)))
        elif minutes <= 60:
            found.append((YELLOW, "task:" + t["id"], t["title"], f"через {int(minutes) + 1} мин", ("task", t)))
    battery = state.get("battery")
    if battery and battery[1] == "Discharging" and battery[0] <= 20:
        found.append((RED if battery[0] <= 8 else YELLOW, "battery", f"батарея {battery[0]}%",
                      "зарядка не подключена", ("battery", None)))
    free = state.get("disk")
    if free is not None and free < 15 * 2**30:
        found.append((RED if free < 5 * 2**30 else YELLOW, "disk", "диск почти полон",
                      f"свободно {free / 2**30:.1f} ГБ", ("disk", None)))
    for tunnel, kind, text in state.get("tunnels", []):
        if kind in ("error", "wait"):
            found.append((RED if kind == "error" else YELLOW, "tunnel:" + tunnel["id"],
                          f"туннель «{tunnel['name']}» " + ("отключился" if kind == "error" else "подключается"),
                          text, ("tunnel", tunnel)))
    for scope, unit in state.get("failed", []):
        found.append((RED, "unit:" + unit, f"служба {unit} упала",
                      "системная" if scope == "--system" else "пользовательская", ("unit", (scope, unit))))
    if state.get("temp") and state.get("hot"):
        found.append((RED if state["temp"] >= 95 else YELLOW, "temp", f"процессор {state['temp']}°",
                      "держится дольше минуты", ("temp", None)))
    work = state.get("work") or workdata.empty()
    timer = workdata.running(work)
    if timer:
        spent = workdata.hours(timer, now)
        found.append((YELLOW if spent >= 4 else 0, "timer:" + timer["id"],
                      f"идёт таймер {workdata.clock(spent)} · {workdata.name_of(work, timer['client'])}",
                      "давно не останавливался" if spent >= 4 else (timer["note"] or "работа"), ("timer", timer)))
    for bill in work["invoices"]:
        days = (now.date() - datetime.date.fromisoformat(bill["date"])).days
        if not bill["paid"] and days >= 14:
            found.append((YELLOW, "bill:" + bill["id"], f"{workdata.name_of(work, bill['client'])} не оплатила счёт",
                          f"{workdata.money(bill['sum'], bill['currency'])} · {days} дн. назад", ("bill", bill)))
    return sorted(found, key=lambda s: -s[0])


def search(query, tasks):
    """[(вид, название, где, данные)] по делам, стикерам, заметкам и туннелям. «#тег» — по тегу."""
    words = query.lower().split()
    if not words:
        return []

    def match(*texts):
        text = " ".join(texts).lower()
        return all(w in text for w in words)

    found = []
    for t in tasks:
        if match(t["title"], t["sheet"], *("#" + x for x in t["tags"])):
            where = " · ".join(x for x in ("дело", t["sheet"], dict(COLUMNS).get(t["column"], "")) if x)
            found.append(("task", t["title"], where, t))
    for tunnel in tunnels.load():
        if match(tunnel["name"], tunnel["note"], "туннель"):
            found.append(("tunnel", tunnel["name"], "туннель · включить или выключить", tunnel))
    for client in workdata.load()["clients"]:
        if match(client["name"], "#" + client["tag"], "контора"):
            found.append(("client", client["name"], "контора · открыть работу", client["id"]))
    for project in projects.load():
        if match(project["name"], project["path"], "проект", *("#" + x for x in project["tags"])):
            found.append(("project", project["name"], "проект · открыть проекты", project))
    for server in servers.load() + [{"name": n, "note": "", "server": n} for n in servers.from_config()]:
        if match(server["name"], server["note"], server["server"], "сервер ssh"):
            found.append(("server", server["name"], "сервер · подключиться", server["server"]))
    try:
        for n in json.loads((NOTES / "stickers.json").read_text(encoding="utf-8")):
            if n["text"] and match(n["text"], n.get("sheet", ""), "#" + workdata.slug(n.get("sheet", ""))):
                found.append(("sticker", n["text"].split("\n")[0], "стикер · " + (n.get("sheet") or "общий"),
                              n.get("sheet", "")))
    except (OSError, ValueError, KeyError, TypeError):
        pass
    for path in sorted(NOTES.rglob("*.md")):
        if any(part.startswith(".") for part in path.relative_to(NOTES).parts):
            continue
        try:
            body = path.read_text(encoding="utf-8")[:100000]
        except (OSError, UnicodeDecodeError):
            continue
        if match(path.stem, path.parent.name, "#" + workdata.slug(path.parent.name), body):
            found.append(("note", path.stem, "заметка · " + path.parent.name, path))
    return found[:9]


def label(text="", style=None, **props):
    widget = Gtk.Label(label=text, xalign=0, **props)
    if style:
        widget.get_style_context().add_class(style)
    return widget


def button(text, action, style=None):
    widget = Gtk.Button(label=text, valign=Gtk.Align.CENTER)
    if style:
        widget.get_style_context().add_class(style)
    widget.connect("clicked", lambda _: action())
    return widget


def layer(level, *anchors, margin=0, keyboard=False):
    window = Gtk.Window()
    GtkLayerShell.init_for_window(window)
    GtkLayerShell.set_layer(window, level)
    for edge in anchors:
        GtkLayerShell.set_anchor(window, edge, True)
        GtkLayerShell.set_margin(window, edge, margin)
    if keyboard:
        GtkLayerShell.set_keyboard_mode(window, GtkLayerShell.KeyboardMode.ON_DEMAND)
    return window


def clear(box):
    for child in box.get_children():
        child.destroy()


class Desk:
    def __init__(self, background, muted, foreground, accent):
        css = f"""
        * {{ font-family: 'JetBrainsMono NF', monospace; font-size: 13px; border-radius: 0; outline: none;
             box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; }}
        window {{ background: transparent; }}
        .card {{ background: {background}; border-left: 3px solid {accent}; padding: 14px 20px; }}
        .red {{ border-left-color: #d14d41; }} .yellow {{ border-left-color: #d0a215; }}
        label {{ color: {foreground}; }}
        .muted {{ color: {muted}; }} .title {{ font-size: 16px; font-weight: bold; }} .big {{ font-size: 17px; }}
        .clock {{ font-size: 128px; }} .date {{ font-size: 20px; color: {muted}; }}
        .late {{ color: #d14d41; }}
        button {{ background: alpha({foreground}, 0.07); border: none; padding: 3px 10px; min-height: 0; min-width: 0; }}
        button:hover {{ background: alpha({accent}, 0.25); }}
        button.main {{ background: alpha({accent}, 0.3); }}
        button.tag {{ padding: 0 6px; background: alpha({accent}, 0.18); }}
        .item {{ background: alpha({foreground}, 0.07); padding: 8px 10px; }}
        entry {{ background: alpha({foreground}, 0.07); color: {foreground}; border: none; min-height: 34px;
                border-bottom: 2px solid alpha({foreground}, 0.2); caret-color: {accent}; }}
        entry:focus {{ border-bottom-color: {accent}; }}
        entry selection {{ background: {accent}; color: {background}; }}
        """
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode())
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)

        self.screen = Gdk.Display.get_default().get_monitor(0).get_geometry()
        self.tasks, self.state, self.snoozed, self.notified = load_board(), {}, {}, set()
        self.drawn, self.busy, self.hot, self.more, self.mtime = None, False, 0, False, 0
        self.sheet = None  # None — все листы
        self.build_home()
        self.build_dock()
        self.build_board()
        self.build_search()
        self.tick()
        self.poll()
        GLib.timeout_add_seconds(5, self.tick)
        GLib.timeout_add_seconds(10, self.poll)

    # --- часы и сигналы ---
    def build_home(self):
        self.home = layer(GtkLayerShell.Layer.BOTTOM, GtkLayerShell.Edge.TOP, margin=110)
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        root.set_size_request(720, -1)
        self.clock, self.date = label(style="clock"), label(style="date")
        for widget in (self.clock, self.date):
            widget.set_xalign(0.5)
            area = Gtk.EventBox(visible_window=False, halign=Gtk.Align.CENTER)  # щелчок открывает календарь
            area.connect("button-press-event", lambda *_: drawer.toggle("calendar", DRAWERS))
            area.add(widget)
            root.pack_start(area, False, False, 0)
        self.cards = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10, margin_top=30)
        root.pack_start(self.cards, False, False, 0)
        self.home.add(root)
        self.home.show_all()

    def tick(self):
        now = datetime.datetime.now()
        self.clock.set_text(now.strftime("%H:%M"))
        self.date.set_text(f"{DAYS[now.weekday()]}, {now.day} {MONTHS[now.month - 1]}")
        try:
            mtime = BOARD.stat().st_mtime_ns
        except OSError:
            mtime = 0
        if mtime != self.mtime:  # доску могли поправить вручную
            self.mtime, self.tasks = mtime, load_board()
            self.fill_board()
        self.state["work"] = workdata.load()
        self.draw()
        return True

    def poll(self):
        if not self.busy:
            self.busy = True
            threading.Thread(target=lambda: GLib.idle_add(self.apply, read_system()), daemon=True).start()
        return True

    def apply(self, state):
        self.busy = False
        self.hot = self.hot + 1 if (state["temp"] or 0) >= 85 else 0
        state["hot"] = self.hot >= 6  # шесть проверок по 10 секунд
        state["work"] = workdata.load()
        self.state = state
        running = sum(kind == "on" for _, kind, _ in state["tunnels"])
        self.docks["tools"].set_label(f"ssh  ● {running}" if running else "ssh")
        self.draw()
        return False

    def draw(self):
        now = datetime.datetime.now()
        found = [s for s in signals(self.tasks, self.state, now) if self.snoozed.get(s[1], 0) < time.time()]
        for level, key, title, why, _ in found:
            # поверх окон — только то, что нельзя пропустить
            if level == RED and key.split(":")[0] in ("battery", "disk", "task") and key not in self.notified:
                self.notified.add(key)
                if shutil.which("notify-send"):
                    subprocess.Popen(["notify-send", "-u", "critical", "--", title, why])
        self.notified &= {s[1] for s in found}
        drawn = ([s[:4] for s in found], self.more)
        if drawn == self.drawn:
            return
        self.drawn = drawn
        clear(self.cards)
        for item in found if self.more else found[:3]:
            self.cards.pack_start(self.card(*item), False, False, 0)
        if len(found) > 3:
            self.cards.pack_start(button("свернуть ▴" if self.more else f"ещё {len(found) - 3} ▾", self.expand),
                                  False, False, 0)
        if not found:
            calm = label("всё спокойно", "muted")
            calm.set_xalign(0.5)
            self.cards.pack_start(calm, False, False, 0)
        self.cards.show_all()
        self.home.resize(1, 1)

    def expand(self):
        self.more = not self.more
        GLib.idle_add(self.draw)

    def card(self, level, key, title, why, what):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        for style in ("card", "red" if level == RED else "yellow"):
            box.get_style_context().add_class(style)
        box.pack_start(label(title, "big", ellipsize=3), False, False, 0)
        box.pack_start(label(why, "muted", ellipsize=3), False, False, 0)
        row = Gtk.Box(spacing=8)
        kind, data = what
        actions = []
        if kind == "task":
            actions = [("готово", lambda: self.move(data["id"], "done")),
                       ("открыть дела", lambda: drawer.toggle("board", DRAWERS))]
        elif kind == "timer":
            actions = [("стоп", self.stop_timer), ("открыть работу", lambda: drawer.toggle("work", DRAWERS))]
        elif kind == "bill":
            actions = [("открыть работу", lambda: self.show_client(data["client"]))]
        elif kind == "tunnel":
            actions = [("включить снова", lambda: self.restart(data)),
                       ("открыть туннели", lambda: drawer.toggle("tools", DRAWERS)),
                       ("не следить", lambda: self.forget(data))]
        elif kind == "unit":
            actions = [("журнал", lambda: self.journal(*data))]
        elif kind == "disk" and shutil.which("pcmanfm-qt"):
            actions = [("открыть файлы", lambda: subprocess.Popen(["pcmanfm-qt"]))]
        elif kind == "battery" and shutil.which("brightnessctl"):
            actions = [("приглушить яркость", lambda: output("brightnessctl", "-q", "set", "30%"))]
        for i, (text, action) in enumerate(actions):
            row.pack_start(button(text, action, "main" if i == 0 else None), False, False, 0)
        row.pack_end(button("отложить на час", lambda: self.snooze(key)), False, False, 0)
        box.pack_start(row, False, False, 0)
        return box

    def stop_timer(self):
        data = workdata.load()
        workdata.stop(data, datetime.datetime.now())
        workdata.save(data)
        self.state["work"] = data
        GLib.idle_add(self.draw)

    def show_client(self, key):
        with open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-client"), "w") as f:
            f.write(key)
        for name in DRAWERS:
            drawer.send(name, signal.SIGUSR2)
        drawer.send("work", signal.SIGUSR1)

    def asked_search(self):
        """SIGHUP: Super+I или щелчок по тегу в другой карточке (тогда тег лежит в файле)."""
        path = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-query")
        try:
            with open(path) as f:
                query = f.read().strip()
            os.remove(path)
        except OSError:
            query = ""
        self.open_search(query)
        return True

    def snooze(self, key):
        self.snoozed[key] = time.time() + 3600
        GLib.idle_add(self.draw)

    def restart(self, tunnel):
        def work():
            tunnels.stop(tunnel)
            tunnels.start(tunnel)
            GLib.idle_add(self.poll)
        threading.Thread(target=work, daemon=True).start()

    def forget(self, tunnel):
        tunnels.stop(tunnel)
        self.poll()

    def journal(self, scope, unit):
        if shutil.which("terminator"):
            user = ["--user"] if scope == "--user" else []
            subprocess.Popen(["terminator", "-x", "sh", "-c",
                              'journalctl "$@"; echo; read -r -p "Enter — закрыть " _', "sh",
                              *user, "-b", "-n", "60", "--no-pager", "-u", unit])

    # --- док ---
    def build_dock(self):
        self.dock = layer(GtkLayerShell.Layer.BOTTOM, GtkLayerShell.Edge.BOTTOM, margin=20)
        box = Gtk.Box(spacing=8)
        box.get_style_context().add_class("card")
        self.docks = {}
        for name, text in (("board", "дела"), ("work", "работа"), ("stickers", "стикеры"), ("projects", "проекты"), ("tasks", "задачи"), ("tools", "ssh"),
                           ("panel", "управление")):
            self.docks[name] = button(text, lambda n=name: drawer.toggle(n, DRAWERS))
            box.pack_start(self.docks[name], False, False, 0)
        box.pack_start(button("поиск  Super+I", self.open_search, "main"), False, False, 0)
        self.dock.add(box)
        self.dock.show_all()

    # --- дела ---
    def build_board(self):
        self.board = layer(GtkLayerShell.Layer.BOTTOM, keyboard=True)
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        root.get_style_context().add_class("card")
        root.set_size_request(min(1100, self.screen.width - 40), min(620, self.screen.height - 200))
        head = Gtk.Box(spacing=8)
        head.pack_start(label("дела", "title"), False, False, 0)
        head.pack_end(button("стикеры, заметки и снимки этого листа  →",
                             lambda: self.show_stickers(self.sheet or "")), False, False, 0)
        root.pack_start(head, False, False, 0)
        entry = Gtk.Entry(placeholder_text="новое дело: ответить по задаче #работа 22:30   (Enter)")
        drawer.on_enter(entry, lambda: self.add(entry))
        entry.connect("key-press-event", lambda _, e: e.keyval == Gdk.KEY_Escape and self.board.hide())
        line = Gtk.Box(spacing=8)
        line.pack_start(entry, True, True, 0)
        line.pack_start(button("добавить", lambda: self.add(entry), "main"), False, False, 0)
        root.pack_start(line, False, False, 0)
        self.entry = entry
        columns = Gtk.Box(spacing=14, homogeneous=True)
        self.columns = {}
        for key, name in COLUMNS:
            column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
            column.pack_start(label(name, "muted"), False, False, 0)
            scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
            self.columns[key] = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
            scroll.add(self.columns[key])
            column.pack_start(scroll, True, True, 0)
            columns.pack_start(column, True, True, 0)
        body = Gtk.Box(spacing=18)
        side = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        side.set_size_request(150, -1)
        self.sheet_list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        side.pack_start(self.sheet_list, False, False, 0)
        new = Gtk.Entry(placeholder_text="+ лист", width_chars=10)
        drawer.on_enter(new, lambda: self.add_sheet(new))
        side.pack_start(new, False, False, 4)
        body.pack_start(side, False, False, 0)
        body.pack_start(columns, True, True, 0)
        root.pack_start(body, True, True, 0)
        self.board.add(root)
        self.fill_board()
        root.show_all()
        drawer.attach(self.board, "board", lambda: (self.fill_board(), entry.grab_focus()), lambda: entry)

    def fill_board(self):
        if not hasattr(self, "columns"):
            return
        now = datetime.datetime.now()
        self.entry.set_placeholder_text(f"впиши в «{self.sheet}» и нажми Enter" if self.sheet
                                        else "новое дело: ответить по задаче #работа 22:30   (Enter)")
        clear(self.sheet_list)
        for name in [None, *sheets(self.tasks)]:
            count = sum(t["column"] != "done" and name in (None, t["sheet"]) for t in self.tasks)
            text = ("все" if name is None else name) + (f"  {count}" if count else "")
            self.sheet_list.pack_start(button(text, lambda n=name: self.open_sheet(n),
                                              "main" if name == self.sheet else None), False, False, 0)
        self.sheet_list.show_all()
        for index, (key, _) in enumerate(COLUMNS):
            box = self.columns[key]
            clear(box)
            items = [t for t in self.tasks if t["column"] == key and self.sheet in (None, t["sheet"])]
            if key == "done":
                items = items[::-1][:20]
            else:
                items.sort(key=lambda t: t["due"] or "9")
            for t in items:
                item = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
                item.get_style_context().add_class("item")
                item.pack_start(label(t["title"], "muted" if key == "done" else None, wrap=True, wrap_mode=2,
                                      max_width_chars=30), False, False, 0)
                row = Gtk.Box(spacing=6)
                if t["due"]:
                    late = key != "done" and datetime.datetime.fromisoformat(t["due"]) <= now
                    row.pack_start(label(due_text(t["due"], now), "late" if late else "muted"), False, False, 0)
                for tag in t["tags"][:3]:
                    row.pack_start(button("#" + tag, lambda x=tag: self.open_search("#" + x), "tag"), False, False, 0)
                row.pack_end(button("×", lambda i=t["id"]: self.remove(i)), False, False, 0)
                if index < 2:
                    row.pack_end(button("›", lambda i=t["id"], c=COLUMNS[index + 1][0]: self.move(i, c)),
                                 False, False, 0)
                if index > 0:
                    row.pack_end(button("‹", lambda i=t["id"], c=COLUMNS[index - 1][0]: self.move(i, c)),
                                 False, False, 0)
                item.pack_start(row, False, False, 0)
                helpers = [name for name in ("claude", "codex") if key != "done" and projects.find(name)]
                if helpers:
                    line = Gtk.Box(spacing=6)
                    line.pack_start(label("отдать:", "muted"), False, False, 0)
                    for name in helpers:
                        line.pack_start(button(name, lambda n=name, x=t: self.ask(n, x), "tag"), False, False, 0)
                    item.pack_start(line, False, False, 0)
                box.pack_start(item, False, False, 0)
            if not items and key == "todo":
                box.pack_start(label("пусто: впиши дело сверху\nи нажми «добавить»", "muted"), False, False, 0)
            box.show_all()

    def open_sheet(self, name):
        self.sheet = name
        # после щелчка по листу можно сразу печатать: иначе фокус остаётся на кнопке
        GLib.idle_add(lambda: (self.fill_board(), self.entry.grab_focus()) and False)

    def add_sheet(self, entry):
        name = entry.get_text().strip()
        if not name or "/" in name or name.startswith(".") or name == "images":
            return
        (NOTES / name).mkdir(parents=True, exist_ok=True)
        entry.set_text("")
        self.open_sheet(name)

    def ask(self, name, task):
        """Открывает терминал с claude или codex и текстом дела."""
        folder = NOTES / task["sheet"]
        program = projects.find(name)
        if program:
            projects.in_terminal(folder if folder.is_dir() else NOTES, program, "--", task["title"])

    def show_stickers(self, sheet, note=""):
        path = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-open.json")
        with open(path, "w") as f:
            json.dump({"sheet": sheet, "note": note}, f)
        for name in DRAWERS:
            if name != "stickers":
                drawer.send(name, signal.SIGUSR2)
        drawer.send("stickers", signal.SIGHUP)

    def add(self, entry):
        task = parse_task(entry.get_text(), datetime.datetime.now())
        if not task["title"]:
            entry.grab_focus()
            return
        self.tasks.append(dict(task, id=uuid.uuid4().hex[:8], column="todo", sheet=self.sheet or ""))
        entry.set_text("")
        entry.grab_focus()
        self.changed()

    def move(self, key, column):
        for t in self.tasks:
            if t["id"] == key:
                t["column"] = column
        self.changed()

    def remove(self, key):
        gone = [t for t in self.tasks if t["id"] == key]
        with open(NOTES / "tasks-deleted.txt", "a", encoding="utf-8") as f:
            for t in gone:
                f.write(f"{t['title']} {' '.join('#' + x for x in t['tags'])}\n")
        self.tasks = [t for t in self.tasks if t["id"] != key]
        self.changed()

    def changed(self):
        save_board(self.tasks)
        # перерисовываем после обработчика, чтобы не удалить кнопку под собой
        GLib.idle_add(lambda: (self.fill_board(), self.draw()) and False)

    # --- поиск ---
    def build_search(self):
        self.finder = layer(GtkLayerShell.Layer.OVERLAY, GtkLayerShell.Edge.TOP, margin=344)  # ниже часов и даты
        GtkLayerShell.set_keyboard_mode(self.finder, GtkLayerShell.KeyboardMode.EXCLUSIVE)
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        root.get_style_context().add_class("card")
        root.set_size_request(760, -1)
        self.query = Gtk.Entry(placeholder_text="поиск по делам, заметкам, стикерам, серверам · #тег")
        self.query.connect("changed", lambda _: self.results_for(self.query.get_text()))
        drawer.on_enter(self.query, lambda: self.hits and self.choose(self.hits[0]))
        root.pack_start(self.query, False, False, 0)
        self.results = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        root.pack_start(self.results, False, False, 0)
        root.pack_start(label("Enter — открыть первое · Esc — закрыть", "muted"), False, False, 0)
        self.finder.add(root)
        self.finder.connect("key-press-event", lambda _, e: e.keyval == Gdk.KEY_Escape and self.finder.hide())
        root.show_all()
        drawer.watch(self.finder)
        # карточки сигналов не выглядывают из-под поиска
        self.finder.connect("show", lambda _: self.cards.set_opacity(0))
        self.finder.connect("hide", lambda _: self.cards.set_opacity(1))
        self.hits = []

    def open_search(self, text=""):
        if self.finder.get_visible() and not text:
            self.finder.hide()
            return True
        self.query.set_text(text)
        self.results_for(text)
        self.finder.show()
        self.query.grab_focus()
        self.query.set_position(-1)
        return True

    def results_for(self, text):
        self.hits = search(text, self.tasks)
        if text.strip():
            self.hits.append(("new", f"записать дело: {text.strip()}", "в «надо»", text))
        clear(self.results)
        for i, hit in enumerate(self.hits):
            row = Gtk.Box(spacing=12)
            row.pack_start(label(hit[1], ellipsize=3), True, True, 0)
            row.pack_end(label(hit[2], "muted"), False, False, 0)
            widget = Gtk.Button()
            if i == 0:
                widget.get_style_context().add_class("main")
            widget.add(row)
            widget.connect("clicked", lambda _, h=hit: self.choose(h))
            self.results.pack_start(widget, False, False, 0)
        self.results.show_all()
        self.finder.resize(1, 1)

    def choose(self, hit):
        kind, _, _, data = hit
        self.finder.hide()
        if kind == "new":
            task = parse_task(data, datetime.datetime.now())
            if task["title"]:
                self.tasks.append(dict(task, id=uuid.uuid4().hex[:8], column="todo", sheet=""))
                self.changed()
        elif kind == "task":
            self.open_sheet(data["sheet"] or None)
            if not self.board.get_visible():
                drawer.toggle("board", DRAWERS)
        elif kind == "project":
            for name in DRAWERS:
                if name != "projects":
                    drawer.send(name, signal.SIGUSR2)
            drawer.send("projects", signal.SIGUSR1)
        elif kind == "client":
            self.show_client(data)
        elif kind == "server":
            servers.connect(data)
        elif kind == "tunnel":
            def work():
                if tunnels.status(data)[0] in ("on", "wait"):
                    tunnels.stop(data)
                else:
                    tunnels.start(data)
                GLib.idle_add(self.poll)
            threading.Thread(target=work, daemon=True).start()
        else:  # заметку и стикер показывает доска стикеров
            note = str(data) if kind == "note" else ""
            sheet = data if kind == "sticker" else ("" if data.parent == NOTES else data.parent.name)
            self.show_stickers(sheet, note)


if __name__ == "__main__":
    lock = open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-desk.lock"), "a+")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit(0)
    desk = Desk(*(sys.argv[1:5] if len(sys.argv) > 4 else ["#282726", "#878580", "#cecdc3", "#da702c"]))
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGHUP, desk.asked_search)
    lock.truncate(0)
    lock.write(str(os.getpid()))
    lock.flush()
    Gtk.main()
