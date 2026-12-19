"""Карточка-ящик: скрыта, пока её не позовут из дока (SIGUSR1 — показать/спрятать, SIGUSR2 — спрятать)."""
import json
import os
import signal
import subprocess
import threading
import time

import gi

gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell  # noqa: E402

DOCK = 90  # место под док


def runtime(name):
    return os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), f"chernila-{name}.pid")


def on_enter(entry, action):
    """Enter по самой клавише: в слое рабочего стола сигнал activate срабатывает не всегда."""
    def pressed(_, event):
        if event.keyval not in (Gdk.KEY_Return, Gdk.KEY_KP_Enter):
            return False
        action()
        return True
    entry.connect("key-press-event", pressed)


def watch(window):
    """Карточка не ходит за тобой: другой стол, щелчок в окно или новое окно её закрывают."""
    shown = [0.0]
    window.connect("show", lambda _: shown.__setitem__(0, time.monotonic()))

    def leave(event):
        change = event.get("change")
        # сразу после показа sway может вернуть фокус прежнему окну — это не уход
        if ("current" in event and change == "focus") or change == "new" or (
                change == "focus" and time.monotonic() - shown[0] > 1):
            window.hide()
        return False

    def read():
        try:
            events = subprocess.Popen(["swaymsg", "-r", "-m", "-t", "subscribe", '["workspace","window"]'],
                                      stdout=subprocess.PIPE, text=True)
        except OSError:
            return
        for line in events.stdout:
            try:
                GLib.idle_add(leave, json.loads(line))
            except ValueError:
                pass

    threading.Thread(target=read, daemon=True).start()


def keyboard_follows(window):
    """Открытая карточка держит клавиатуру, пока мышь не увели с неё.

    Sway сам отдаёт фокус слою только по щелчку, и набранное уходило в окно под карточкой.
    """
    def crossed(mode):
        def handler(_, event):
            if event.detail != Gdk.NotifyType.INFERIOR:  # переход между своими кнопками не считается
                GtkLayerShell.set_keyboard_mode(window, mode)
            return False
        return handler

    window.add_events(Gdk.EventMask.ENTER_NOTIFY_MASK | Gdk.EventMask.LEAVE_NOTIFY_MASK)
    window.connect("enter-notify-event", crossed(GtkLayerShell.KeyboardMode.EXCLUSIVE))
    window.connect("leave-notify-event", crossed(GtkLayerShell.KeyboardMode.ON_DEMAND))


def type_to(window, target):
    """Набор после щелчка по кнопке идёт в поле ввода: target() отдаёт это поле."""
    def pressed(_, event):
        char = chr(Gdk.keyval_to_unicode(event.keyval))
        shortcut = event.state & (Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.MOD1_MASK
                                  | Gdk.ModifierType.MOD4_MASK)
        if char.isprintable() and char != " " and not shortcut and not isinstance(
                window.get_focus(), (Gtk.Entry, Gtk.TextView)):
            entry = target()
            if entry:
                entry.grab_focus()
                entry.set_position(-1)
        return False  # дальше клавиша идёт в то, что теперь в фокусе
    window.connect("key-press-event", pressed)


def attach(window, name, on_show=None, typing=None):
    """Ставит окно по центру над доком и прячет его."""
    for edge in (GtkLayerShell.Edge.LEFT, GtkLayerShell.Edge.RIGHT, GtkLayerShell.Edge.TOP):
        GtkLayerShell.set_anchor(window, edge, False)
    GtkLayerShell.set_anchor(window, GtkLayerShell.Edge.BOTTOM, True)
    GtkLayerShell.set_margin(window, GtkLayerShell.Edge.BOTTOM, DOCK)
    # поверх окон, чтобы открытое из поиска было видно; Esc закрывает
    GtkLayerShell.set_layer(window, GtkLayerShell.Layer.TOP)
    keyboard_follows(window)
    window.connect("key-press-event", lambda w, e: e.keyval == Gdk.KEY_Escape and w.hide())
    if typing:
        type_to(window, typing)
    window.hide()
    watch(window)

    def toggle(show):
        visible = not window.get_visible() if show else False
        window.set_visible(visible)
        if visible:
            GtkLayerShell.set_keyboard_mode(window, GtkLayerShell.KeyboardMode.EXCLUSIVE)
        if visible and on_show:
            on_show()
        return True

    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, toggle, True)
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR2, toggle, False)
    with open(runtime(name), "w") as f:
        f.write(str(os.getpid()))


def send(name, sig):
    try:
        with open(runtime(name)) as f:
            pid = int(f.read())
        with open(f"/proc/{pid}/cmdline", "rb") as f:
            if b"sway/" not in f.read():
                return False  # номер достался чужой программе
        os.kill(pid, sig)
        return True
    except (OSError, ValueError):
        return False


def toggle(name, others):
    for other in others:
        if other != name:
            send(other, signal.SIGUSR2)
    return send(name, signal.SIGUSR1)
