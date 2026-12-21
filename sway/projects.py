#!/usr/bin/env python3
"""Проекты: привязанные папки и чем их открыть. Аргументы: цвета фона, подписей, текста, акцента.

Список лежит в ~/.config/chernila/projects.json; папки программа не трогает.
"""
import fcntl
import glob
import json
import os
import pathlib
import shutil
import subprocess
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
sys.dont_write_bytecode = True
import drawer  # noqa: E402
import workdata  # noqa: E402

STORE = pathlib.Path.home() / ".config/chernila/projects.json"
EDITORS = ["webstorm", "goland"]
AGENTS = [("claude", ["--resume"]), ("codex", ["resume"])]


def find(name):
    """Где лежит программа: sway может не знать про nvm, Toolbox и ~/.local/bin."""
    home = str(pathlib.Path.home())
    for path in [shutil.which(name), f"{home}/.local/bin/{name}",
                 f"{home}/.local/share/JetBrains/Toolbox/scripts/{name}", f"/opt/jetbrains/{name}/bin/{name}",
                 *sorted(glob.glob(f"{home}/.config/nvm/versions/node/*/bin/{name}"), reverse=True),
                 *sorted(glob.glob(f"{home}/.nvm/versions/node/*/bin/{name}"), reverse=True)]:
        if path and os.access(path, os.X_OK):
            return path
    return None


def environment(program):
    # codex из nvm — скрипт: ему нужен node из той же папки
    return dict(os.environ, PATH=os.path.dirname(program) + os.pathsep + os.environ.get("PATH", ""))


def in_terminal(folder, program=None, *args):
    """Терминал в папке проекта; с программой не закрывается сам, чтобы было видно ошибку."""
    if not shutil.which("terminator"):
        return
    command = ["terminator", f"--working-directory={folder}"]
    if program:
        command += ["-x", "sh", "-c", '"$@"; printf "\\nEnter — закрыть "; read _', "sh", program, *args]
    subprocess.Popen(command, start_new_session=True, env=environment(program) if program else None)


def load():
    try:
        return [{"name": str(p["name"]), "path": str(p["path"]), "tags": [str(t) for t in p.get("tags", [])],
                 **({"space": str(p["space"])} if p.get("space") else {})}
                for p in json.loads(STORE.read_text(encoding="utf-8"))]
    except FileNotFoundError:
        return []
    except (ValueError, KeyError, TypeError):
        STORE.rename(STORE.with_suffix(".broken"))
        return []


def save(items):
    STORE.parent.mkdir(parents=True, exist_ok=True)
    tmp = STORE.with_suffix(".tmp")
    tmp.write_text(json.dumps(items, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, STORE)


def add(items, text, name=""):
    """Добавляет папку. Пустая строка — получилось, иначе причина."""
    path = os.path.abspath(os.path.expanduser(text.strip()))
    if not text.strip() or not os.path.isdir(path):
        return "такой папки нет"
    if any(p["path"] == path for p in items):
        return "эта папка уже есть"
    name, tags = workdata.tags_in(name)
    items.append({"name": name or os.path.basename(path) or path, "path": path, "tags": tags})
    save(items)
    return ""


def label(text, style=None):
    widget = Gtk.Label(label=text, xalign=0, ellipsize=2)
    if style:
        widget.get_style_context().add_class(style)
    return widget


def button(text, action, style=None):
    widget = Gtk.Button(label=text, valign=Gtk.Align.CENTER)
    if style:
        widget.get_style_context().add_class(style)
    widget.connect("clicked", lambda _: action())
    return widget


class Projects:
    def __init__(self, background, muted, foreground, accent):
        css = f"""
        window {{ background: {background}; border-left: 3px solid {accent}; }}
        * {{ font-family: 'JetBrainsMono NF', monospace; font-size: 13px; border-radius: 0; outline: none;
             box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; }}
        label {{ color: {foreground}; }}
        .muted {{ color: {muted}; }} .error {{ color: #d14d41; }}
        .title {{ font-weight: bold; font-size: 16px; }}
        .row {{ background: alpha({foreground}, 0.07); padding: 8px 12px; }}
        button {{ background: alpha({foreground}, 0.07); border: none; padding: 3px 10px; min-height: 0; min-width: 0; }}
        button:hover {{ background: alpha({accent}, 0.25); }}
        button.main {{ background: alpha({accent}, 0.3); }}
        entry {{ background: alpha({foreground}, 0.07); color: {foreground}; border: none; min-height: 28px;
                border-bottom: 2px solid alpha({foreground}, 0.2); caret-color: {accent}; }}
        entry:focus {{ border-bottom-color: {accent}; }}
        """
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode())
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)

        screen = Gdk.Display.get_default().get_monitor(0).get_geometry()
        self.window = Gtk.Window()
        GtkLayerShell.init_for_window(self.window)
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10, margin=16)
        root.pack_start(label("проекты", "title"), False, False, 0)
        self.list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
        scroll.add(self.list)
        root.pack_start(scroll, True, True, 0)

        form = Gtk.Box(spacing=8)
        self.path = Gtk.Entry(placeholder_text="папка: ~/work/project   (Enter)")
        self.name = Gtk.Entry(placeholder_text="название #контора", width_chars=18)
        for entry in (self.path, self.name):
            drawer.on_enter(entry, self.submit)
        form.pack_start(self.path, True, True, 0)
        form.pack_start(self.name, False, False, 0)
        form.pack_start(button("добавить", self.submit, "main"), False, False, 0)
        form.pack_start(button("выбрать папку…", self.choose), False, False, 0)
        root.pack_start(form, False, False, 0)
        self.message = label("", "error")
        root.pack_start(self.message, False, False, 0)

        self.window.add(root)
        self.window.set_size_request(980, max(screen.height - 480, 389))  # часы остаются видны
        self.fill()
        self.window.show_all()
        drawer.attach(self.window, "projects", lambda: (self.fill(), self.path.grab_focus()), lambda: self.path)

    def submit(self):
        error = add(load(), self.path.get_text(), self.name.get_text())
        self.message.set_text(error)
        if not error:
            self.path.set_text("")
            self.name.set_text("")
            GLib.idle_add(lambda: self.fill() and False)

    def choose(self):
        dialog = Gtk.FileChooserDialog(title="Папка проекта", action=Gtk.FileChooserAction.SELECT_FOLDER)
        dialog.add_buttons("Отмена", Gtk.ResponseType.CANCEL, "Добавить", Gtk.ResponseType.OK)
        dialog.set_current_folder(str(pathlib.Path.home()))
        if dialog.run() == Gtk.ResponseType.OK:
            self.message.set_text(add(load(), dialog.get_filename(), self.name.get_text()))
            self.name.set_text("")
        dialog.destroy()
        self.fill()
        self.window.show()  # окно выбора спрятало карточку

    def remove(self, widget, project):
        if widget.get_label() == "×":  # второе нажатие подтверждает
            widget.set_label("убрать?")
            GLib.timeout_add(3000, lambda: widget.get_parent() and widget.set_label("×"))
            return
        save([p for p in load() if p != project])  # сама папка остаётся на месте
        GLib.idle_add(lambda: self.fill() and False)

    def fill(self):
        for child in self.list.get_children():
            child.destroy()
        items = load()
        for project in items:
            path = project["path"]
            row = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
            row.get_style_context().add_class("row")
            head = Gtk.Box(spacing=12)
            head.pack_start(label(" ".join([project["name"], *("#" + t for t in project["tags"])])), False, False, 0)
            head.pack_start(label(path.replace(str(pathlib.Path.home()), "~", 1), "muted"), True, True, 0)
            remove = Gtk.Button(label="×")
            remove.connect("clicked", self.remove, project)
            head.pack_end(remove, False, False, 0)
            row.pack_start(head, False, False, 0)
            actions = Gtk.Box(spacing=8)
            if not os.path.isdir(path):
                actions.pack_start(label("папки больше нет", "error"), False, False, 0)
            else:
                for name in EDITORS:
                    program = find(name)
                    if program:
                        actions.pack_start(button(name, lambda x=program, f=path: subprocess.Popen(
                            [x, f], start_new_session=True), "main"), False, False, 0)
                for name, resume in AGENTS:
                    program = find(name)
                    if program:
                        actions.pack_start(button(name, lambda x=program, f=path: in_terminal(f, x)),
                                           False, False, 0)
                        actions.pack_start(button(f"{name} resume", lambda x=program, f=path, a=resume:
                                                  in_terminal(f, x, *a)), False, False, 0)
                actions.pack_start(button("терминал", lambda f=path: in_terminal(f)), False, False, 0)
                if shutil.which("pcmanfm-qt"):
                    actions.pack_start(button("файлы", lambda f=path: subprocess.Popen(
                        ["pcmanfm-qt", f], start_new_session=True)), False, False, 0)
            row.pack_start(actions, False, False, 0)
            self.list.pack_start(row, False, False, 0)
        if not items:
            self.list.pack_start(label("Пока пусто. Впиши папку внизу или «выбрать папку…».", "muted"),
                                 False, False, 0)
        self.list.show_all()


if __name__ == "__main__":
    lock = open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-projects.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit(0)
    Projects(*(sys.argv[1:5] if len(sys.argv) > 4 else ["#282726", "#878580", "#cecdc3", "#da702c"]))
    Gtk.main()
