#!/usr/bin/env python3
"""Карточка управления на рабочем столе. Аргументы: цвета фона, подписей, текста и акцента."""
import fcntl
import glob
import os
import pathlib
import shutil
import subprocess
import sys
import threading
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, Gio, GLib, Gtk, GtkLayerShell  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
sys.dont_write_bytecode = True

import drawer  # noqa: E402

# слева карточка клавиш (кончается на 327px), справа стикеры (828px), между всеми по 20px
LEFT, BOARD, HEIGHT, GAP = 347, 828, 389, 20
SINK, SOURCE = "@DEFAULT_AUDIO_SINK@", "@DEFAULT_AUDIO_SOURCE@"


def output(*command):
    try:
        return subprocess.run(command, capture_output=True, text=True, timeout=3).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def run(*command):
    try:
        subprocess.Popen(command, stdout=subprocess.DEVNULL, start_new_session=True)
    except OSError as error:
        print(error, file=sys.stderr)


def bluetooth_on():
    return ": no" in output("rfkill", "list", "bluetooth").split("Soft blocked", 1)[-1].split("\n")[0]


def no_sleep_on():
    return '"alt": "on"' in output("inhibit-idle").replace('":"', '": "')


# подпись, «включено ли», команда включения, команда выключения
TOGGLES = [
    ("Wi-Fi", lambda: output("nmcli", "radio", "wifi") == "enabled",
     ["nmcli", "radio", "wifi", "on"], ["nmcli", "radio", "wifi", "off"]),
    ("Bluetooth", bluetooth_on, ["rfkill", "unblock", "bluetooth"], ["rfkill", "block", "bluetooth"]),
    ("Не беспокоить", lambda: "do-not-disturb" in output("makoctl", "mode"),
     ["makoctl", "mode", "-a", "do-not-disturb"], ["makoctl", "mode", "-r", "do-not-disturb"]),
    ("Тёплый свет", lambda: bool(output("pgrep", "-x", "wlsunset")),
     ["/usr/share/sway/scripts/sunset.sh", "toggle"], ["/usr/share/sway/scripts/sunset.sh", "toggle"]),
    ("Авто-яркость", lambda: output("systemctl", "--user", "is-active", "wluma") == "active",
     ["systemctl", "--user", "enable", "--now", "wluma"], ["systemctl", "--user", "disable", "--now", "wluma"]),
    ("Не засыпать", no_sleep_on, ["inhibit-idle", "interactive"], ["inhibit-idle", "off"]),
    ("Микрофон", lambda: (v := output("wpctl", "get-volume", SOURCE)) != "" and "MUTED" not in v,
     ["wpctl", "set-mute", SOURCE, "0"], ["wpctl", "set-mute", SOURCE, "1"]),
]


def volume():
    parts = output("wpctl", "get-volume", SINK).split()
    return round(float(parts[1]) * 100) if len(parts) > 1 else None


def brightness():
    parts = output("brightnessctl", "-m").split(",")
    return int(parts[3].rstrip("%")) if len(parts) > 3 else None


SLIDERS = [("Звук", 0, volume, lambda v: run("wpctl", "set-volume", SINK, f"{v}%")),
           ("Яркость", 5, brightness, lambda v: run("brightnessctl", "-q", "set", f"{v}%"))]


def desktop_app(pattern):
    for folder in (pathlib.Path.home() / ".local/share/applications", pathlib.Path("/usr/share/applications")):
        for path in sorted(glob.glob(str(folder / pattern))):
            app = Gio.DesktopAppInfo.new_from_filename(path)
            if app:
                return lambda app=app: app.launch([], None)
    return None


def program(name):
    return (lambda: run(name)) if shutil.which(name) else None


def launchers():
    board = str(pathlib.Path.home() / ".config/sway/chernila/board.sh")
    found = [("терминал", program("terminator")), ("chrome", program("google-chrome-stable")),
             ("webstorm", desktop_app("jetbrains-webstorm*.desktop")),
             ("goland", desktop_app("jetbrains-goland*.desktop")),
             ("telegram", desktop_app("org.telegram.desktop*.desktop")),
             ("файлы", program("pcmanfm-qt")),
             ("доска", (lambda: run(board)) if shutil.which("rnote") else None)]
    return [(label, start) for label, start in found if start]


class Panel:
    def __init__(self, background, muted, foreground, accent):
        css = f"""
        window {{ background: {background}; border-left: 3px solid {accent}; }}
        * {{ font-family: 'JetBrainsMono NF', monospace; font-size: 13px; border-radius: 0;
             box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; }}
        label {{ color: {foreground}; }}
        .title {{ font-weight: bold; font-size: 16px; }}
        .muted {{ color: {muted}; }}
        button {{ background: alpha({foreground}, 0.07); border: none; padding: 5px 4px; min-height: 0; }}
        button:hover {{ background: alpha({accent}, 0.25); }}
        switch {{ background: alpha({foreground}, 0.14); border: none; min-width: 42px; min-height: 20px;
                 font-size: 0; }}
        switch:checked {{ background: {accent}; }}
        switch slider {{ background: {foreground}; border: none; min-width: 18px; min-height: 18px; margin: 1px; }}
        switch image {{ color: transparent; }}
        scale {{ padding: 6px 0; }}
        scale trough {{ background: alpha({foreground}, 0.14); border: none; min-height: 6px; }}
        scale highlight {{ background: {accent}; border: none; min-height: 6px; }}
        scale slider {{ background: {foreground}; border: none; min-width: 10px; min-height: 16px; margin: -5px 0; }}
        """
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode())
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)

        screen = Gdk.Display.get_default().get_monitor(0).get_geometry()
        self.window = Gtk.Window()
        GtkLayerShell.init_for_window(self.window)
        GtkLayerShell.set_layer(self.window, GtkLayerShell.Layer.BOTTOM)
        for edge, margin in ((GtkLayerShell.Edge.BOTTOM, GAP), (GtkLayerShell.Edge.LEFT, LEFT)):
            GtkLayerShell.set_anchor(self.window, edge, True)
            GtkLayerShell.set_margin(self.window, edge, margin)
        self.window.set_size_request(max(560, screen.width - LEFT - BOARD - 2 * GAP), HEIGHT)

        self.syncing, self.touched, self.busy = False, {}, False
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14, margin=16)
        root.set_margin_start(20)
        root.pack_start(self.label("управление", "title"), False, False, 0)
        columns = Gtk.Box(spacing=36)
        root.pack_start(columns, True, True, 0)

        toggles = Gtk.Grid(row_spacing=14, column_spacing=18, valign=Gtk.Align.START, halign=Gtk.Align.START)
        self.switches = []
        for row, (name, read, on, off) in enumerate(TOGGLES):
            switch = Gtk.Switch(halign=Gtk.Align.END, valign=Gtk.Align.CENTER)
            switch.connect("notify::active", self.toggled, name, on, off)
            text = self.label(name)
            text.set_hexpand(True)
            toggles.attach(text, 0, row, 1, 1)
            toggles.attach(switch, 1, row, 1, 1)
            self.switches.append((name, switch, read))
        toggles.set_size_request(210, -1)
        toggles.set_hexpand(False)
        columns.pack_start(toggles, False, False, 0)

        right = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        columns.pack_start(right, True, True, 0)
        self.sliders = []
        for name, lowest, read, write in SLIDERS:
            head = Gtk.Box()
            value = self.label("", "muted")
            head.pack_start(self.label(name), False, False, 0)
            head.pack_end(value, False, False, 0)
            scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, lowest, 100, 1)
            scale.set_draw_value(False)
            scale.connect("value-changed", self.slid, name, value, write)
            right.pack_start(head, False, False, 0)
            right.pack_start(scale, False, False, 0)
            self.sliders.append((name, scale, value, read))

        self.track = self.label("", "title")
        self.artist = self.label("", "muted")
        for text in (self.track, self.artist):
            text.set_ellipsize(3)
            text.set_max_width_chars(30)
        buttons = Gtk.Box(spacing=8, homogeneous=True)
        for label, action in (("⏮", "previous"), ("⏯", "play-pause"), ("⏭", "next")):
            button = Gtk.Button(label=label)
            button.connect("clicked", lambda _, a=action: (run("playerctl", a), self.later()))
            buttons.pack_start(button, True, True, 0)
        music = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6, margin_top=14)
        for widget in (self.track, self.artist, buttons):
            music.pack_start(widget, False, False, 0)
        right.pack_start(music, False, False, 0)

        row = Gtk.Box(spacing=8, homogeneous=True)
        for label, start in launchers():
            button = Gtk.Button(label=label)
            button.connect("clicked", lambda _, s=start: s())
            row.pack_start(button, True, True, 0)
        root.pack_end(row, False, False, 0)

        self.window.add(root)
        self.window.show_all()
        self.refresh()
        GLib.timeout_add_seconds(3, self.refresh)

    @staticmethod
    def label(text, style=None):
        label = Gtk.Label(label=text, xalign=0)
        if style:
            label.get_style_context().add_class(style)
        return label

    def toggled(self, switch, _, name, on, off):
        if self.syncing:
            return
        self.touched[name] = time.monotonic()
        run(*(on if switch.get_active() else off))
        self.later()

    def slid(self, scale, name, value, write):
        value.set_text(f"{int(scale.get_value())}%")
        if not self.syncing:
            self.touched[name] = time.monotonic()
            write(int(scale.get_value()))

    def later(self):
        GLib.timeout_add(3500, lambda: self.refresh() and False)

    def refresh(self):
        """Читаем состояние в фоне, чтобы карточка не подвисала."""
        if not self.busy:
            self.busy = True
            threading.Thread(target=self.read, daemon=True).start()
        return True

    def read(self):
        state = {}
        try:
            for name, _, read in self.switches:
                state[name] = read()
            for name, _, _, read in self.sliders:
                state[name] = read()
            playing = output("playerctl", "metadata", "--format", "{{title}}\n{{artist}}").split("\n")
            state["music"] = (playing + [""])[:2]
        finally:
            GLib.idle_add(self.apply, state)

    def apply(self, state):
        self.busy, self.syncing = False, True
        fresh = lambda name: time.monotonic() - self.touched.get(name, 0) > 3
        for name, switch, _ in self.switches:
            if name in state and fresh(name):
                switch.set_active(state[name])
        for name, scale, value, _ in self.sliders:
            if state.get(name) is not None and fresh(name):
                scale.set_value(state[name])
                value.set_text(f"{int(scale.get_value())}%")
        title, artist = state.get("music", ["", ""])
        self.track.set_text(title or "Ничего не играет")
        self.artist.set_text(artist)
        self.syncing = False
        return False


if __name__ == "__main__":
    lock = open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-panel.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit(0)
    card = Panel(*(sys.argv[1:5] if len(sys.argv) > 4 else ["#282726", "#878580", "#cecdc3", "#da702c"]))
    drawer.attach(card.window, "panel")
    Gtk.main()
