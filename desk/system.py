"""Всё, что в «Рабочем столе» касается самой системы: проекты, серверы и туннели, часы и счета,
процессы, переключатели и сигналы о срочном.

Подсчёты и запуск программ берутся из модулей прежних карточек chernila — они проверены и не
переписываются. Списки переезжают в папку данных стола, чтобы уходить в git вместе с ней.
"""
import datetime
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import threading
import time
import uuid

import journal
import store as storage

import controls
import processes
import projects
import servers
import signals
import tunnels
import workdata

OLD = pathlib.Path.home() / ".config/chernila"
FILES = ("projects.json", "servers.json", "tunnels.json", "work.json")
APPS = [("webstorm", "webstorm", ()), ("goland", "goland", ()),
        ("claude", "claude", ()), ("claude-resume", "claude", ("--resume",)),
        ("codex", "codex", ()), ("codex-resume", "codex", ("resume",))]


def adopt(root):
    """Копирует прежние списки в папку стола (один раз) и дальше работает с копиями."""
    root = pathlib.Path(root)
    root.mkdir(parents=True, exist_ok=True)
    for name in FILES:
        if (OLD / name).is_file() and not (root / name).exists():
            shutil.copy2(OLD / name, root / name)
    projects.STORE = root / "projects.json"
    servers.STORE = root / "servers.json"
    tunnels.STORE = root / "tunnels.json"
    workdata.STORE = root / "work.json"
    workdata.INVOICES = root / "invoices"


def spawn(command):
    journal.LOG.debug("запуск программы: %s", " ".join(map(str, command))[:200])
    subprocess.Popen(command, start_new_session=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


class System:
    # читают долго и ничего не пишут — их можно выполнять без общей очереди
    SLOW = {"servers", "server_check", "processes", "controls", "signals", "notifications", "tray_icons"}
    CALLS = SLOW | {"projects", "project_add", "project_remove", "project_space", "project_open",
                    "server_save", "server_remove", "server_hide", "server_unhide", "server_connect",
                    "tunnel_save", "tunnel_remove", "tunnel_toggle", "tunnel_terminal", "tunnel_parse", "project_tags", "tag_rename_system",
                    "work", "client_add", "client_remove", "timer_start", "timer_stop", "hours_log",
                    "entry_remove", "invoice", "invoice_paid", "invoice_cancel", "invoice_open",
                    "notification_remove", "notifications_clear", "tray_icon_set", "tray_icon_reset", "end_process", "monitor", "ask", "control_toggle", "control_slide", "media", "launch"}

    def __init__(self, root):
        self.root = pathlib.Path(root)
        adopt(self.root)
        self.lock = threading.RLock()
        self.errors = {}  # туннель -> почему не включился
        self.sample = (processes.processes(), time.monotonic())
        self.hot = 0

    def call(self, method, args):
        if method not in self.CALLS:
            raise storage.Problem("Неизвестная команда")
        if method in self.SLOW:
            return getattr(self, method)(**args)
        with self.lock:
            return getattr(self, method)(**args)

    # --- проекты ---

    def projects(self):
        found = {name: projects.find(name) for name in ("webstorm", "goland", "claude", "codex")}
        apps = [key for key, program, _ in APPS if found[program]]
        if shutil.which("terminator"):
            apps.append("terminal")
        else:
            apps = [a for a in apps if a in ("webstorm", "goland")]
        if shutil.which("pcmanfm-qt"):
            apps.append("files")
        home = str(pathlib.Path.home())
        return {"apps": apps, "items": [
            dict(p, short=p["path"].replace(home, "~", 1), exists=os.path.isdir(p["path"]))
            for p in projects.load()]}

    def project_add(self, path, name="", space=""):
        items = projects.load()
        error = projects.add(items, path, name)
        if error:
            raise storage.Problem(error)
        if space:
            items[-1]["space"] = space
            projects.save(items)

    def project_remove(self, path):
        projects.save([p for p in projects.load() if p["path"] != path])  # сама папка остаётся

    def project_space(self, path, space):
        items = projects.load()
        for p in items:
            if p["path"] == path:
                p["space"] = space
        projects.save(items)

    def project_tags(self, path, tags):
        items = projects.load()
        for p in items:
            if p["path"] == path:
                p["tags"] = storage.norm_tags(tags)
        projects.save(items)

    def tag_rename_system(self, old, new):
        """Тег в проектах, серверах, туннелях, клиентах и часах (стол с задачами и заметками переименовывает хранилище)."""
        old, new = storage.tag_pair(old, new)
        changed = 0
        for load, save in ((projects.load, projects.save), (servers.load, servers.save), (tunnels.load, tunnels.save)):
            items = load()
            if n := storage.swap_tag(items, old, new):
                save(items)
                changed += n

        def work(data):
            clients = [c for c in data["clients"] if c["tag"] == old]
            for client in clients:
                client["tag"] = new
            return len(clients) + storage.swap_tag(data["entries"], old, new)
        return changed + self._change(work)

    def project_open(self, path, what):
        if not any(p["path"] == path for p in projects.load()) or not os.path.isdir(path):
            raise storage.Problem("Папка не найдена в проектах")
        if what == "terminal":
            projects.in_terminal(path)
        elif what == "files":
            spawn(["pcmanfm-qt", path])
        else:
            program, args = next(((p, a) for key, p, a in APPS if key == what), (None, ()))
            found = program and projects.find(program)
            if not found:
                raise storage.Problem("Программа не найдена")
            if program in ("webstorm", "goland"):
                spawn([found, path])
            else:
                projects.in_terminal(path, found, *args)

    def ask(self, who, space, task):
        """Терминал с claude или codex и текстом дела — в папке проекта этого пространства."""
        store = storage.Store(self.root)
        found = next((t for t in store.tasks(space) if t["id"] == task), None)
        program = who in ("claude", "codex") and projects.find(who)
        if not found or not program or not shutil.which("terminator"):
            raise storage.Problem("Не удалось: нет задачи, программы или terminator")
        folder = next((p["path"] for p in projects.load() if p.get("space") == space and os.path.isdir(p["path"])),
                      str(self.root / "spaces" / space))
        projects.in_terminal(folder, program, "--", found["title"])

    # --- серверы и туннели ---

    def servers(self):
        mine = servers.load()
        own = [dict(s, own=True) for s in mine if not s.get("hidden")]
        known = {s["server"] for s in mine}
        config = [{"name": n, "note": "из ~/.ssh/config", "server": n, "own": False}
                  for n in servers.from_config() if n not in known]
        hidden = [{"name": s["name"], "server": s["server"]} for s in mine if s.get("hidden")]
        lines = []
        for t in tunnels.load():
            state, text = tunnels.status(t)
            if state == "off" and t["id"] in self.errors:
                state, text = "error", self.errors[t["id"]]
            lines.append(dict(t, state=state, text=text, describe=tunnels.describe(t),
                              command=" ".join(tunnels.command(t, ["-N"]))))
        for s in own + config:
            s["command"] = "ssh " + servers.destination(s["server"])
        return {"servers": own + config, "tunnels": lines, "hidden": hidden}

    def server_save(self, name, server, note="", old="", tags=None):
        address = servers.address(server)
        if not address:
            raise storage.Problem("Адрес: user@host, user@host:2222 или команда ssh")
        items = servers.load()
        at = next((i for i, s in enumerate(items) if s["server"] == old), None)
        # теги не заданы — остаются прежние
        kept = items[at].get("tags", []) if at is not None else []
        item = {"name": name.strip() or address, "server": address, "note": note.strip(),
                "tags": kept if tags is None else storage.norm_tags(tags)}
        if at is None:
            items.append(item)
            # правка имени из ~/.ssh/config: прежняя строка убирается из списка, сам файл не трогаем
            if old and old != address and old in servers.from_config():
                items.append({"name": old, "note": "", "server": old, "hidden": True})
        else:
            items[at] = item
        servers.save(items)

    def server_hide(self, server):
        """Убирает из списка хост из ~/.ssh/config; сам файл остаётся как был."""
        if server not in servers.from_config():
            raise storage.Problem("Такого хоста нет в ~/.ssh/config")
        items = [s for s in servers.load() if s["server"] != server]
        servers.save(items + [{"name": server, "note": "", "server": server, "hidden": True}])

    def server_unhide(self, server):
        servers.save([s for s in servers.load() if not (s["server"] == server and s.get("hidden"))])

    def server_remove(self, server, name):
        servers.save([s for s in servers.load() if (s["server"], s["name"]) != (server, name)])

    def _known(self, server):
        if server not in [s["server"] for s in servers.load()] + servers.from_config():
            raise storage.Problem("Сервер не найден в списке")

    def server_check(self, server):
        self._known(server)
        style, text = servers.check(server)
        return {"state": style, "text": text}

    def server_connect(self, server):
        self._known(server)
        servers.connect(server)

    def _tunnel(self, key):
        found = next((t for t in tunnels.load() if t["id"] == key), None)
        if not found:
            raise storage.Problem("Туннель не найден")
        return found

    def tunnel_parse(self, text):
        return tunnels.parse(text)

    def tunnel_save(self, name, server, port, kind="L", target="", note="", old="", tags=None):
        before = next((t for t in tunnels.load() if t["id"] == old), None)
        item = {"id": old or uuid.uuid4().hex[:8], "name": name.strip(), "note": note.strip(), "kind": kind,
                "server": server.strip(), "port": str(port).strip(), "target": "" if kind == "D" else target.strip(),
                "tags": (before["tags"] if before else []) if tags is None else storage.norm_tags(tags)}
        if kind not in tunnels.KINDS:
            raise storage.Problem("Неизвестный вид туннеля")
        error = tunnels.problem(item)
        if error:
            raise storage.Problem(error)
        items = tunnels.load()
        at = next((i for i, t in enumerate(items) if t["id"] == item["id"]), None)
        if at is None:
            items.append(item)
        else:
            tunnels.stop(items[at])  # настройки изменились
            items[at] = item
        tunnels.save(items)

    def tunnel_remove(self, id):
        tunnels.stop(self._tunnel(id))
        tunnels.save([t for t in tunnels.load() if t["id"] != id])

    def tunnel_toggle(self, id):
        t = self._tunnel(id)
        self.errors.pop(id, None)
        if tunnels.status(t)[0] in ("on", "wait"):
            tunnels.stop(t)
        else:
            error = tunnels.start(t)
            if error:
                self.errors[id] = error

    def tunnel_terminal(self, id):
        t = self._tunnel(id)
        tunnels.stop(t)
        options = list(tunnels.SSH_OPTIONS)
        at = options.index("BatchMode=yes")
        del options[at - 1:at + 1]
        if shutil.which("terminator"):
            spawn(["terminator", "-x", *tunnels.command(t, options)])

    # --- часы и счета ---

    def work(self):
        data, now = workdata.load(), datetime.datetime.now()
        active = workdata.running(data)
        clients = [dict(c, **workdata.totals(data, c, now),
                        used=any(e["client"] == c["id"] for e in data["entries"])) for c in data["clients"]]
        entries = [dict(e, spent=workdata.clock(workdata.hours(e, now))) for e in
                   sorted(data["entries"], key=lambda e: e["start"], reverse=True)[:200]]
        return {"clients": clients, "entries": entries, "invoices": data["invoices"][::-1],
                "running": active and dict(active, spent=workdata.clock(workdata.hours(active, now)))}

    def _change(self, action):
        data = workdata.load()
        result = action(data)
        workdata.save(data)
        return result

    def _client(self, data, key):
        found = next((c for c in data["clients"] if c["id"] == key), None)
        if not found:
            raise storage.Problem("Клиент не найден")
        return found

    def client_add(self, text):
        client = self._change(lambda d: workdata.add_client(d, text))
        if not client:
            raise storage.Problem("Укажите название клиента и ставку в час, например «ООО Пример 2000 ₽»")
        return client["id"]

    def client_remove(self, client):
        def action(d):
            if any(e["client"] == client for e in d["entries"]):
                raise storage.Problem("У клиента есть часы: удаление отменено")
            d["clients"] = [c for c in d["clients"] if c["id"] != client]
        self._change(action)

    def timer_start(self, client, note=""):
        self._change(lambda d: workdata.start(d, self._client(d, client), note, datetime.datetime.now()))

    def timer_stop(self):
        self._change(lambda d: workdata.stop(d, datetime.datetime.now()))

    def hours_log(self, client, text):
        def action(d):
            if not workdata.log(d, self._client(d, client), text, datetime.datetime.now()):
                raise storage.Problem("Начните с часов: «1.5 что сделано», «1:30» или «45м»")
        self._change(action)

    def entry_remove(self, id):
        self._change(lambda d: d.__setitem__(
            "entries", [e for e in d["entries"] if e["id"] != id or e["invoice"]]))

    def invoice(self, client):
        made = self._change(lambda d: workdata.invoice(d, self._client(d, client), datetime.datetime.now()))
        if not made:
            raise storage.Problem("Нет завершённых часов без счёта")
        return made["file"]

    def invoice_paid(self, id):
        def action(d):
            for item in d["invoices"]:
                if item["id"] == id:
                    item["paid"] = datetime.date.today().isoformat()
        self._change(action)

    def invoice_cancel(self, id):
        self._change(lambda d: workdata.cancel_invoice(d, id))

    def invoice_open(self, id):
        bill = next((i for i in workdata.load()["invoices"] if i["id"] == id), None)
        path = pathlib.Path(bill["file"]) if bill else None
        # открываем только свои .md: список мог прийти из репозитория
        allowed = (workdata.INVOICES, pathlib.Path.home() / "Documents/chernila-счета")
        if not path or path.suffix != ".md" or not path.is_file() or path.resolve().parent not in [
                a.resolve() for a in allowed]:
            raise storage.Problem("Файл счёта не найден")
        spawn(["xdg-open", str(path)])

    # --- процессы и переключатели ---

    def processes(self):
        before, when = self.sample
        now, moment = processes.processes(), time.monotonic()
        groups = processes.summarize(before, now, moment - when)
        if moment - when > 1:
            self.sample = (now, moment)
        with open("/proc/meminfo") as f:
            info = {line.split(":")[0]: int(line.split()[1]) * 1024 for line in f}
        used = info["MemTotal"] - info["MemAvailable"]
        cpu = min(sum(g["cpu"] for g in groups), 100)
        groups.sort(key=lambda g: (g["cpu"], g["memory"]), reverse=True)
        top = sorted(groups, key=lambda g: g["memory"], reverse=True)[:40]
        chosen = {g["name"]: g for g in groups[:40] + top}
        return {"cpu": cpu, "used": used, "total": info["MemTotal"],
                "groups": [{"name": g["name"], "cpu": g["cpu"], "memory": g["memory"], "count": len(g["pids"]),
                            "keep": self._keep(g["name"])} for g in chosen.values()]}

    @staticmethod
    def _keep(name):
        return name in processes.KEEP or name.startswith("WebKit")  # WebKit — это сам стол

    def end_process(self, name):
        if self._keep(name):
            raise storage.Problem("Эту программу удалить нельзя: без неё стол не работает")
        now = processes.processes()
        pids = [pid for pid, (found, _, _) in now.items() if found == name]
        if not pids:
            raise storage.Problem("Уже завершено")
        processes.finish({"name": name, "pids": pids})

    def monitor(self):
        program = "btop" if shutil.which("btop") else "htop"
        if shutil.which("terminator") and shutil.which(program):
            spawn(["terminator", "-x", program])

    def controls(self):
        def read(function):
            try:
                return function()
            except (OSError, ValueError, IndexError):
                return None
        playing = controls.output("playerctl", "metadata", "--format", "{{title}}\n{{artist}}").split("\n")
        return {"toggles": [{"name": name, "on": bool(read(state))} for name, state, _, _ in controls.TOGGLES],
                "sliders": [{"name": name, "low": low, "value": read(value)}
                            for name, low, value, _ in controls.SLIDERS],
                "music": (playing + [""])[:2],
                "launchers": [name for name, _ in controls.launchers()]}

    def control_toggle(self, name, on):
        for title, _, turn_on, turn_off in controls.TOGGLES:
            if title == name:
                controls.run(*(turn_on if on else turn_off))

    def control_slide(self, name, value):
        for title, low, _, write in controls.SLIDERS:
            if title == name:
                write(max(low, min(100, int(value))))

    def media(self, action):
        if action in ("previous", "play-pause", "next"):
            controls.run("playerctl", action)

    def launch(self, name):
        for title, start in controls.launchers():
            if title == name:
                start()

    # --- значки в панели (трее waybar): замены иконок лежат в отдельном файле, который подключён к конфигу waybar

    ICON_EXT = (".png", ".svg", ".xpm")

    def _bar_dir(self):
        return pathlib.Path.home() / ".config/waybar"

    def _bar_file(self):
        return self._bar_dir() / "chernila-tray.jsonc"

    def _bar_read(self):
        try:
            text = "".join(line for line in self._bar_file().read_text(encoding="utf-8").splitlines(True) if not line.lstrip().startswith("//"))
            found = json.loads(text)["tray"]["icons"]
            return {str(k): str(v) for k, v in found.items()} if isinstance(found, dict) else {}
        except (OSError, ValueError, KeyError, TypeError):
            return {}

    def _bar_write(self, icons):
        path = self._bar_file()
        path.parent.mkdir(parents=True, exist_ok=True)
        text = "// chernila: замены значков в трее, файл переписывает «Рабочий стол» (Настройки → Значки в панели)\n"
        path.write_text(text + json.dumps({"tray": {"icons": icons}}, ensure_ascii=False, indent=4) + "\n", encoding="utf-8")
        journal.LOG.info("значки трея записаны: %d замен", len(icons))
        if self._bar_included():
            subprocess.run(["pkill", "-SIGUSR2", "-x", "waybar"], capture_output=True)  # waybar перечитывает конфиг
            journal.LOG.debug("waybar просили перечитать конфиг")

    def _bar_included(self):
        try:
            return "chernila-tray.jsonc" in (self._bar_dir() / "config.jsonc").read_text(encoding="utf-8")
        except OSError:
            return False

    @staticmethod
    def _bus(*args):
        try:
            return subprocess.run(["busctl", "--user", *args], capture_output=True, text=True, timeout=3).stdout
        except (OSError, subprocess.SubprocessError) as error:
            journal.LOG.warning("busctl %s: %r", " ".join(args[:2]), error)
            return ""

    def _bar_live(self):
        """Что сейчас лежит в трее: [{id, title, icon}] (по данным StatusNotifier)."""
        listed = self._bus("get-property", "org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher",
                           "org.kde.StatusNotifierWatcher", "RegisteredStatusNotifierItems")
        found = []
        for entry in re.findall(r'"([^"]+)"', listed):
            dest, _, rest = entry.partition("/")
            path = "/" + rest if rest else "/StatusNotifierItem"
            props = {}
            for prop in ("Id", "Title", "IconName"):
                match = re.search(r'"(.*)"', self._bus("get-property", dest, path, "org.kde.StatusNotifierItem", prop))
                props[prop] = match.group(1) if match else ""
            if props["Id"]:
                found.append({"id": props["Id"], "title": props["Title"] or props["Id"], "native": props["IconName"]})
        return found

    def tray_icons(self):
        own = self._bar_read()
        live = self._bar_live()
        seen = {item["id"] for item in live}
        items = [{**item, "icon": own.get(item["id"], ""), "running": True} for item in live]
        items += [{"id": key, "title": key, "native": "", "icon": value, "running": False} for key, value in own.items() if key not in seen]
        folder = pathlib.Path.home() / ".config/sway/chernila/icons"
        library = sorted(str(f) for f in folder.glob("*") if f.suffix in self.ICON_EXT) if folder.is_dir() else []
        return {"items": items, "library": library, "included": self._bar_included(), "file": str(self._bar_file())}

    def _icon_value(self, icon):
        icon = icon.strip()
        if not icon:
            raise storage.Problem("Укажите файл с картинкой или имя иконки из темы")
        if "/" in icon or icon.startswith("~"):
            path = pathlib.Path(icon).expanduser()
            if not path.is_file() or path.suffix.lower() not in self.ICON_EXT:
                raise storage.Problem("Нужен существующий файл .png, .svg или .xpm")
            return str(path)
        if not re.fullmatch(r"[\w.\-]+", icon):
            raise storage.Problem("Имя иконки: буквы, цифры, точка и дефис")
        return icon

    def tray_icon_set(self, id, icon):
        if not re.fullmatch(r"[\w.\- ]+", id or ""):
            raise storage.Problem("Неизвестное приложение")
        icons = self._bar_read()
        icons[id] = self._icon_value(icon)
        self._bar_write(icons)

    def tray_icon_reset(self, id):
        icons = self._bar_read()
        if icons.pop(id, None) is not None:
            self._bar_write(icons)

    # --- трей уведомлений: журнал того, что показал mako (у него самого история короткая и без времени)

    TRAY_LIMIT = 100

    def _tray_file(self):
        return storage.config_file().parent / "notifications.json"

    def _mako(self, command):
        try:
            out = subprocess.run(["makoctl", command, "-j"], capture_output=True, text=True, timeout=3).stdout
            found = json.loads(out)
            return found if isinstance(found, list) else []
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            journal.LOG.warning("makoctl %s: %r", command, error)
            return []

    def _tray_read(self):
        try:
            found = json.loads(self._tray_file().read_text(encoding="utf-8"))
            return found if isinstance(found, dict) else {"last": 0, "next": 1, "items": []}
        except (OSError, ValueError):
            return {"last": 0, "next": 1, "items": []}

    def _tray_write(self, tray):
        path = self._tray_file()
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(tray, ensure_ascii=False) + "\n", encoding="utf-8")

    def notifications(self):
        with self.lock:
            tray, first = self._tray_read(), not self._tray_file().exists()
            seen = {i["id"]: i for i in self._mako("list") + self._mako("history")}
            if seen and max(seen) < tray["last"]:
                tray["last"] = 0  # mako перезапускали: номера пошли заново
            fresh = [seen[i] for i in sorted(seen) if i > tray["last"]]
            now = None if first else datetime.datetime.now().isoformat(timespec="seconds")
            for item in fresh:
                tray["items"].append({"n": tray["next"], "app": str(item.get("app_name") or ""),
                                      "summary": str(item.get("summary") or ""), "body": str(item.get("body") or "").strip(),
                                      "urgency": str(item.get("urgency") or ""), "time": now})
                tray["next"] += 1
            if fresh:
                tray["last"] = max(seen)
                tray["items"] = tray["items"][-self.TRAY_LIMIT:]
                self._tray_write(tray)
            return {"items": tray["items"][::-1]}

    def notification_remove(self, n):
        with self.lock:
            tray = self._tray_read()
            tray["items"] = [i for i in tray["items"] if i["n"] != n]
            self._tray_write(tray)

    def notifications_clear(self):
        with self.lock:
            tray = self._tray_read()
            tray["items"] = []
            self._tray_write(tray)
        subprocess.run(["makoctl", "dismiss", "-a"], capture_output=True, timeout=3, check=False)

    # --- срочное ---

    def signals(self, board):
        """board — дела всех пространств; возвращает [{level, key, title, why, kind, data}]."""
        now = datetime.datetime.now()
        state = signals.read_system()
        self.hot = self.hot + 1 if (state["temp"] or 0) >= 85 else 0
        state["hot"] = self.hot >= 6
        state["work"] = workdata.load()
        # у дела без часа срок — конец дня
        dated = [dict(t, due=t["due"] if "T" in t["due"] else t["due"] + "T23:59") for t in board if t["due"]]
        found = []
        for level, key, title, why, (kind, data) in signals.signals(dated, state, now):
            item = {"level": level, "key": key, "title": title, "why": why, "kind": kind}
            if kind == "task":
                item["data"] = {"space": data.get("space"), "id": data["id"]}
            found.append(item)
        return found


def import_notes(store, folder):
    """Заметки из ~/Notes (папки-«листы») в первое пространство. Только копирует и только один раз."""
    folder = pathlib.Path(folder)
    mark = store.root / ".imported-notes"
    if mark.exists() or not folder.is_dir():
        return 0
    space, count = store.spaces()[0]["id"], 0
    target = store.root / "spaces" / space / "notes"
    for path in sorted(folder.rglob("*.md")):
        parts = path.relative_to(folder).parts
        if any(p.startswith(".") for p in parts):
            continue
        try:
            body = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        for image in (folder / "images").glob("*"):
            if image.name in body and image.is_file():
                (target / "img").mkdir(parents=True, exist_ok=True)
                safe = "old-" + "".join(c if c.isascii() and (c.isalnum() or c in ".-") else "-" for c in image.name)
                shutil.copy2(image, target / "img" / safe)
                for link in (f"../images/{image.name}", f"images/{image.name}", image.name):
                    body = body.replace(f"]({link})", f"](img/{safe})")
        title = path.stem if len(parts) == 1 else f"{parts[0]}: {path.stem}"
        store.add_note(space, title, body)
        count += 1
    mark.write_text("готово\n", encoding="utf-8")
    return count
