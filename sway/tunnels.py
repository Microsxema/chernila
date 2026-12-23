#!/usr/bin/env python3
"""Карточка SSH-туннелей на рабочем столе. Аргументы: цвета фона, подписей, текста и акцента.

Туннели хранятся в ~/.config/chernila/tunnels.json (паролей там нет), каждый
запущенный живёт отдельным пользовательским юнитом systemd.
"""
import fcntl
import json
import os
import pathlib
import re
import shlex
import shutil
import subprocess
import sys
import threading
import uuid

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell  # noqa: E402

import drawer  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
sys.dont_write_bytecode = True
import servers  # noqa: E402

STORE = pathlib.Path.home() / ".config/chernila/tunnels.json"
WIDTH, LEFT, BOTTOM, TOP = 1032, 20, 90, 390  # от панели до нижнего ряда карточек
FIELDS = ("id", "name", "note", "kind", "server", "port", "target")
KINDS = {"L": "-L  порт сервера к себе", "R": "-R  свой порт на сервер", "D": "-D  SOCKS-прокси"}
SSH_OPTIONS = ["-N", "-o", "BatchMode=yes", "-o", "ExitOnForwardFailure=yes",
               "-o", "ServerAliveInterval=30", "-o", "ConnectTimeout=10"]


def problem(t):
    """Почему такой туннель нельзя сохранить; пустая строка — можно."""
    if not t["name"]:
        return "нужно название"
    if not re.fullmatch(r"(?![-])[\w.@:\[\]-]+", t["server"]):
        return "сервер: user@host, user@host:2222 или имя из ~/.ssh/config"
    if not (t["port"].isdigit() and 0 < int(t["port"]) < 65536):
        return "порт: число от 1 до 65535"
    if t["kind"] != "D":
        match = re.fullmatch(r"([\w.-]+|\[[0-9a-fA-F:]+\]):(\d+)", t["target"])
        if not match or not 0 < int(match[2]) < 65536:
            return "куда: host:port, например db.local:5432"
    return ""


def parse(text):
    """Разбирает вставленную команду ssh; None, если это не она."""
    try:
        words = shlex.split(text.replace("↵", " "))
    except ValueError:
        return None
    if words[:1] == ["ssh"]:
        words = words[1:]
    found, server, port, skipped = None, "", "", []
    words = iter(words)
    for word in words:
        if word[:2] in ("-L", "-R", "-D"):
            found = (word[1], word[2:] or next(words, ""))
        elif word[:2] == "-p":
            port = word[2:] or next(words, "")
        elif word[:2] in ("-i", "-o", "-J", "-l", "-F"):
            skipped.append(word[:2])
            if len(word) == 2:
                next(words, "")
        elif not word.startswith("-"):
            server = server or word
    if not found or not server:
        return None
    kind, spec = found
    parts = re.findall(r"\[[^\]]*\]|[^:]+", spec)
    if kind == "D":
        local, target = parts[-1] if parts else "", ""
    elif len(parts) >= 3:  # возможный адрес привязки впереди отбрасываем
        local, target = parts[-3], f"{parts[-2]}:{parts[-1]}"
    else:
        return None
    return dict(kind=kind, server=f"{server}:{port}" if port else server, port=local, target=target,
                skipped=" ".join(skipped))


def forward(t):
    return t["port"] if t["kind"] == "D" else f"{t['port']}:{t['target']}"


def destination(server):
    return f"ssh://{server}" if re.search(r":\d+$", server) else server


def command(t, options=SSH_OPTIONS):
    return ["ssh", *options, f"-{t['kind']}", forward(t), "--", destination(t["server"])]


def describe(t):
    if t["kind"] == "L":
        return f"localhost:{t['port']}  →  {t['target']}  через {t['server']}"
    if t["kind"] == "R":
        return f"{t['server']}:{t['port']}  →  {t['target']}  на этом ноутбуке"
    return f"SOCKS localhost:{t['port']}  через {t['server']}"


def unit(t):
    return f"chernila-tunnel-{t['id']}"


def output(*args):
    try:
        return subprocess.run(args, capture_output=True, text=True, timeout=5).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def listening(port):
    wanted = f":{int(port):04X}"
    for name in ("/proc/net/tcp", "/proc/net/tcp6"):
        try:
            with open(name) as table:
                for line in list(table)[1:]:
                    fields = line.split()
                    if fields[3] == "0A" and fields[1].endswith(wanted):
                        return True
        except OSError:
            pass
    return False


def status(t):
    """('off'|'wait'|'on'|'error', пояснение)."""
    state = output("systemctl", "--user", "is-active", unit(t))
    if state == "active":
        return ("on", "работает") if t["kind"] == "R" or listening(t["port"]) else ("wait", "подключается…")
    if state == "failed":
        log = output("journalctl", "--user", "-u", unit(t), "_COMM=ssh", "-n", "1", "-o", "cat")
        return "error", log or "ssh завершился с ошибкой"
    return ("wait", "подключается…") if state == "activating" else ("off", "выключен")


def start(t):
    """Возвращает текст ошибки или пустую строку."""
    if t["kind"] != "R" and listening(t["port"]):
        return f"порт {t['port']} уже занят"
    output("systemctl", "--user", "reset-failed", unit(t))
    environment = [f"--setenv=SSH_AUTH_SOCK={os.environ['SSH_AUTH_SOCK']}"] if os.environ.get("SSH_AUTH_SOCK") else []
    result = subprocess.run(["systemd-run", "--user", "--quiet", f"--unit={unit(t)}", *environment, *command(t)],
                            capture_output=True, text=True)
    return result.stderr.strip() if result.returncode else ""


def stop(t):
    output("systemctl", "--user", "stop", unit(t))
    output("systemctl", "--user", "reset-failed", unit(t))


def load():
    try:
        items = [{**{key: str(item[key]) for key in FIELDS}, "tags": [str(t) for t in item.get("tags", [])]}
                 for item in json.loads(STORE.read_text(encoding="utf-8"))]
        return [t for t in items if t["kind"] in KINDS and re.fullmatch(r"\w+", t["id"]) and not problem(t)]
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


TABS = {"servers": "серверы", "tunnels": "туннели"}


class Card:
    def __init__(self, background, muted, foreground, accent):
        css = f"""
        window {{ background: {background}; border-left: 3px solid {accent}; }}
        * {{ font-family: 'JetBrainsMono NF', monospace; font-size: 13px; border-radius: 0;
             box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; }}
        label {{ color: {foreground}; }}
        .title {{ font-weight: bold; font-size: 16px; }}
        .muted {{ color: {muted}; }}
        .on {{ color: #879a39; }} .wait {{ color: #d0a215; }} .off {{ color: {muted}; }} .error {{ color: #d14d41; }}
        .row {{ background: alpha({foreground}, 0.07); padding: 8px 12px; }}
        button {{ background: alpha({foreground}, 0.07); border: none; padding: 3px 10px; min-height: 0; }}
        button:hover {{ background: alpha({accent}, 0.25); }}
        button {{ outline: none; }}
        entry, combobox button {{ background: alpha({foreground}, 0.07); color: {foreground}; border: none;
             border-bottom: 2px solid alpha({foreground}, 0.2); min-height: 28px; caret-color: {accent}; }}
        entry:focus {{ border-bottom-color: {accent}; }}
        entry selection, label selection {{ background: {accent}; color: {background}; }}
        menu {{ background: {background}; border: 1px solid {accent}; }}
        menuitem:hover {{ background: alpha({accent}, 0.25); }}
        """
        css += f"button.current {{ background: alpha({accent}, 0.3); }}"
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode())
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)

        self.window = Gtk.Window()
        GtkLayerShell.init_for_window(self.window)
        GtkLayerShell.set_layer(self.window, GtkLayerShell.Layer.BOTTOM)
        for edge, margin in ((GtkLayerShell.Edge.BOTTOM, BOTTOM), (GtkLayerShell.Edge.LEFT, LEFT)):
            GtkLayerShell.set_anchor(self.window, edge, True)
            GtkLayerShell.set_margin(self.window, edge, margin)
        GtkLayerShell.set_keyboard_mode(self.window, GtkLayerShell.KeyboardMode.ON_DEMAND)

        self.items, self.rows, self.errors, self.editing, self.busy = load(), {}, {}, None, False
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10, margin=16)
        root.set_margin_start(20)
        screen = Gdk.Display.get_default().get_monitor(0).get_geometry()
        self.height = max(screen.height - BOTTOM - TOP, 389)

        head = Gtk.Box(spacing=8)
        self.stack = Gtk.Stack()
        self.tabs = {}
        for key in ("servers", "tunnels"):
            self.tabs[key] = self.button(TABS[key], lambda k=key: self.show_tab(k))
            self.tabs[key].get_style_context().add_class("title")
            head.pack_start(self.tabs[key], False, False, 0)
        self.add = self.button("+ добавить", lambda: self.edit(None))
        self.add.set_no_show_all(True)
        head.pack_end(self.add, False, False, 0)
        if shutil.which("terminator"):
            head.pack_end(self.button("терминал", lambda: subprocess.Popen(["terminator"], start_new_session=True)),
                          False, False, 0)
        root.pack_start(head, False, False, 0)
        page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        self.servers = servers.Servers(self.tunnel_for)
        self.stack.add_named(self.servers, "servers")
        self.stack.add_named(page, "tunnels")
        root.pack_start(self.stack, True, True, 0)

        self.list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        self.scroll = scroll = Gtk.ScrolledWindow()
        scroll.add(self.list)
        scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        page.pack_start(scroll, True, True, 0)  # карточка постоянной высоты, список прокручивается
        self.form = self.build_form()
        self.form.connect("hide", lambda _: self.window.resize(WIDTH, self.height))  # сжаться обратно
        page.pack_start(self.form, False, False, 0)
        self.window.add(root)
        self.window.set_size_request(WIDTH, self.height)
        self.fill()
        self.window.show_all()
        self.form.hide()
        self.show_tab("tunnels" if self.items else "servers")
        self.refresh()
        GLib.timeout_add_seconds(3, self.refresh)

    def typing(self):
        """Куда идёт набор, если ни одно поле не выбрано."""
        if self.stack.get_visible_child_name() == "servers":
            return self.servers.entries["name"]
        return self.entries["name"] if self.form.get_visible() else None

    def tunnel_for(self, server):
        self.show_tab("tunnels")
        self.edit(None)
        self.entries["server"].set_text(server)

    def show_tab(self, name):
        self.stack.set_visible_child_name(name)
        self.add.set_visible(name == "tunnels")
        for key, button in self.tabs.items():
            context = button.get_style_context()
            context.add_class("current") if key == name else context.remove_class("current")

    @staticmethod
    def label(text, style=None):
        label = Gtk.Label(label=text, xalign=0)
        if style:
            label.get_style_context().add_class(style)
        return label

    @staticmethod
    def button(text, action):
        button = Gtk.Button(label=text, valign=Gtk.Align.CENTER)
        button.connect("clicked", lambda _: action())
        return button

    def build_form(self):
        grid = Gtk.Grid(row_spacing=8, column_spacing=8, column_homogeneous=True, no_show_all=True)
        self.entries = {}
        for key, hint, column, row, span in (("name", "название или команда ssh", 0, 0, 2),
                                             ("note", "описание: зачем нужен", 2, 0, 4),
                                             ("server", "сервер: user@host", 2, 1, 2),
                                             ("port", "порт: 5433", 4, 1, 1),
                                             ("target", "куда: localhost:5432", 5, 1, 1)):
            entry = Gtk.Entry(placeholder_text=hint, width_chars=8)
            drawer.on_enter(entry, self.submit)
            entry.connect("key-press-event", lambda _, e: e.keyval == Gdk.KEY_Escape and self.form.hide())
            entry.connect_after("paste-clipboard", lambda _: GLib.idle_add(self.from_command))
            grid.attach(entry, column, row, span, 1)
            self.entries[key] = entry
        self.kind = Gtk.ComboBoxText()
        for key, text in KINDS.items():
            self.kind.append(key, text)
        self.kind.connect("changed", lambda c: self.entries["target"].set_sensitive(c.get_active_id() != "D"))
        grid.attach(self.kind, 0, 1, 2, 1)
        self.message = self.label("", "error")
        grid.attach(self.message, 0, 2, 4, 1)
        grid.attach(self.button("отмена", grid.hide), 4, 2, 1, 1)
        grid.attach(self.button("сохранить", self.submit), 5, 2, 1, 1)
        for child in grid.get_children():
            child.show()
        return grid

    def edit(self, t):
        self.editing = t["id"] if t else None
        for key, entry in self.entries.items():
            entry.set_text(t[key] if t else "")
        self.kind.set_active_id(t["kind"] if t else "L")
        self.message.set_text("")
        self.form.show()
        self.entries["name"].grab_focus()

    def from_command(self):
        """Если в какое-то поле вставили команду ssh целиком — разложить по полям."""
        for key, entry in self.entries.items():
            parsed = parse(entry.get_text())
            if not parsed:
                continue
            entry.set_text("")
            self.kind.set_active_id(parsed["kind"])
            for field in ("server", "port", "target"):
                self.entries[field].set_text(parsed[field])
            if not self.entries["name"].get_text():
                self.entries["name"].set_text(f"порт {parsed['port']}")
            self.message.set_text(f"{parsed['skipped']} не перенесены: пропиши в ~/.ssh/config"
                                  if parsed["skipped"] else "")
            self.entries["name"].grab_focus()
        return False

    def submit(self):
        self.from_command()
        t = {key: entry.get_text().strip() for key, entry in self.entries.items()}
        t.update(id=self.editing or uuid.uuid4().hex[:8], kind=self.kind.get_active_id())
        if t["kind"] == "D":
            t["target"] = ""
        error = problem(t)
        if error:
            return self.message.set_text(error)
        old = next((item for item in self.items if item["id"] == t["id"]), None)
        if old:
            stop(old)  # настройки изменились — запустить заново
            self.items[self.items.index(old)] = t
        else:
            self.items.append(t)
        save(self.items)
        self.form.hide()
        self.fill()
        self.refresh()

    def fill(self):
        for child in self.list.get_children():
            child.destroy()
        self.rows = {}
        if not self.items:
            self.list.pack_start(self.label("Пока пусто. «+ добавить», чтобы сохранить туннель.", "muted"),
                                 False, False, 0)
        for t in self.items:
            row = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
            row.get_style_context().add_class("row")
            head, foot = Gtk.Box(spacing=12), Gtk.Box(spacing=24)
            dot = self.label("●", "off")
            title = self.label(f"{t['name']}   {t['note']}".rstrip())
            title.set_ellipsize(3)
            detail = self.label(describe(t), "muted")
            state = self.label("", "off")
            for text in (detail, state):  # длинное переносим, а не обрезаем
                text.set_line_wrap(True)
                text.set_line_wrap_mode(2)
                text.set_max_width_chars(50)
                text.set_selectable(True)
            detail.set_width_chars(40)  # иначе GTK резервирует лишнюю высоту под переносы
            state.set_xalign(1)
            toggle = self.button("включить", lambda t=t: self.toggle(t))
            terminal = self.button("в терминале", lambda t=t: self.in_terminal(t))
            terminal.set_no_show_all(True)
            remove = self.button("×", lambda: None)
            remove.connect("clicked", self.remove, t)
            head.pack_start(dot, False, False, 0)
            head.pack_start(title, True, True, 0)
            for widget in (remove, self.button("копировать", lambda t=t: self.copy(t)),
                           self.button("изм.", lambda t=t: self.edit(t)), toggle, terminal):
                head.pack_end(widget, False, False, 0)
            detail.set_margin_start(20)
            foot.pack_start(detail, True, True, 0)
            foot.pack_end(state, False, False, 0)
            row.pack_start(head, False, False, 0)
            row.pack_start(foot, False, False, 0)
            self.list.pack_start(row, False, False, 0)
            self.rows[t["id"]] = (dot, state, toggle, terminal)
        self.list.show_all()

    def toggle(self, t):
        self.errors.pop(t["id"], None)
        if self.rows[t["id"]][2].get_label() == "выключить":
            stop(t)
        else:
            error = start(t)
            if error:
                self.errors[t["id"]] = error
        self.refresh()

    def remove(self, button, t):
        if button.get_label() == "×":  # второе нажатие подтверждает
            button.set_label("удалить?")
            GLib.timeout_add(3000, lambda: button.get_parent() and button.set_label("×"))
            return
        stop(t)
        self.items = [item for item in self.items if item["id"] != t["id"]]
        save(self.items)
        self.fill()
        self.refresh()

    def copy(self, t):
        text = " ".join(command(t, ["-N"]))
        Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_text(text, -1)

    def in_terminal(self, t):
        """Когда нужен пароль или подтверждение ключа сервера."""
        stop(t)
        i = SSH_OPTIONS.index("BatchMode=yes")
        options = SSH_OPTIONS[:i - 1] + SSH_OPTIONS[i + 1:]
        terminal = shutil.which("terminator") or shutil.which("foot")
        if terminal:
            run = ["-x"] if terminal.endswith("terminator") else []
            subprocess.Popen([terminal, *run, *command(t, options)], start_new_session=True)

    def refresh(self):
        if not self.busy:
            self.busy = True
            items = list(self.items)
            threading.Thread(target=lambda: GLib.idle_add(self.apply, {t["id"]: status(t) for t in items}),
                             daemon=True).start()
        return True

    def apply(self, states):
        self.busy = False
        for key, (kind, text) in states.items():
            if key not in self.rows:
                continue
            if key in self.errors and kind == "off":
                kind, text = "error", self.errors[key]
            dot, state, toggle, terminal = self.rows[key]
            for widget in (dot, state):
                context = widget.get_style_context()
                for name in ("on", "off", "wait", "error"):
                    context.remove_class(name)
                context.add_class(kind)
            state.set_width_chars(min(len(text), 40))
            state.set_text(text)
            state.set_tooltip_text(text)
            toggle.set_label("выключить" if kind in ("on", "wait") else "включить")
            terminal.set_visible(kind == "error")
        self.window.resize(WIDTH, self.height)
        running = sum(row[1].get_style_context().has_class("on") for row in self.rows.values())
        self.tabs["tunnels"].set_label(f"туннели  ● {running}" if running else "туннели")
        return False


if __name__ == "__main__":
    lock = open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-tunnels.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit(0)
    card = Card(*(sys.argv[1:5] if len(sys.argv) > 4 else ["#282726", "#878580", "#cecdc3", "#da702c"]))
    drawer.attach(card.window, "tools", typing=card.typing)
    Gtk.main()
