#!/usr/bin/env python3
"""Календарь по щелчку на времени: дни с делами отмечены, дело можно записать на выбранный день."""
import datetime
import fcntl
import os
import sys
import uuid

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
sys.dont_write_bytecode = True
import desk  # noqa: E402
import drawer  # noqa: E402

ALL_DAY = "23:59"


def on_day(text, day, now):
    """Дело на выбранный день: «созвон 15:00 #работа». Без времени — до конца дня."""
    task = desk.parse_task(text, now)
    clock = task["due"][11:] or ALL_DAY
    task["due"] = f"{day.isoformat()}T{clock}"
    return task


def marked(tasks, year, month):
    days = set()
    for t in tasks:
        if t["due"] and t["column"] != "done":
            when = datetime.datetime.fromisoformat(t["due"])
            if (when.year, when.month) == (year, month):
                days.add(when.day)
    return days


class Agenda:
    def __init__(self, background, muted, foreground, accent):
        css = f"""
        window {{ background: {background}; border-left: 3px solid {accent}; }}
        * {{ font-family: 'JetBrainsMono NF', monospace; font-size: 13px; border-radius: 0; outline: none;
             box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; }}
        label {{ color: {foreground}; }}
        .muted {{ color: {muted}; }} .title {{ font-weight: bold; font-size: 16px; }}
        calendar {{ background: {background}; color: {foreground}; border: none; padding: 4px; }}
        calendar.header {{ border-bottom: 1px solid alpha({foreground}, 0.15); }}
        calendar.button {{ color: {accent}; background: none; }}
        calendar.highlight {{ color: {muted}; }}
        calendar:indeterminate {{ color: alpha({foreground}, 0.25); }}
        calendar:selected {{ background: {accent}; color: {background}; }}
        .item {{ background: alpha({foreground}, 0.07); padding: 6px 10px; }}
        button {{ background: alpha({foreground}, 0.07); border: none; padding: 3px 10px; min-height: 0; }}
        button.main {{ background: alpha({accent}, 0.3); }}
        entry {{ background: alpha({foreground}, 0.07); color: {foreground}; border: none; min-height: 28px;
                border-bottom: 2px solid alpha({foreground}, 0.2); caret-color: {accent}; }}
        entry:focus {{ border-bottom-color: {accent}; }}
        """
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode())
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)

        self.window = Gtk.Window()
        GtkLayerShell.init_for_window(self.window)
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10, margin=16)
        self.title = desk.label("", "title")
        root.pack_start(self.title, False, False, 0)
        self.calendar = Gtk.Calendar(show_week_numbers=False)
        self.calendar.connect("day-selected", lambda _: self.fill())
        self.calendar.connect("month-changed", lambda _: self.fill())
        root.pack_start(self.calendar, False, False, 0)
        self.list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        root.pack_start(self.list, False, False, 0)
        line = Gtk.Box(spacing=8)
        self.entry = Gtk.Entry(placeholder_text="созвон 15:00", width_chars=10)
        drawer.on_enter(self.entry, self.add)
        line.pack_start(self.entry, True, True, 0)
        line.pack_start(desk.button("добавить", self.add, "main"), False, False, 0)
        root.pack_start(line, False, False, 0)

        self.window.add(root)
        self.window.set_size_request(340, -1)
        self.window.show_all()
        drawer.attach(self.window, "calendar", lambda: (self.today(), self.entry.grab_focus()),
                      lambda: self.entry)  # печатать сразу
        # не над доком, а под часами в панели
        GtkLayerShell.set_anchor(self.window, GtkLayerShell.Edge.BOTTOM, False)
        for edge, margin in ((GtkLayerShell.Edge.TOP, 8), (GtkLayerShell.Edge.RIGHT, 16)):
            GtkLayerShell.set_anchor(self.window, edge, True)
            GtkLayerShell.set_margin(self.window, edge, margin)

    def day(self):
        year, month, day = self.calendar.get_date()  # месяц с нуля
        return datetime.date(year, month + 1, day) if day else None

    def today(self):
        now = datetime.date.today()
        self.calendar.select_month(now.month - 1, now.year)
        self.calendar.select_day(now.day)
        self.fill()

    def fill(self):
        day = self.day()
        tasks = desk.load_board()
        year, month, _ = self.calendar.get_date()
        self.calendar.clear_marks()
        for number in marked(tasks, year, month + 1):
            self.calendar.mark_day(number)
        for child in self.list.get_children():
            child.destroy()
        if not day:
            return
        self.title.set_text(f"{desk.DAYS[day.weekday()]}, {day.day} {desk.MONTHS[day.month - 1]}")
        found = sorted((t for t in tasks if t["due"].startswith(day.isoformat())), key=lambda t: t["due"])
        for t in found:
            clock = "весь день" if t["due"].endswith(ALL_DAY) else t["due"][11:]
            text = desk.label(f"{clock}  {t['title']}", "muted" if t["column"] == "done" else None,
                              wrap=True, wrap_mode=2, max_width_chars=32)
            text.get_style_context().add_class("item")
            self.list.pack_start(text, False, False, 0)
        if not found:
            self.list.pack_start(desk.label("на этот день дел нет", "muted"), False, False, 0)
        self.list.show_all()
        self.window.resize(340, 1)

    def add(self):
        day = self.day()
        task = on_day(self.entry.get_text(), day, datetime.datetime.now()) if day else None
        if not task or not task["title"]:
            return
        desk.save_board(desk.load_board() + [dict(task, id=uuid.uuid4().hex[:8], column="todo", sheet="")])
        self.entry.set_text("")
        GLib.idle_add(lambda: self.fill() and False)


if __name__ == "__main__":
    lock = open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-calendar.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit(0)
    Agenda(*(sys.argv[1:5] if len(sys.argv) > 4 else ["#282726", "#878580", "#cecdc3", "#da702c"]))
    Gtk.main()
