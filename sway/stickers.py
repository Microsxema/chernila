#!/usr/bin/env python3
"""Доска стикеров на рабочем столе. Аргументы: цвета доски, подписей, текста и акцента."""
import fcntl
import json
import os
import pathlib
import signal
import subprocess
import sys
import time
import urllib.parse
import uuid

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GdkPixbuf, GLib, Gtk, GtkLayerShell  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
sys.dont_write_bytecode = True

import drawer  # noqa: E402

HEIGHT, MARGIN = 798, 90  # по высоте монитора пересчитывается при запуске
W, H, TALL, TOP, GAP, COLUMNS = 260, 176, 362, 50, 10, 3  # TALL: стикер с картинкой
COLORS = ["#da702c", "#d0a215", "#879a39", "#3aa99f", "#4385be", "#ce5d97"]  # Flexoki 400
NOTES = pathlib.Path.home() / "Notes"
STORE, TRASH = NOTES / "stickers.json", NOTES / "stickers-deleted.txt"
IMAGES = NOTES / "images"
SHOT = 'grim -g "$(slurp)" "$1"'  # выделить область мышью


def sheets():
    """Листы доски: папки хранилища заметок. Пустое имя — общий лист."""
    return [""] + sorted(p.name for p in NOTES.iterdir()
                         if p.is_dir() and p != IMAGES and not p.name.startswith("."))


def register_vault():
    """Добавляет ~/Notes в список хранилищ Obsidian. False — пока нельзя (Obsidian открыт)."""
    config = pathlib.Path.home() / ".config/obsidian/obsidian.json"
    try:
        data = json.loads(config.read_text(encoding="utf-8"))
    except FileNotFoundError:
        data = {}
    except ValueError:
        return False  # не трогаем то, что не смогли прочитать
    vaults = data.setdefault("vaults", {})
    if any(pathlib.Path(v.get("path", "")) == NOTES for v in vaults.values()):
        return True
    if subprocess.run(["pgrep", "-f", r"obsidian/app\.asar"], capture_output=True).returncode == 0:
        return False  # открытый Obsidian перезапишет файл
    vaults[uuid.uuid4().hex[:16]] = {"path": str(NOTES), "ts": int(time.time() * 1000)}
    config.parent.mkdir(parents=True, exist_ok=True)
    if config.exists():
        config.with_suffix(".json.bak").write_bytes(config.read_bytes())
    tmp = config.with_suffix(".tmp")
    tmp.write_text(json.dumps(data), encoding="utf-8")
    os.replace(tmp, config)
    return True


def load():
    try:
        return [{"x": int(n["x"]), "y": int(n["y"]), "color": int(n["color"]), "text": str(n["text"]), "image": str(n.get("image", "")), "sheet": str(n.get("sheet", ""))}
                for n in json.loads(STORE.read_text(encoding="utf-8"))]
    except FileNotFoundError:
        return []
    except (ValueError, KeyError, TypeError):
        STORE.rename(STORE.with_suffix(".broken"))  # не затираем то, что не смогли прочитать
        return []


class Board:
    def __init__(self, background, muted, foreground, accent):
        global HEIGHT  # от панели до нижнего края
        HEIGHT = max(Gdk.Display.get_default().get_monitor(0).get_geometry().height - 390 - MARGIN, 389)  # часы остаются видны
        NOTES.mkdir(exist_ok=True)
        css = (f"window {{ background: {background}; border-left: 3px solid {accent}; }}"
               f"* {{ font-family: 'JetBrainsMono NF', monospace; font-size: 13px; }}"
               f"button {{ background: none; border: none; border-radius: 0; box-shadow: none;"
               f" text-shadow: none; padding: 0 6px; min-height: 0; min-width: 0; color: {muted}; }}"
               f"button label {{ color: {muted}; }}"
               f"button:hover label {{ color: {accent}; }}"
               f"window.viewer {{ background: alpha({background}, 0.96); border: none; }}"
               f".viewer button {{ padding: 4px 16px; }}"
               f".viewer button label {{ font-size: 36px; color: {foreground}; }}"
               f".title {{ color: {foreground}; font-weight: bold; font-size: 16px; }}"
               f".sticker {{ background: mix({background}, {foreground}, 0.07); border: 1px solid alpha({foreground}, 0.35);"
               f" border-top-width: 3px; }}"
               f".grid {{ background-color: mix({background}, black, 0.4); border: 1px solid alpha({foreground}, 0.4);"
               f" background-image: linear-gradient(to right, alpha({foreground}, 0.13) 1px, transparent 1px),"
               f" linear-gradient(to bottom, alpha({foreground}, 0.13) 1px, transparent 1px);"
               f" background-size: 41px 41px; }}"
               f".tree {{ background: alpha(black, 0.18); border: 1px solid alpha({foreground}, 0.25); }}"
               f".tree button {{ padding: 3px 8px; }}"
               f".tree button.current {{ background: alpha({accent}, 0.18); }}"
               f".tree button.current label {{ color: {foreground}; font-weight: bold; }}"
               f".tree entry {{ background: alpha({foreground}, 0.07); color: {foreground}; border: none;"
               f" min-height: 24px; caret-color: {accent}; }}"
               f".editor {{ background: mix({background}, black, 0.4); border: 1px solid alpha({foreground}, 0.4); }}"
               f".editor textview, .editor textview text {{ background: transparent; color: {foreground};"
               f" caret-color: {accent}; font-size: 14px; }}"
               f".editor textview text selection {{ background: {accent}; color: {background}; }}"
               f".editor .name {{ color: {foreground}; font-weight: bold; }}"
               f"button.add {{ background: alpha({foreground}, 0.1); border: 1px solid alpha({foreground}, 0.25);"
               f" padding: 2px 10px; }}"
               f".sticker textview, .sticker textview text {{ background: transparent;"
               f" color: {foreground}; caret-color: {accent}; }}"
               f".sticker textview text selection {{ background: {accent}; color: {background}; }}")
        for i, color in enumerate(COLORS):
            css += f".c{i} {{ border-top-color: {color}; }}"
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode())
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)

        self.window = Gtk.Window()
        GtkLayerShell.init_for_window(self.window)
        GtkLayerShell.set_layer(self.window, GtkLayerShell.Layer.BOTTOM)
        for edge in (GtkLayerShell.Edge.BOTTOM, GtkLayerShell.Edge.RIGHT):
            GtkLayerShell.set_anchor(self.window, edge, True)
            GtkLayerShell.set_margin(self.window, edge, MARGIN)
        GtkLayerShell.set_keyboard_mode(self.window, GtkLayerShell.KeyboardMode.ON_DEMAND)
        self.fixed = Gtk.Fixed()
        self.grid = Gtk.EventBox()  # клетчатое поле под стикерами
        self.grid.get_style_context().add_class("grid")
        self.grid.connect("button-press-event",
                          lambda _, e: e.type == Gdk.EventType._2BUTTON_PRESS and self.new())
        self.fixed.put(self.grid, W + 18, TOP - 7)
        self.tree = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, margin=6)
        scroll = Gtk.ScrolledWindow()
        scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        scroll.add(self.tree)
        scroll.get_style_context().add_class("tree")
        scroll.set_size_request(W - 4, HEIGHT - TOP - 2)
        self.fixed.put(scroll, 10, TOP - 7)
        title = Gtk.Label(label="стикеры")
        title.get_style_context().add_class("title")
        self.fixed.put(title, 16, 16)
        add = Gtk.Button(label="+ добавить")
        add.get_style_context().add_class("add")
        add.connect("clicked", lambda _: self.new())
        self.fixed.put(add, 140, 13)
        self.add = add
        self.window.add(self.fixed)
        self.notes, self.boxes, self.width, self.sheet, self.editor = [], [], 0, "", None
        self.all = load()
        self.show_sheet("")
        self.fill_tree()
        self.window.show_all()

    def show_sheet(self, name):
        self.close_note()
        for box in self.boxes:
            box.destroy()
        self.sheet, self.notes, self.boxes = name, [], []
        for note in [n for n in self.all if n["sheet"] == name]:
            height = self.size(note)[1]
            if (not W + 24 <= note["x"] <= 12 + 2 * (W + 12) or not TOP <= note["y"] <= HEIGHT - height
                    or any(self.overlap(note["x"], note["y"], height, other) for other in self.notes)):
                note["x"], note["y"] = self.free_slot(note)
            self.place(note)
        self.fit()

    def fill_tree(self):
        for child in self.tree.get_children():
            child.destroy()
        for name in sheets():
            current = name == self.sheet
            self.tree_button(("▾ " if current else "▸ ") + (name or "общий"), lambda n=name: self.open_sheet(n),
                             "current" if current else None)
            if current:
                for path in sorted((NOTES / name).glob("*.md")):
                    self.tree_button("    " + path.stem, lambda p=path: self.open_note(p))
                note = Gtk.Entry(placeholder_text="    + заметка", width_chars=10)
                drawer.on_enter(note, lambda e=note: self.add_note(e))
                self.tree.pack_start(note, False, False, 2)
        entry = Gtk.Entry(placeholder_text="+ новый лист", width_chars=10)
        drawer.on_enter(entry, lambda e=entry: self.add_sheet(e))
        self.tree.pack_start(entry, False, False, 4)
        self.tree.show_all()

    def tree_button(self, text, action, style=None):
        button = Gtk.Button(label=text)
        button.get_child().set_xalign(0)
        button.get_child().set_ellipsize(3)
        if style:
            button.get_style_context().add_class(style)
        button.connect("clicked", lambda _: action())
        self.tree.pack_start(button, False, False, 0)

    def open_sheet(self, name):
        self.show_sheet(name)
        self.save()
        GLib.idle_add(self.fill_tree)  # не удаляем кнопку внутри её же обработчика

    def add_sheet(self, entry):
        name = entry.get_text().strip()
        if not name or "/" in name or name.startswith(".") or name == IMAGES.name:
            return
        (NOTES / name).mkdir(exist_ok=True)
        self.open_sheet(name)

    def add_note(self, entry):
        name = entry.get_text().strip()
        if not name or "/" in name or name.startswith("."):
            return
        path = NOTES / self.sheet / f"{name}.md"
        path.touch()
        self.open_note(path)
        GLib.idle_add(self.fill_tree)

    def open_note(self, path):
        """Блокнот поверх клетки; текст сохраняется сам."""
        self.close_note()
        try:
            content = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            return
        known = {"mtime": path.stat().st_mtime_ns}
        view = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD_CHAR, left_margin=12, right_margin=12,
                            top_margin=8, bottom_margin=8)
        buffer = view.get_buffer()
        buffer.set_text(content)

        def write(_):
            try:
                if path.stat().st_mtime_ns != known["mtime"]:  # файл меняли в другом месте
                    path.with_name(f"{path.stem} (копия {time.strftime('%H%M%S')}).md").write_bytes(path.read_bytes())
            except FileNotFoundError:
                pass
            tmp = path.with_name(f".{path.name}.tmp")
            tmp.write_text(buffer.get_text(*buffer.get_bounds(), False), encoding="utf-8")
            os.replace(tmp, path)
            known["mtime"] = path.stat().st_mtime_ns

        def reread(*_):
            if path.exists() and path.stat().st_mtime_ns != known["mtime"]:
                buffer.handler_block(changed)
                buffer.set_text(path.read_text(encoding="utf-8"))
                buffer.handler_unblock(changed)
                known["mtime"] = path.stat().st_mtime_ns

        changed = buffer.connect("changed", write)
        view.connect("focus-in-event", reread)

        panel = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        panel.get_style_context().add_class("editor")
        panel.set_size_request(self.width - W - 31, HEIGHT - TOP - 2)
        head = Gtk.Box(spacing=8, margin=4)
        title = Gtk.Label(label=path.stem, xalign=0, margin_start=8, ellipsize=3)
        title.get_style_context().add_class("name")
        head.pack_start(title, True, True, 0)
        for text, action in (("×", self.close_note), ("в Obsidian", lambda: self.in_obsidian(path))):
            button = Gtk.Button(label=text)
            button.connect("clicked", lambda _, act=action: act())
            head.pack_end(button, False, False, 0)
        scroll = Gtk.ScrolledWindow()
        scroll.add(view)
        panel.pack_start(head, False, False, 0)
        panel.pack_start(scroll, True, True, 0)
        for box in self.boxes:
            box.hide()
        self.fixed.put(panel, W + 18, TOP - 7)
        panel.show_all()
        self.editor = panel
        view.grab_focus()
        return view

    def close_note(self):
        if self.editor:
            self.editor.destroy()
            self.editor = None
            for box in self.boxes:
                box.show()

    def in_obsidian(self, path):
        if not register_vault():
            self.tree.pack_start(Gtk.Label(label="закрой Obsidian и\nнажми ещё раз", xalign=0), False, False, 4)
            self.tree.show_all()
            return
        subprocess.Popen(["xdg-open", "obsidian://open?path=" + urllib.parse.quote(str(path), safe="")])

    def open_from_search(self):
        """Поиск на столе просит показать лист или заметку."""
        try:
            with open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-open.json")) as f:
                want = json.load(f)
        except (OSError, ValueError):
            return True
        self.window.show()
        if want["sheet"] in sheets():
            self.open_sheet(want["sheet"])
        if want["note"]:
            self.open_note(pathlib.Path(want["note"]))
        return True

    @staticmethod
    def size(note):
        return W, TALL if note["image"] else H

    def view(self, path):
        """Картинка поверх всех окон; закрывается Esc, крестиком или кликом."""
        screen = Gdk.Display.get_default().get_monitor(0).get_geometry()
        try:
            _, width, height = GdkPixbuf.Pixbuf.get_file_info(path)
            scale = min(1, (screen.width - 120) / width, (screen.height - 160) / height)
            pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_size(path, round(width * scale), round(height * scale))
        except (GLib.Error, TypeError, ZeroDivisionError):
            return None  # файл удалён или это не картинка
        viewer = Gtk.Window()
        viewer.get_style_context().add_class("viewer")
        GtkLayerShell.init_for_window(viewer)
        GtkLayerShell.set_layer(viewer, GtkLayerShell.Layer.OVERLAY)
        GtkLayerShell.set_exclusive_zone(viewer, -1)
        for edge in (GtkLayerShell.Edge.TOP, GtkLayerShell.Edge.BOTTOM,
                     GtkLayerShell.Edge.LEFT, GtkLayerShell.Edge.RIGHT):
            GtkLayerShell.set_anchor(viewer, edge, True)
        GtkLayerShell.set_keyboard_mode(viewer, GtkLayerShell.KeyboardMode.EXCLUSIVE)
        overlay = Gtk.Overlay()
        overlay.add(Gtk.Image.new_from_pixbuf(pixbuf))
        close = Gtk.Button(label="×", halign=Gtk.Align.END, valign=Gtk.Align.START, margin=16)
        close.connect("clicked", lambda _: viewer.destroy())
        overlay.add_overlay(close)
        viewer.add(overlay)
        viewer.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
        viewer.connect("button-press-event", lambda *_: viewer.destroy())
        viewer.connect("key-press-event",
                       lambda _, event: event.keyval == Gdk.KEY_Escape and viewer.destroy())
        viewer.show_all()
        return viewer

    def free_slot(self, note):
        """Первое место в сетке, где стикер никого не накрывает."""
        _, height = self.size(note)
        for column in range(1, COLUMNS):
            for y in range(TOP, HEIGHT - height, H + GAP):
                x = 12 + column * (W + 12)
                if not any(self.overlap(x, y, height, other) for other in self.notes if other is not note):
                    return x, y
        step = 16 * (len(self.notes) % 8)
        return W + 24 + step, TOP + step // 4

    def overlap(self, x, y, height, other):
        width, other_height = self.size(other)
        return abs(x - other["x"]) < width and y < other["y"] + other_height and other["y"] < y + height

    def fit(self):
        """Три колонки всегда: слева от доски стоит карточка управления."""
        self.width = 12 + COLUMNS * (W + 12)
        self.fixed.move(self.add, self.width - 118, 13)
        self.grid.set_size_request(self.width - W - 31, HEIGHT - TOP - 2)
        self.window.set_size_request(self.width, HEIGHT)
        self.window.resize(self.width, HEIGHT)

    def save(self):
        tmp = STORE.with_suffix(".tmp")
        tmp.write_text(json.dumps(self.all, ensure_ascii=False, indent=1), encoding="utf-8")
        os.replace(tmp, STORE)

    def new(self):
        self.close_note()
        note = {"x": 0, "y": 0, "color": len(self.notes) % len(COLORS), "text": "", "image": "", "sheet": self.sheet}
        note["x"], note["y"] = self.free_slot(note)
        self.all.append(note)
        text = self.place(note)
        self.fit()
        self.save()
        text.grab_focus()
        return text

    def place(self, note):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        box.set_size_request(*self.size(note))
        context = box.get_style_context()
        context.add_class("sticker")
        context.add_class(f"c{note['color'] % len(COLORS)}")

        handle = Gtk.EventBox()
        handle.set_visible_window(False)
        bar = Gtk.Box()
        bar.pack_start(Gtk.Label(label=""), True, True, 0)
        close = Gtk.Button(label="×")
        bar.pack_end(close, False, False, 0)
        shot = Gtk.Button(label="снимок")
        bar.pack_start(shot, False, False, 0)
        bar.reorder_child(shot, 0)
        handle.add(bar)
        handle.set_size_request(-1, 22)

        text = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD_CHAR, left_margin=10, right_margin=10)
        text.get_buffer().set_text(note["text"])
        scroll = Gtk.ScrolledWindow()
        scroll.add(text)
        picture = Gtk.EventBox()
        picture.set_visible_window(False)
        picture.set_no_show_all(True)

        def show_image():
            for child in picture.get_children():
                child.destroy()
            try:
                pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_size(note["image"], W - 16, 220)
            except GLib.Error:
                return picture.hide()  # картинки нет или файл удалён
            image = Gtk.Image.new_from_pixbuf(pixbuf)
            image.show()
            picture.add(image)
            picture.show()

        def attach(path):
            note["image"] = str(path)
            box.set_size_request(*self.size(note))
            show_image()
            others = [other for other in self.notes if other is not note]
            if note["y"] + TALL > HEIGHT or any(self.overlap(note["x"], note["y"], TALL, o) for o in others):
                note["x"], note["y"] = self.free_slot(note)
                self.fixed.move(box, note["x"], note["y"])
            self.fit()
            self.save()

        def new_file():
            IMAGES.mkdir(parents=True, exist_ok=True)
            return IMAGES / f"{time.strftime('%Y%m%d-%H%M%S')}-{time.time_ns() % 10**6}.png"

        def paste(view):
            clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
            if not clipboard.wait_is_image_available():
                return  # обычная вставка текста
            view.stop_emission_by_name("paste-clipboard")
            pixbuf = clipboard.wait_for_image()
            if pixbuf:
                path = new_file()
                pixbuf.savev(str(path), "png", [], [])
                attach(path)

        def take_shot(_):
            path = new_file()
            process = subprocess.Popen(["sh", "-c", SHOT, "sh", str(path)])
            # код не 0 — выделение отменено (Esc)
            GLib.child_watch_add(GLib.PRIORITY_DEFAULT, process.pid,
                                 lambda _, status: status == 0 and finish(path))

        def finish(path):
            if box in self.boxes:
                attach(path)
            elif any(n is note for n in self.all):  # пока снимали, переключили лист
                note["image"] = str(path)
                self.save()

        def open_image(*_):
            self.view(note["image"])

        text.connect("paste-clipboard", paste)
        shot.connect("clicked", take_shot)
        picture.connect("button-press-event", open_image)

        box.pack_start(handle, False, False, 0)
        box.pack_start(picture, False, False, 0)
        box.pack_start(scroll, True, True, 0)

        def changed(buffer):
            note["text"] = buffer.get_text(*buffer.get_bounds(), False)
            self.save()

        text.get_buffer().connect("changed", changed)

        def remove(_):
            if note["text"].strip() or note["image"]:
                with TRASH.open("a", encoding="utf-8") as trash:
                    trash.write("\n".join(filter(None, [note["text"], note["image"]])) + "\n---\n")
            self.notes = [n for n in self.notes if n is not note]
            self.all = [n for n in self.all if n is not note]
            self.boxes.remove(box)
            box.destroy()
            self.fit()
            self.save()

        close.connect("clicked", remove)
        start = {}

        def press(_, event):
            start.update(x=event.x_root, y=event.y_root, nx=note["x"], ny=note["y"])

        def drag(_, event):
            note["x"] = int(min(max(start["nx"] + event.x_root - start["x"], W + 24), self.width - W - 12))
            note["y"] = int(min(max(start["ny"] + event.y_root - start["y"], 0), HEIGHT - self.size(note)[1]))
            self.fixed.move(box, note["x"], note["y"])

        handle.connect("button-press-event", press)
        handle.connect("motion-notify-event", drag)
        handle.connect("button-release-event", lambda *_: (self.fit(), self.save()))
        self.notes.append(note)
        self.boxes.append(box)
        self.fixed.put(box, note["x"], note["y"])
        box.show_all()
        if note["image"]:
            show_image()
        box.remove_button, box.shot_button = close, shot
        return text


if __name__ == "__main__":
    lock = open(os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "chernila-stickers.lock"), "a+")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit(0)  # доска уже на экране
    lock.truncate(0)
    lock.write(str(os.getpid()))
    lock.flush()
    board = Board(*(sys.argv[1:5] if len(sys.argv) > 4 else ["#282726", "#878580", "#cecdc3", "#da702c"]))
    drawer.attach(board.window, "stickers")
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGHUP, board.open_from_search)
    Gtk.main()
