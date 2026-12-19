#!/usr/bin/env python3
"""Диспетчер задач — отдельная карточка из дока.

Показывает только процессы текущего пользователя, сложенные по имени программы.
«×» просит их завершиться (SIGTERM) после подтверждения.
"""
import fcntl
import os
import shutil
import signal
import subprocess
import sys
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
sys.dont_write_bytecode = True
import drawer  # noqa: E402

PAGE, TICKS = os.sysconf("SC_PAGE_SIZE"), os.sysconf("SC_CLK_TCK")
# без этих программ рабочий стол развалится: кнопки завершения у них нет
KEEP = {"sway", "swaybg", "waybar", "systemd", "(sd-pam)", "dbus-daemon", "dbus-broker", "dbus-broker-lau",
        "pipewire", "pipewire-pulse", "wireplumber", "Xwayland", "python3", "gtklock", "swayidle"}


def processes():
    """{pid: (имя, тики процессора, байты памяти)} для своих процессов."""
    found, me = {}, os.getuid()
    for entry in os.scandir("/proc"):
        if not entry.name.isdigit():
            continue
        try:
            if entry.stat().st_uid != me:
                continue
            with open(f"/proc/{entry.name}/stat") as f:
                head, tail = f.read().rsplit(")", 1)
            with open(f"/proc/{entry.name}/statm") as f:
                memory = f.read().split()
        except OSError:
            continue  # процесс успел завершиться
        fields = tail.split()
        # общие страницы вычитаем, иначе у многопроцессных программ память считается много раз
        found[int(entry.name)] = (head.split("(", 1)[1], int(fields[11]) + int(fields[12]),
                                  (int(memory[1]) - int(memory[2])) * PAGE)
    return found


def summarize(before, now, seconds):
    groups = {}
    for pid, (name, ticks, memory) in now.items():
        g = groups.setdefault(name, {"name": name, "cpu": 0.0, "memory": 0, "pids": []})
        old = before.get(pid)
        if old and old[0] == name and seconds > 0:
            g["cpu"] += max(ticks - old[1], 0) / TICKS / seconds / os.cpu_count() * 100
        g["memory"] += memory
        g["pids"].append(pid)
    return list(groups.values())


def finish(group):
    for pid in group["pids"]:
        try:
            with open(f"/proc/{pid}/comm") as f:
                if f.read().rstrip("\n") != group["name"]:
                    continue  # номер достался другой программе
            os.kill(pid, signal.SIGTERM)
        except OSError:
            pass


def size(value):
    return f"{value / 2**30:.1f} ГБ" if value >= 2**30 else f"{value / 2**20:.0f} МБ"


def css(background, muted, foreground, accent):
    return f"""
        .task {{ background: alpha({foreground}, 0.07); padding: 0 10px; }}
        button.current {{ background: alpha({accent}, 0.3); }}
        progressbar trough {{ background: alpha({foreground}, 0.14); border: none; min-height: 6px; min-width: 120px; }}
        progressbar progress {{ background: {accent}; border: none; min-height: 6px; }}
        """


class Tasks(Gtk.Box):
    def __init__(self, height):
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        self.key, self.armed, self.before, self.when = "cpu", None, processes(), time.monotonic()
        head = Gtk.Box(spacing=12)
        self.meters = {}
        for name in ("процессор", "память"):
            bar, value = Gtk.ProgressBar(valign=Gtk.Align.CENTER), self.label("", "muted")
            value.set_width_chars(14)
            for widget in (self.label(name, "muted"), bar, value):
                head.pack_start(widget, False, False, 0)
            self.meters[name] = (bar, value)
        self.sorts = {}
        for key, text in (("cpu", "по процессору"), ("memory", "по памяти")):
            self.sorts[key] = self.button(text, lambda k=key: self.sort(k))
        self.sorts["cpu"].get_style_context().add_class("current")
        controls = Gtk.Box(spacing=12)
        for key, text in (("cpu", "по процессору"), ("memory", "по памяти")):
            controls.pack_start(self.sorts[key], False, False, 0)
        if shutil.which("btop") or shutil.which("htop"):
            controls.pack_end(self.button("подробно", self.details), False, False, 0)
        self.pack_start(head, False, False, 0)
        self.pack_start(controls, False, False, 6)

        self.rows = []
        for _ in range(max(3, (height - 160) // 25)):
            row = Gtk.Box(spacing=12)
            row.get_style_context().add_class("task")
            name, cpu, memory = self.label(""), self.label("", "muted"), self.label("", "muted")
            name.set_ellipsize(3)
            for column, width in ((cpu, 8), (memory, 9)):
                column.set_width_chars(width)
                column.set_xalign(1)
            end = self.button("×", lambda: None)
            end.set_size_request(120, -1)
            row.pack_start(name, True, True, 0)
            for widget in (end, memory, cpu):
                row.pack_end(widget, False, False, 0)
            self.pack_start(row, False, False, 0)
            entry = {"name": name, "cpu": cpu, "memory": memory, "end": end, "group": None}
            end.connect("clicked", lambda _, e=entry: self.end(e))
            self.rows.append(entry)
        self.show_all()
        self.refresh(True)
        GLib.timeout_add_seconds(3, self.refresh)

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

    def details(self):
        program = "btop" if shutil.which("btop") else "htop"
        terminal = shutil.which("terminator")
        if terminal:
            subprocess.Popen([terminal, "-x", program], start_new_session=True)

    def sort(self, key):
        self.key, self.armed = key, None
        for name, button in self.sorts.items():
            context = button.get_style_context()
            context.add_class("current") if name == key else context.remove_class("current")
        self.refresh()

    def end(self, entry):
        group = entry["group"]
        if not group:
            return
        if self.armed and self.armed[0] is entry:  # второе нажатие подтверждает
            finish(self.armed[1])
            self.armed = None
            GLib.timeout_add(700, lambda: self.refresh() and False)
            return
        # пока ждём подтверждения, список не перестраивается под курсором
        self.armed = (entry, group, time.monotonic())
        entry["end"].set_label(f"завершить {len(group['pids'])}?" if len(group["pids"]) > 1 else "завершить?")

    def refresh(self, force=False):
        if not force and not self.get_mapped():
            return True  # вкладка скрыта
        if self.armed:
            if time.monotonic() - self.armed[2] < 4:
                return True
            self.armed = None
        now, when = processes(), time.monotonic()
        groups = summarize(self.before, now, when - self.when)
        self.before, self.when = now, when
        with open("/proc/meminfo") as f:
            info = {line.split(":")[0]: int(line.split()[1]) * 1024 for line in f}
        used = info["MemTotal"] - info["MemAvailable"]
        total = min(sum(g["cpu"] for g in groups), 100)
        for name, share, text in (("процессор", total / 100, f"{total:.0f}%"),
                                  ("память", used / info["MemTotal"], f"{size(used)} / {size(info['MemTotal'])}")):
            self.meters[name][0].set_fraction(share)
            self.meters[name][1].set_text(text)
        groups.sort(key=lambda g: g[self.key], reverse=True)
        for entry, group in zip(self.rows, groups + [None] * len(self.rows)):
            entry["group"] = group
            count = f"  ×{len(group['pids'])}" if group and len(group["pids"]) > 1 else ""
            entry["name"].set_text(group["name"] + count if group else "")
            entry["cpu"].set_text(f"{group['cpu']:.1f}%" if group else "")
            entry["memory"].set_text(size(group["memory"]) if group else "")
            entry["end"].set_label("×")
            keep = not group or group["name"] in KEEP
            entry["end"].set_opacity(0 if keep else 1)
            entry["end"].set_sensitive(not keep)
        return True



def main(background, muted, foreground, accent):
    style = f"""
        window {{ background: {background}; border-left: 3px solid {accent}; }}
        * {{ font-family: 'JetBrainsMono NF', monospace; font-size: 13px; border-radius: 0; outline: none;
             box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; }}
        label {{ color: {foreground}; }}
        .muted {{ color: {muted}; }}
        .title {{ font-weight: bold; font-size: 16px; }}
        button {{ background: alpha({foreground}, 0.07); border: none; padding: 3px 10px; min-height: 0; }}
        button:hover {{ background: alpha({accent}, 0.25); }}
        """ + css(background, muted, foreground, accent)
    provider = Gtk.CssProvider()
    provider.load_from_data(style.encode())
    Gtk.StyleContext.add_provider_for_screen(
        Gdk.Screen.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)
    screen = Gdk.Display.get_default().get_monitor(0).get_geometry()
    height = max(screen.height - 480, 389)  # часы остаются видны

    window = Gtk.Window()
    GtkLayerShell.init_for_window(window)
    root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10, margin=16)
    title = Gtk.Label(label="задачи", xalign=0)
    title.get_style_context().add_class("title")
    root.pack_start(title, False, False, 0)
    tasks = Tasks(height - 40)
    root.pack_start(tasks, True, True, 0)
    window.add(root)
    window.set_size_request(820, height)
    window.show_all()
    drawer.attach(window, "tasks", lambda: tasks.refresh(True))
    return window


if __name__ == "__main__":
    lock = open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-tasks.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit(0)
    main(*(sys.argv[1:5] if len(sys.argv) > 4 else ["#282726", "#878580", "#cecdc3", "#da702c"]))
    Gtk.main()
