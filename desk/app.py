#!/usr/bin/env python3
"""«Рабочий стол»: слой под окнами с веб-интерфейсом. --window — обычным окном, на пробу.

SIGUSR2 поднимает стол поверх окон и опускает обратно, SIGHUP поднимает с поиском.
--shot: выделить область экрана и положить снимок стикером на холст открытого пространства.
Данные в ~/Desk, в папке из настроек или в $DESK_DATA.
"""
import argparse
import base64
import fcntl
import json
import mimetypes
import os
import pathlib
import shutil
import signal
import subprocess
import sys
import threading
import time
import urllib.parse

import gi

# на настоящем экране WebKit с этим выводом показывает пустой стол (замечено на Intel Iris Xe)
# CHERNILA_GPU=1 — проба с видеокартой: вывод без этого ограничения
if os.environ.get("CHERNILA_GPU") != "1":
    os.environ.setdefault("WEBKIT_DISABLE_DMABUF_RENDERER", "1")

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("WebKit2", "4.1")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GdkPixbuf, Gio, GLib, Gtk, GtkLayerShell, WebKit2  # noqa: E402

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True
import journal  # noqa: E402
import store as storage  # noqa: E402
import system  # noqa: E402

# всё, что интерфейс может попросить у хранилища
STORE_CALLS = {"tag_rename", "add_space", "rename_space", "add_task", "update_task", "delete_task", "add_note",
               "save_note", "delete_note", "note_image", "add_wish", "update_wish", "delete_wish",
               "place", "arrange", "add_sticker", "update_sticker", "delete_sticker", "add_zone", "update_zone",
               "delete_zone", "color_space", "set_columns", "add_pin", "remove_pin",
               "debts", "add_debt", "pay_debt", "more_debt", "edit_debt", "delete_debt"}


def runtime(name):
    return pathlib.Path(os.environ.get("XDG_RUNTIME_DIR", "/tmp")) / f"chernila-{name}"


def shot(root):
    """Снимок выделенной области становится стикером; работает и без запущенного стола."""
    try:
        area = subprocess.run(["slurp"], capture_output=True, text=True)
        if area.returncode:  # выделение отменили
            return
        image = subprocess.run(["grim", "-g", area.stdout.strip(), "-"], capture_output=True, check=True).stdout
        store = storage.Store(root)
        spaces = [s["id"] for s in store.spaces()]
        try:
            space = runtime("space").read_text()
        except OSError:
            space = ""
        store.add_sticker(space if space in spaces else spaces[0], image=base64.b64encode(image).decode())
        message = "Снимок лежит на холсте"
    except (OSError, subprocess.CalledProcessError, storage.Problem) as error:
        message = f"Снимок не получился: {error}"
    if shutil.which("notify-send"):
        subprocess.Popen(["notify-send", "--", "Рабочий стол", message])
    try:
        pid = int(runtime("app.lock").read_text())
        if b"app.py" in pathlib.Path(f"/proc/{pid}/cmdline").read_bytes():
            os.kill(pid, signal.SIGWINCH)  # перечитать холст
    except (OSError, ValueError):
        pass


class Desk:
    def __init__(self, root, window_mode, test_script=None):
        self.store = storage.Store(root)
        self.system = system.System(root)
        self.notified = set()
        self.sync = storage.Sync(root)
        self.raised = False
        self.raised_at = 0.0
        self.test_script = test_script

        context = WebKit2.WebContext.new_ephemeral()
        context.register_uri_scheme("desk", self.serve)
        manager = WebKit2.UserContentManager()
        manager.register_script_message_handler("desk")
        manager.connect("script-message-received::desk", self.received)
        self.view = WebKit2.WebView(web_context=context, user_content_manager=manager)
        self.view.set_background_color(Gdk.RGBA(0.11, 0.106, 0.102, 1))
        self.view.connect("context-menu", lambda *_: True)
        self.view.connect("decide-policy", self.policy)
        self.view.connect("web-process-terminated", lambda _v, why: journal.LOG.error("веб-процесс завершился: %s", why.value_nick))
        self.view.connect("load-failed", lambda _v, _e, uri, error: journal.LOG.error("не загрузилось %s: %s", uri, error.message) or False)

        self.window = Gtk.Window(title="Рабочий стол")
        if window_mode:
            self.window.set_default_size(1600, 1000)
            self.window.connect("destroy", Gtk.main_quit)
        else:
            GtkLayerShell.init_for_window(self.window)
            GtkLayerShell.set_namespace(self.window, "chernila-desk")
            GtkLayerShell.set_layer(self.window, GtkLayerShell.Layer.BOTTOM)
            for edge in (GtkLayerShell.Edge.LEFT, GtkLayerShell.Edge.RIGHT,
                         GtkLayerShell.Edge.TOP, GtkLayerShell.Edge.BOTTOM):
                GtkLayerShell.set_anchor(self.window, edge, True)
            GtkLayerShell.set_keyboard_mode(self.window, GtkLayerShell.KeyboardMode.ON_DEMAND)
            # SIGUSR1 занят самим WebKit (сборка мусора)
            GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR2, self.toggle)
            GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGHUP, self.search)
            GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGWINCH, self.reload)
        if not window_mode:
            threading.Thread(target=self.watch, daemon=True).start()
        threading.Thread(target=self.warm, daemon=True).start()
        self.view.set_zoom_level(storage.settings()["zoom"])
        self.window.add(self.view)
        self.window.show_all()
        if test_script:
            self.view.connect("load-changed", self.loaded)
        self.view.load_uri("desk://app/index.html")

    def toggle(self):
        self.raised = not self.raised
        self.raised_at = time.monotonic()
        GtkLayerShell.set_layer(self.window, GtkLayerShell.Layer.TOP if self.raised
                                else GtkLayerShell.Layer.BOTTOM)
        # поверх окон клавиатура целиком у стола, иначе Esc уходит в окно под ним
        GtkLayerShell.set_keyboard_mode(self.window, GtkLayerShell.KeyboardMode.EXCLUSIVE if self.raised
                                        else GtkLayerShell.KeyboardMode.ON_DEMAND)
        if self.raised:
            self.view.grab_focus()
        self.script(f"window.desk && window.desk.raised({json.dumps(self.raised)})")
        journal.LOG.info("стол %s", "поднят" if self.raised else "опущен")
        return True

    def reload(self):
        journal.LOG.debug("сигнал: перечитать холст")
        self.script("window.desk && window.desk.reload()")
        return True

    def lower(self):
        if self.raised:
            self.toggle()

    # поднятый стол не должен застревать: другой рабочий стол или новое окно его опускают
    def watch(self):
        try:
            events = subprocess.Popen(["swaymsg", "-r", "-m", "-t", "subscribe", '["workspace","window"]'],
                                      stdout=subprocess.PIPE, text=True)
        except OSError:
            return
        for line in events.stdout:
            try:
                GLib.idle_add(self.left, json.loads(line))
            except ValueError:
                pass

    def left(self, event):
        change = event.get("change")
        # сразу после подъёма sway может вернуть фокус прежнему окну — это не уход
        if ("current" in event and change == "focus") or change == "new" or (
                change == "focus" and time.monotonic() - self.raised_at > 1):
            self.lower()
        return False

    def search(self):
        journal.LOG.info("сигнал: поиск")
        if not self.raised:
            self.toggle()
        self.script("window.desk && window.desk.search()")
        return True

    def script(self, code):
        GLib.idle_add(lambda: self.view.run_javascript(code, None, None, None) and False)

    THUMBS = (32, 480)   # ширины миниатюр: подложка-«размытие» и обложка

    def thumb(self, size, relative):
        """Уменьшенная копия картинки из папки данных: полноразмерные скриншоты тормозят прокрутку.
        Копии лежат в кэше и пересоздаются, если оригинал новее."""
        source = self.store.file(relative)
        if size not in self.THUMBS:
            raise storage.Problem("нет")
        cache = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "chernila" / "thumbs"
        target = cache / f"{size}-{relative.replace('/', '_')}.png"
        if not target.exists() or target.stat().st_mtime < source.stat().st_mtime:
            try:
                pixbuf = GdkPixbuf.Pixbuf.new_from_file(str(source))
                if pixbuf.get_width() > size:
                    pixbuf = pixbuf.scale_simple(size, max(1, round(pixbuf.get_height() * size / pixbuf.get_width())),
                                                 GdkPixbuf.InterpType.BILINEAR)
                cache.mkdir(parents=True, exist_ok=True)
                part = target.with_suffix(f".{os.getpid()}.{threading.get_ident()}.part")
                pixbuf.savev(str(part), "png", [], [])
                part.replace(target)   # целиком или никак: параллельный запрос не увидит половину файла
                journal.LOG.debug("миниатюра %d px: %s", size, relative)
            except GLib.Error as error:
                journal.LOG.warning("миниатюра %s не получилась: %s", relative, error.message)
                return source   # не читается как картинка: отдаём как есть
        return target

    def warm(self):
        """Заранее готовит миниатюры вишлиста, чтобы первый показ не тормозил."""
        for wish in self.store.wishes():
            if wish.get("image"):
                for size in self.THUMBS:
                    try:
                        self.thumb(size, "wishlist/img/" + wish["image"])
                    except (OSError, storage.Problem):
                        pass

    # desk://app/… — файлы интерфейса, desk://data/… — картинки из папки данных,
    # desk://thumb/<ширина>/… — их уменьшенные копии
    def serve(self, request):
        uri = urllib.parse.urlsplit(request.get_uri())
        relative = urllib.parse.unquote(uri.path).lstrip("/")
        try:
            if uri.netloc == "app" and relative.endswith((".html", ".js", ".css")):
                path = (HERE / "ui" / relative).resolve()
                if not path.is_relative_to((HERE / "ui").resolve()):  # наружу из папки интерфейса не выходим
                    raise storage.Problem("нет")
            elif uri.netloc == "data" and relative.lower().endswith((".png", ".jpg", ".gif", ".webp")):
                path = self.store.file(relative)
            elif uri.netloc == "thumb" and relative.lower().endswith((".png", ".jpg", ".gif", ".webp")):
                width, _, rest = relative.partition("/")
                path = self.thumb(int(width), rest)
            else:
                raise storage.Problem("нет")
            data = path.read_bytes()
        except (OSError, storage.Problem):
            request.finish_error(GLib.Error.new_literal(Gio.io_error_quark(), "нет такого файла",
                                                        Gio.IOErrorEnum.NOT_FOUND))
            return
        kind = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
        request.finish(Gio.MemoryInputStream.new_from_bytes(GLib.Bytes.new(data)), len(data), kind)

    def policy(self, _view, decision, kind):
        if kind == WebKit2.PolicyDecisionType.RESPONSE:
            return False
        uri = decision.get_navigation_action().get_request().get_uri()
        if uri.startswith("desk://app/"):
            return False
        decision.ignore()  # наружу из стола не уходим
        return True

    def received(self, _manager, result):
        message = json.loads(result.get_js_value().to_string())
        number, method, args = message["id"], message["method"], message.get("args") or {}
        # git и проверки системы могут думать долго
        if method in ("push", "pull", "set_remote", "set_author", "status") or method in system.System.CALLS:
            threading.Thread(target=self.answer, args=(number, method, args), daemon=True).start()
        else:
            self.answer(number, method, args)

    def answer(self, number, method, args):
        started = time.perf_counter()
        try:
            reply = {"ok": self.call(method, args)}
            ms = (time.perf_counter() - started) * 1000
            if method != "log":
                if journal.debugging():
                    journal.LOG.debug("запрос %s %s → %.0f мс, %s", method, journal.brief(args), ms, journal.size(reply["ok"]))
                if ms > 500:
                    journal.LOG.warning("медленный запрос %s: %.0f мс", method, ms)
        except storage.Problem as error:
            reply = {"error": str(error)}
            journal.LOG.warning("запрос %s %s → отказ: %s", method, journal.brief(args) if journal.debugging() else "", error)
        except Exception as error:  # интерфейс не должен зависать без ответа
            journal.LOG.exception("запрос %s %s → сбой", method, journal.brief(args))
            reply = {"error": "Не получилось: " + type(error).__name__ + " (подробности в журнале: Настройки → Отладка)"}
        self.script(f"window.deskReply({int(number)}, {json.dumps(reply, ensure_ascii=False)})")

    def call(self, method, args):
        if method == "state":
            spaces = self.store.spaces()
            space = args.get("space")
            if not any(s["id"] == space for s in spaces):
                space = spaces[0]["id"]
            runtime("space").write_text(space)  # сюда лягут снимки по Super+Print
            return self.store.state(space)
        if method == "log":
            journal.write(args.get("level", "info"), "ui", args.get("text", ""))
            return None
        if method == "log_read":
            return journal.read(args.get("lines", 300), args.get("level", "debug"), args.get("query", ""))
        if method == "log_copy":
            text = journal.read(args.get("lines", 300), args.get("level", "debug"), args.get("query", ""))["text"]
            subprocess.run(["wl-copy"], input=text, text=True, timeout=5, check=False)
            return len(text.splitlines())
        if method == "log_clear":
            journal.clear()
            return None
        if method in STORE_CALLS:
            result = getattr(self.store, method)(**args)
            if method in ("add_wish", "update_wish") and args.get("image"):
                self.warm()   # новая картинка: миниатюры готовы раньше, чем страница их запросит
            return result
        if method in ("push", "pull", "status"):
            return getattr(self.sync, method)()
        if method == "set_author":
            return self.sync.set_author(args.get("name", ""), args.get("email", ""))
        if method == "settings":
            return dict(storage.settings(), colors=storage.COLORS, zooms=storage.ZOOMS)
        if method == "set_setting":
            key, value = args.get("key"), args.get("value")
            if key not in ("notify", "zoom", "stream", "debug"):
                raise storage.Problem("Неизвестная настройка")
            storage.save_setting(key, value)
            if key == "debug":
                journal.set_debug(bool(value))
            else:
                journal.LOG.info("настройка %s = %s", key, value)
            self.view.set_zoom_level(storage.settings()["zoom"])
            return None
        if method == "set_folder":
            storage.move_data(self.store.root, args.get("path", ""))
            GLib.timeout_add(600, self.restart)
            return None
        if method == "set_remote":
            return self.sync.set_remote(args["url"])
        if method == "clipboard":
            image = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_image()
            if image is None:
                return None
            ok, data = image.save_to_bufferv("png", [], [])
            return base64.b64encode(bytes(data)).decode() if ok else None
        if method == "open":
            url = str(args["url"])
            if not url.startswith(("https://", "http://")):
                raise storage.Problem("Допустимы только ссылки http и https")
            subprocess.Popen(["xdg-open", url], start_new_session=True)
            return None
        if method == "signals":
            return self.signals()
        if method in system.System.CALLS:
            result = self.system.call(method, args)
            # окно, открытое из поднятого стола, не должно остаться под ним
            if method in ("project_open", "ask", "server_connect", "tunnel_terminal", "invoice_open", "monitor", "launch"):
                GLib.idle_add(lambda: self.lower() and False)
            return result
        if method == "copy":
            text = str(args["text"])
            GLib.idle_add(lambda: Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_text(text, -1) and False)
            return None
        if method == "choose_folder":
            return self.choose_folder()
        if method == "lower":
            return self.lower()
        raise storage.Problem("Неизвестная команда")

    def signals(self):
        found = self.system.signals(self.store.board())
        loud = storage.settings()["notify"]
        # поверх окон — только то, что нельзя пропустить
        for item in found:
            if (loud and item["level"] == 2 and item["kind"] in ("battery", "disk", "task") and item["key"] not in self.notified
                    and not self.test_script and shutil.which("notify-send")):
                self.notified.add(item["key"])
                subprocess.Popen(["notify-send", "-u", "critical", "--", item["title"], item["why"]])
        self.notified &= {item["key"] for item in found}
        return found

    def choose_folder(self):
        dialog = Gtk.FileChooserDialog(title="Папка проекта", action=Gtk.FileChooserAction.SELECT_FOLDER)
        dialog.add_buttons("Отмена", Gtk.ResponseType.CANCEL, "Выбрать", Gtk.ResponseType.OK)
        dialog.set_current_folder(str(pathlib.Path.home()))
        self.lower()  # окно выбора не должно оказаться под столом
        path = dialog.get_filename() if dialog.run() == Gtk.ResponseType.OK else None
        dialog.destroy()
        return path

    def restart(self):
        os.execv(sys.executable, [sys.executable, str(HERE / "app.py"), *sys.argv[1:]])

    # проверка из tests/: выполнить скрипт на странице и напечатать итог
    def loaded(self, view, event):
        if event != WebKit2.LoadEvent.FINISHED:
            return
        script = pathlib.Path(self.test_script).read_text(encoding="utf-8")
        view.run_javascript(script, None, None, None)
        view.connect("notify::title", self.titled)

    def titled(self, view, _spec):
        title = view.get_title() or ""
        if title.startswith("test:"):
            print(title, flush=True)
            if not title.startswith("test:shot:"):
                Gtk.main_quit()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--window", action="store_true", help="обычное окно вместо слоя под окнами")
    parser.add_argument("--shot", action="store_true", help="снимок области экрана стикером на холст")
    parser.add_argument("--test", help=argparse.SUPPRESS)
    options = parser.parse_args()
    root = storage.data_root()
    journal.setup(storage.settings()["debug"])
    journal.LOG.info("запуск: pid %d, данные %s, окно=%s, GPU-проба=%s, WebKit %d.%d.%d, DMABUF-вывод %s", os.getpid(), root,
                     options.window, os.environ.get("CHERNILA_GPU") == "1", WebKit2.get_major_version(),
                     WebKit2.get_minor_version(), WebKit2.get_micro_version(),
                     "выключен" if os.environ.get("WEBKIT_DISABLE_DMABUF_RENDERER") else "включён")
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    if options.shot:
        return shot(root)
    lock = None
    if not options.window and not options.test:  # слой под окнами нужен один
        lock = open(runtime("app.lock"), "a+")
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            return
    signal.signal(signal.SIGHUP, signal.SIG_IGN)  # пока стол не готов, поиск не должен его убить
    signal.signal(signal.SIGUSR2, signal.SIG_IGN)
    desk = Desk(root, options.window, options.test)
    system.import_notes(desk.store, pathlib.Path.home() / "Notes")
    if lock:
        lock.truncate(0)
        lock.write(str(os.getpid()))
        lock.flush()
    Gtk.main()
    journal.LOG.info("остановка")


if __name__ == "__main__":
    main()
