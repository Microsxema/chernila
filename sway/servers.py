"""Список серверов — вкладка окна ssh из tunnels.py.

Свои серверы лежат в ~/.config/chernila/servers.json (без паролей), имена из
~/.ssh/config показываются рядом и не меняются.
"""
import json
import os
import pathlib
import re
import shlex
import shutil
import subprocess
import threading
import time

from gi.repository import Gdk, GLib, Gtk

import drawer

STORE = pathlib.Path.home() / ".config/chernila/servers.json"
SERVER = r"(?!-)[\w.@:\[\]-]+"


def destination(server):
    return f"ssh://{server}" if re.search(r":\d+$", server) else server


def address(text):
    """«user@host», «user@host:2222» или «ssh -p 2222 user@host» -> адрес; пусто, если не разобрать."""
    try:
        words = shlex.split(text)
    except ValueError:
        return ""
    if words[:1] == ["ssh"]:
        words = words[1:]
    server, port = "", ""
    words = iter(words)
    for word in words:
        if word.startswith("-p"):
            port = word[2:] or next(words, "")
        elif word in ("-i", "-o", "-J", "-F", "-l", "-L", "-R", "-D"):
            next(words, "")
        elif not word.startswith("-"):
            server = server or word
    if port:
        server = f"{server}:{port}" if port.isdigit() else ""
    return server if re.fullmatch(SERVER, server) else ""


def from_config():
    """Имена Host из ~/.ssh/config, кроме шаблонов."""
    try:
        text = (pathlib.Path.home() / ".ssh/config").read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return []
    names = [name for line in re.findall(r"(?im)^\s*host[\s=]+(.+)$", text) for name in line.split()]
    return [n for n in dict.fromkeys(names) if re.fullmatch(SERVER, n)]


def load():
    try:
        return [{"name": str(s["name"]), "note": str(s["note"]), "server": str(s["server"]),
                 "tags": [str(t) for t in s.get("tags", [])],
                 **({"hidden": True} if s.get("hidden") else {})}
                for s in json.loads(STORE.read_text(encoding="utf-8")) if re.fullmatch(SERVER, str(s["server"]))]
    except FileNotFoundError:
        return []
    except (ValueError, KeyError, TypeError):
        STORE.rename(STORE.with_suffix(".broken"))
        return []


def save(items):
    STORE.parent.mkdir(parents=True, exist_ok=True)
    tmp = STORE.with_suffix(".tmp")
    tmp.touch(mode=0o600)
    tmp.write_text(json.dumps(items, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, STORE)


def connect(server):
    """Терминал с ssh; не закрывается сам, чтобы было видно ошибку."""
    if shutil.which("terminator"):
        subprocess.Popen(["terminator", "-x", "sh", "-c",
                          'ssh -- "$1"; printf "\\nEnter — закрыть "; read _', "sh", destination(server)],
                         start_new_session=True)


def check(server):
    """Пробует войти без пароля и ничего не выполняет. Возвращает (стиль, текст)."""
    started = time.monotonic()
    try:
        done = subprocess.run(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "--",
                               destination(server), "true"], capture_output=True, text=True, timeout=20,
                              stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return "error", "не отвечает"
    except OSError:
        return "error", "ssh не найден"
    if done.returncode == 0:
        return "on", f"доступен · вход по ключу · {(time.monotonic() - started) * 1000:.0f} мс"
    last = (done.stderr.strip().splitlines() or ["ошибка"])[-1]
    if "Permission denied" in last:
        return "wait", "сервер отвечает, нужен пароль или другой ключ"
    if "Host key verification failed" in done.stderr:
        return "wait", "ключ сервера не подтверждён: нажми «подключиться»"
    return "error", last


class Servers(Gtk.Box):
    def __init__(self, tunnel):
        """tunnel(server) открывает форму туннеля для этого сервера."""
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        self.tunnel, self.items, self.editing = tunnel, load(), None
        self.checked = {}  # адрес -> (стиль, текст) последней проверки
        self.list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
        scroll.add(self.list)
        self.pack_start(scroll, True, True, 0)

        form = Gtk.Box(spacing=8)
        self.entries = {}
        for key, hint in (("name", "название"), ("server", "user@host или ssh -p 22 …"), ("note", "что это")):
            entry = Gtk.Entry(placeholder_text=hint, width_chars=10)
            drawer.on_enter(entry, self.submit)
            form.pack_start(entry, True, True, 0)
            self.entries[key] = entry
        form.pack_start(self.button("сохранить", self.submit), False, False, 0)
        self.pack_start(form, False, False, 0)
        self.message = self.label("", "error")
        self.pack_start(self.message, False, False, 0)
        self.fill()

    @staticmethod
    def label(text, style=None):
        label = Gtk.Label(label=text, xalign=0, ellipsize=3)
        if style:
            label.get_style_context().add_class(style)
        return label

    @staticmethod
    def button(text, action):
        button = Gtk.Button(label=text, valign=Gtk.Align.CENTER)
        button.connect("clicked", lambda _: action())
        return button

    def test(self, server):
        def show(result):
            self.checked[server] = result
            self.fill()
            return False
        self.checked[server] = ("wait", "проверяю…")
        GLib.idle_add(lambda: self.fill() and False)
        threading.Thread(target=lambda: GLib.idle_add(show, check(server)), daemon=True).start()

    def submit(self):
        name, server = self.entries["name"].get_text().strip(), address(self.entries["server"].get_text())
        if not server:
            return self.message.set_text("адрес: user@host, user@host:2222 или команда ssh")
        item = {"name": name or server, "server": server, "note": self.entries["note"].get_text().strip()}
        if self.editing is not None and self.editing in self.items:
            self.items[self.items.index(self.editing)] = item
        else:
            self.items.append(item)
        save(self.items)
        self.editing = None
        for entry in self.entries.values():
            entry.set_text("")
        self.message.set_text("")
        GLib.idle_add(lambda: self.fill() and False)

    def edit(self, item):
        self.editing = item
        for key, entry in self.entries.items():
            entry.set_text(item[key])
        self.entries["name"].grab_focus()

    def remove(self, button, item):
        if button.get_label() == "×":  # второе нажатие подтверждает
            button.set_label("удалить?")
            GLib.timeout_add(3000, lambda: button.get_parent() and button.set_label("×"))
            return
        self.items.remove(item)
        save(self.items)
        GLib.idle_add(lambda: self.fill() and False)

    def fill(self):
        for child in self.list.get_children():
            child.destroy()
        config = [{"name": n, "note": "из ~/.ssh/config", "server": n} for n in from_config()]
        for item in self.items + config:
            row = Gtk.Box(spacing=10)
            row.get_style_context().add_class("row")
            text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
            text.pack_start(self.label(f"{item['name']}   {item['note']}".rstrip()), False, False, 0)
            text.pack_start(self.label(item["server"], "muted"), False, False, 0)
            if item["server"] in self.checked:
                style, result = self.checked[item["server"]]
                line = self.label(result, style)
                line.set_tooltip_text(result)
                text.pack_start(line, False, False, 0)
            row.pack_start(text, True, True, 0)
            if item in self.items:
                remove = self.button("×", lambda: None)
                remove.connect("clicked", self.remove, item)
                row.pack_end(remove, False, False, 0)
                row.pack_end(self.button("изм.", lambda i=item: self.edit(i)), False, False, 0)
            row.pack_end(self.button("копировать", lambda i=item: Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
                                     .set_text(f"ssh {destination(i['server'])}", -1)), False, False, 0)
            row.pack_end(self.button("туннель", lambda i=item: self.tunnel(i["server"])), False, False, 0)
            row.pack_end(self.button("проверить", lambda i=item: self.test(i["server"])), False, False, 0)
            row.pack_end(self.button("подключиться", lambda i=item: connect(i["server"])), False, False, 0)
            self.list.pack_start(row, False, False, 0)
        if not self.items and not config:
            self.list.pack_start(self.label("Пока пусто. Впиши сервер внизу и нажми Enter.", "muted"),
                                 False, False, 0)
        self.list.show_all()
