#!/usr/bin/env python3
"""«Работа»: конторы фрилансера — таймер, часы, счета и всё, что с конторой связано тегом.

Аргументы: цвета фона, подписей, текста, акцента.
"""
import datetime
import fcntl
import os
import subprocess
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
sys.dont_write_bytecode = True
import desk  # noqa: E402
import drawer  # noqa: E402
import projects  # noqa: E402
import workdata  # noqa: E402

label, button = desk.label, desk.button


def now():
    return datetime.datetime.now()


def confirm(widget, question, action):
    """Опасная кнопка срабатывает со второго нажатия."""
    text = widget.get_label()
    if text == question:
        action()
        return
    widget.set_label(question)
    GLib.timeout_add(3000, lambda: widget.get_parent() and widget.set_label(text))


def sure(text, question, action):
    widget = Gtk.Button(label=text, valign=Gtk.Align.CENTER)
    widget.connect("clicked", confirm, question, action)
    return widget


def line(*widgets, style=None):
    box = Gtk.Box(spacing=8)
    if style:
        box.get_style_context().add_class(style)
    for widget, grow in widgets:
        box.pack_start(widget, grow, grow, 0)
    return box


class Work:
    def __init__(self, background, muted, foreground, accent):
        css = f"""
        window {{ background: {background}; border-left: 3px solid {accent}; }}
        * {{ font-family: 'JetBrainsMono NF', monospace; font-size: 13px; border-radius: 0; outline: none;
             box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; }}
        label {{ color: {foreground}; }}
        .muted {{ color: {muted}; }} .title {{ font-weight: bold; font-size: 16px; }}
        .big {{ font-size: 15px; }} .error {{ color: #d14d41; }}
        .row {{ background: alpha({foreground}, 0.07); padding: 6px 10px; }}
        button {{ background: alpha({foreground}, 0.07); border: none; padding: 3px 10px; min-height: 0; min-width: 0; }}
        button:hover {{ background: alpha({accent}, 0.25); }}
        button.main {{ background: alpha({accent}, 0.3); }}
        button.tag {{ color: {accent}; padding: 1px 6px; }} button.tag label {{ color: {accent}; }}
        entry {{ background: alpha({foreground}, 0.07); color: {foreground}; border: none; min-height: 28px;
                border-bottom: 2px solid alpha({foreground}, 0.2); caret-color: {accent}; }}
        entry:focus {{ border-bottom-color: {accent}; }}
        """
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode())
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)

        screen = Gdk.Display.get_default().get_monitor(0).get_geometry()
        self.current, self.message = None, ""
        self.window = Gtk.Window()
        GtkLayerShell.init_for_window(self.window)
        root = Gtk.Box(spacing=18, margin=16)

        side = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        side.set_size_request(230, -1)
        side.pack_start(label("работа", "title"), False, False, 0)
        self.clients = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        side.pack_start(self.clients, False, False, 0)
        self.new = Gtk.Entry(placeholder_text="+ Контора 2000 ₽", width_chars=18)
        drawer.on_enter(self.new, self.add_client)
        side.pack_start(self.new, False, False, 4)
        side.pack_start(button("добавить контору", self.add_client, "main"), False, False, 0)
        root.pack_start(side, False, False, 0)

        self.page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
        scroll.add(self.page)
        root.pack_start(scroll, True, True, 0)

        self.window.add(root)
        self.window.set_size_request(min(1180, screen.width - 40), max(screen.height - 480, 389))
        self.window.show_all()
        drawer.attach(self.window, "work", self.opened, lambda: self.note if self.current else self.new)
        GLib.timeout_add_seconds(30, self.tick)

    # --- действия ---
    def change(self, action):
        data = workdata.load()
        self.message = action(data) or ""
        workdata.save(data)
        GLib.idle_add(lambda: self.fill() and False)

    def add_client(self):
        def action(data):
            client = workdata.add_client(data, self.new.get_text())
            if not client:
                return "напиши название конторы"
            self.current = client["id"]
            (desk.NOTES / client["name"]).mkdir(parents=True, exist_ok=True)  # лист для дел и заметок
            self.new.set_text("")
        self.change(action)
        GLib.idle_add(lambda: self.current and self.note.grab_focus() and False)  # дальше сразу таймер

    def select(self, key):
        self.current, self.message = key, ""
        GLib.idle_add(lambda: self.fill() and False)

    def opened(self):
        asked = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-client")
        try:
            with open(asked) as f:
                self.current = f.read().strip()
            os.remove(asked)
        except OSError:
            pass
        self.message = ""
        self.fill()
        (self.note if self.current else self.new).grab_focus()  # печатать сразу

    def tick(self):
        focus = self.window.get_focus()
        typing = isinstance(focus, Gtk.Entry) and focus.get_text()  # не стирать набранное
        if self.window.get_visible() and workdata.running(workdata.load()) and not typing:
            self.fill()
        return True

    def search(self, tag):
        """Общий поиск стола по тегу: дела, стикеры, заметки, папки и конторы разом."""
        with open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-query"), "w") as f:
            f.write("#" + tag)
        self.window.hide()
        try:
            with open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-desk.lock")) as f:
                os.kill(int(f.read()), 1)  # SIGHUP
        except (OSError, ValueError):
            pass

    def add_task(self, client, entry):
        task = desk.parse_task(entry.get_text(), now())
        if not task["title"]:
            return
        task["tags"] = sorted({client["tag"], *task["tags"]})
        desk.save_board(desk.load_board() + [dict(task, id=workdata.new_id(), column="todo", sheet=client["name"])])
        entry.set_text("")
        GLib.idle_add(lambda: self.fill() and False)

    def move_task(self, key, column):
        tasks = desk.load_board()
        for t in tasks:
            if t["id"] == key:
                t["column"] = column
        desk.save_board(tasks)
        GLib.idle_add(lambda: self.fill() and False)

    def bill(self, client):
        def action(data):
            made = workdata.invoice(data, client, now())
            return f"счёт сохранён: {made['file']}" if made else "нет законченных часов без счёта"
        self.change(action)

    def paid(self, data, key):
        for item in data["invoices"]:
            if item["id"] == key:
                item["paid"] = now().date().isoformat()

    def remove_client(self, data, key):
        data["clients"] = [c for c in data["clients"] if c["id"] != key]
        self.current = None

    # --- экран ---
    def fill(self):
        data = workdata.load()
        ids = [c["id"] for c in data["clients"]]
        active = workdata.running(data)
        if self.current not in ids:
            self.current = active["client"] if active and active["client"] in ids else (ids[0] if ids else None)
        desk.clear(self.clients)
        for c in data["clients"]:
            mark = "● " if active and active["client"] == c["id"] else ""
            self.clients.pack_start(button(mark + c["name"], lambda k=c["id"]: self.select(k),
                                           "main" if c["id"] == self.current else None), False, False, 0)
        self.clients.show_all()
        desk.clear(self.page)
        client = next((c for c in data["clients"] if c["id"] == self.current), None)
        if client:
            self.fill_client(data, client, active)
        else:
            self.page.pack_start(label("Добавь слева контору и её ставку за час:\n«Ромашка 2000 ₽» или «Acme 30 $»",
                                       "muted"), False, False, 0)
        if self.message:
            self.page.pack_start(label(self.message, "error", wrap=True, max_width_chars=60), False, False, 0)
        self.page.show_all()

    def add(self, widget):
        self.page.pack_start(widget, False, False, 0)

    def fill_client(self, data, client, active):
        moment, tag, currency = now(), client["tag"], client["currency"]
        head = line((label(client["name"], "title"), False),
                    (button("#" + tag, lambda: self.search(tag), "tag"), False),
                    (label(f"{workdata.money(client['rate'], currency)}/ч", "muted"), False))
        if not any(e["client"] == client["id"] for e in data["entries"]):
            head.pack_end(sure("убрать", "точно убрать?",
                               lambda: self.change(lambda d: self.remove_client(d, client["id"]))), False, False, 0)
        self.add(head)
        t = workdata.totals(data, client, moment)
        self.add(label(f"этот месяц: {workdata.clock(t['month_hours'])} · {workdata.money(t['month_sum'], currency)}"
                       f"     без счёта: {workdata.clock(t['open_hours'])} · {workdata.money(t['open_sum'], currency)}"
                       f"     ждём оплату: {workdata.money(t['waiting'], currency)}", "big"))

        self.note = Gtk.Entry(placeholder_text="что делаю #тег   ·   задним числом: 1.5 созвон")
        self.note.set_width_chars(20)

        def start():
            self.change(lambda d: workdata.start(d, client, self.note.get_text(), now()))

        def log():
            def action(d):
                if not workdata.log(d, client, self.note.get_text(), now()):
                    return "начни с часов: «1.5 что сделано», «1:30» или «45м»"
            self.change(action)

        drawer.on_enter(self.note, lambda: log() if workdata.parse_hours(self.note.get_text())[0] else start())
        timer = line((self.note, True))
        if active and active["client"] == client["id"]:
            timer.pack_start(button(f"■ стоп  {workdata.clock(workdata.hours(active, moment))}",
                                    lambda: self.change(lambda d: workdata.stop(d, now())), "main"), False, False, 0)
        else:
            timer.pack_start(button("▶ начать", start, "main"), False, False, 0)
        timer.pack_start(button("+ часы", log), False, False, 0)
        timer.pack_start(button("выставить счёт", lambda: self.bill(client)), False, False, 0)
        self.add(timer)

        self.add(label("дела", "muted"))
        tasks = [x for x in desk.load_board()
                 if x["column"] != "done" and (tag in x["tags"] or x["sheet"] == client["name"])]
        for x in sorted(tasks, key=lambda x: x["due"] or "9"):
            row = line((label(x["title"], ellipsize=3), True), style="row")
            if x["due"]:
                row.pack_start(label(desk.due_text(x["due"], moment), "muted"), False, False, 0)
            row.pack_start(button("▶", lambda x=x: self.change(
                lambda d: workdata.start(d, client, x["title"], now(), x["tags"]))), False, False, 0)
            row.pack_start(button("готово", lambda k=x["id"]: self.move_task(k, "done")), False, False, 0)
            self.add(row)
        entry = Gtk.Entry(placeholder_text="новое дело для конторы #тег 18:00   (Enter)")
        drawer.on_enter(entry, lambda e=entry: self.add_task(client, e))
        self.add(entry)

        self.add(label("папки", "muted"))
        folders = [p for p in projects.load() if tag in p["tags"]]
        for p in folders:
            row = line((label(p["name"]), False), (label(p["path"], "muted", ellipsize=1), True), style="row")
            for name in [*projects.EDITORS, "claude", "codex"]:
                program = projects.find(name)
                if program:
                    action = ((lambda x=program, f=p["path"]: subprocess.Popen([x, f], start_new_session=True))
                              if name in projects.EDITORS else
                              (lambda x=program, f=p["path"]: projects.in_terminal(f, x)))
                    row.pack_start(button(name, action), False, False, 0)
            row.pack_start(button("терминал", lambda f=p["path"]: projects.in_terminal(f)), False, False, 0)
            self.add(row)
        if not folders:
            self.add(label(f"в «проектах» добавь папку с #{tag} в названии, и она появится здесь", "muted"))

        entries = sorted((e for e in data["entries"] if e["client"] == client["id"]),
                         key=lambda e: e["start"], reverse=True)[:8]
        if entries:
            self.add(label("часы", "muted"))
        for e in entries:
            row = line((label(f"{e['start'][8:10]}.{e['start'][5:7]}", "muted"), False),
                       (label(workdata.clock(workdata.hours(e, moment))), False),
                       (label(e["note"] or "работа", ellipsize=3), True), style="row")
            for x in [x for x in e["tags"] if x != tag][:3]:
                row.pack_start(button("#" + x, lambda x=x: self.search(x), "tag"), False, False, 0)
            row.pack_start(label("идёт" if not e["end"] else ("в счёте" if e["invoice"] else ""), "muted"),
                           False, False, 0)
            if not e["invoice"]:
                row.pack_start(sure("×", "стереть?", lambda k=e["id"]: self.change(
                    lambda d: d.__setitem__("entries", [y for y in d["entries"] if y["id"] != k]))), False, False, 0)
            self.add(row)

        bills = [i for i in data["invoices"] if i["client"] == client["id"]][::-1][:6]
        if bills:
            self.add(label("счета", "muted"))
        for i in bills:
            state = f"оплачен {i['paid'][8:10]}.{i['paid'][5:7]}" if i["paid"] else "ждём оплату"
            row = line((label(f"{i['date'][8:10]}.{i['date'][5:7]}", "muted"), False),
                       (label(f"{i['hours']:g} ч · {workdata.money(i['sum'], i['currency'])}"), False),
                       (label(state, "muted"), True), style="row")
            row.pack_start(button("открыть", lambda f=i["file"]: subprocess.Popen(
                ["xdg-open", f], start_new_session=True)), False, False, 0)
            if not i["paid"]:
                row.pack_start(button("оплачен", lambda k=i["id"]: self.change(lambda d: self.paid(d, k)), "main"),
                               False, False, 0)
                row.pack_start(sure("отменить", "точно отменить?", lambda k=i["id"]: self.change(
                    lambda d: workdata.cancel_invoice(d, k))), False, False, 0)
            self.add(row)


if __name__ == "__main__":
    lock = open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-work.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit(0)
    Work(*(sys.argv[1:5] if len(sys.argv) > 4 else ["#282726", "#878580", "#cecdc3", "#da702c"]))
    Gtk.main()
