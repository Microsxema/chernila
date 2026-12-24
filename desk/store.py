"""Данные «Рабочего стола»: обычные файлы в одной папке, она же git-репозиторий. Без GTK."""
import base64
import datetime
import json
import os
import pathlib
import re
import shutil
import subprocess
import time
import uuid

import journal

# колонки по умолчанию; «done» — законченное, она есть всегда
COLUMNS = ({"id": "todo", "name": "к выполнению"}, {"id": "doing", "name": "в работе"}, {"id": "done", "name": "выполнено"})
COLORS = ["#da702c", "#4385be", "#879a39", "#8b7ec8", "#ce5d97", "#d0a215", "#3aa99f", "#878580"]
KINDS = ("nintendo", "game", "thing")
# отдельная вещь (ref — её адрес) или целая панель
PIN_KINDS = ("server", "tunnel", "project", "client", "servers", "tunnels", "projects", "system", "controls")
STATES = ("want", "playing", "done", "later", "bought")
IMAGE_TYPES = {b"\x89PNG": "png", b"\xff\xd8\xff": "jpg", b"GIF8": "gif", b"RIFF": "webp"}
MAX_IMAGE = 20 * 1024 * 1024
IGNORE = "*.tmp\n*.broken\n*.pem\n*.key\nid_rsa*\nid_ed25519*\n.env\n"


class Problem(Exception):
    """Ошибка, текст которой показывается человеку."""


def parse_task(text, now):
    """«встреча завтра 15:00 #проект» -> название, теги, срок."""
    text, tags = _split_tags(text)
    day = None
    word = re.search(r"(?<!\S)(сегодня|завтра|послезавтра)(?!\S)", text, re.I)
    if word:
        shift = ("сегодня", "завтра", "послезавтра").index(word.group(1).lower())
        day = now + datetime.timedelta(days=shift)
        text = text[:word.start()] + text[word.end():]
    date = re.search(r"(?<!\S)(\d{1,2})\.(\d{1,2})(?!\S)", text)
    if date and not word:
        try:
            day = now.replace(month=int(date.group(2)), day=int(date.group(1)))
            if day < now - datetime.timedelta(days=180):
                day = day.replace(year=day.year + 1)
            text = text[:date.start()] + text[date.end():]
        except ValueError:
            day = None  # «45.99» — не дата, остаётся в названии
    due = day.date().isoformat() if day else ""
    clock = re.search(r"(?<!\S)(\d{1,2}):(\d{2})(?!\S)", text)
    if clock and int(clock.group(1)) < 24 and int(clock.group(2)) < 60:
        due = f"{(day or now).date().isoformat()}T{int(clock.group(1)):02}:{clock.group(2)}"
        text = text[:clock.start()] + text[clock.end():]
    return {"title": " ".join(text.split()), "tags": tags, "due": due}


CURRENCIES = {"": "₽", "₽": "₽", "р": "₽", "руб": "₽", "руб.": "₽", "rub": "₽", "$": "$", "usd": "$", "€": "€", "eur": "€"}


def money(text, default="₽"):
    """«5000», «1 500 ₽», «30$», «12,5 €» -> (число, знак валюты)."""
    found = re.fullmatch(r"\s*(\d[\d\s]*(?:[.,]\d{1,2})?)\s*([^\d\s]*)\s*", str(text))
    if not found or found.group(2).lower() not in CURRENCIES:
        raise Problem("Сумма: число и валюта, например «5000 ₽» или «30 $»")
    value = round(float(re.sub(r"\s", "", found.group(1)).replace(",", ".")), 2)
    if value <= 0:
        raise Problem("Сумма должна быть больше нуля")
    return value, CURRENCIES[found.group(2).lower()] if found.group(2) else default


def norm_tags(value):
    """«#проект, клиент» или список -> ["проект", "клиент"]: без решётки, в нижнем регистре, без повторов."""
    items = re.split(r"[\s,]+", value) if isinstance(value, str) else list(value or [])
    found = []
    for tag in items:
        tag = str(tag).strip().lstrip("#").lower()
        if re.fullmatch(r"[\w-]+", tag) and tag not in found:
            found.append(tag)
    return found[:12]


def _split_tags(text):
    """Текст без #тегов и сами теги."""
    return " ".join(re.sub(r"(?<!\S)#[\w-]+", "", text).split()), norm_tags(re.findall(r"(?<!\S)#([\w-]+)", text))


def tag_pair(old, new):
    """Два тега для переименования: каждый — одно слово."""
    old, new = norm_tags(old), norm_tags(new)
    if len(old) != 1 or len(new) != 1:
        raise Problem("Тег — одно слово: буквы, цифры, дефис")
    return old[0], new[0]


def swap_tag(items, old, new):
    """Заменяет тег в поле tags у записей, где он есть; сливает с уже стоящим. Возвращает, сколько записей изменено."""
    hit = [i for i in items if old in i.get("tags", [])]
    for item in hit:
        item["tags"] = list(dict.fromkeys(new if t == old else t for t in item["tags"]))
    return len(hit)


def _price(value):
    """Цена желания: неотрицательное число, копейки и центы допустимы; целое хранится целым."""
    try:
        number = round(max(0.0, float(value or 0)), 2)
    except (TypeError, ValueError):
        raise Problem("Цена — число")
    return int(number) if number == int(number) else number


def _currency(value):
    key = str(value or "₽").lower()
    if key not in CURRENCIES:
        raise Problem("Валюта: ₽, $ или €")
    return CURRENCIES[key]


def _id():
    return uuid.uuid4().hex[:10]


def _slug(title):
    slug = re.sub(r"[^\w-]+", "-", title.lower()).strip("-_")
    return slug.encode()[:120].decode(errors="ignore") or _id()


def config_file():
    return pathlib.Path.home() / ".config/chernila/desk.json"


ZOOMS = (0.9, 1.0, 1.15, 1.3)


def settings():
    """Настройки этого компьютера (в git не уходят)."""
    found = {}
    try:
        found = dict(json.loads(config_file().read_text(encoding="utf-8")))
    except (OSError, ValueError, TypeError):
        pass
    return {**found, "notify": found.get("notify") is not False,
            "zoom": found["zoom"] if found.get("zoom") in ZOOMS else 1.0,
            "stream": found.get("stream") is True, "debug": found.get("debug") is True}


def save_setting(key, value):
    if (key, type(value)) not in (("data", str), ("notify", bool), ("stream", bool), ("debug", bool), ("zoom", float), ("zoom", int)):
        raise Problem("Неизвестная настройка")
    config = config_file()
    config.parent.mkdir(parents=True, exist_ok=True)
    config.write_text(json.dumps({**settings(), key: value}, ensure_ascii=False) + "\n", encoding="utf-8")


def data_root():
    """Где лежат данные: $DESK_DATA, выбранная в настройках папка или ~/Desk."""
    if os.environ.get("DESK_DATA"):
        return pathlib.Path(os.environ["DESK_DATA"])
    try:
        chosen = json.loads(config_file().read_text(encoding="utf-8"))["data"]
        return pathlib.Path(chosen)
    except (OSError, ValueError, KeyError, TypeError):
        return pathlib.Path.home() / "Desk"


def move_data(current, chosen):
    """Переезд в другую папку: пустая получает копию данных, папка стола берётся как есть.

    Чужую непустую папку не принимаем: всё в ней ушло бы в git вместе с заметками.
    """
    current = pathlib.Path(current).resolve()
    if not str(chosen).strip():
        raise Problem("Укажите папку")
    new = pathlib.Path(chosen).expanduser().resolve()
    if new == current:
        return new
    if new == pathlib.Path.home() or new in current.parents or current in new.parents:
        raise Problem("Нужна отдельная папка: не домашняя и не вложенная в текущую")
    if not (new / "spaces.json").is_file():
        if new.exists() and (not new.is_dir() or any(new.iterdir())):
            raise Problem("Папка не пуста и не является папкой стола. Выберите пустую.")
        shutil.copytree(current, new, dirs_exist_ok=True)  # старая остаётся на месте
    save_setting("data", str(new))
    return new


class Store:
    def __init__(self, root):
        self.root = pathlib.Path(root)
        self.root.mkdir(parents=True, exist_ok=True)
        ignore = self.root / ".gitignore"
        if not ignore.exists():
            ignore.write_text(IGNORE, encoding="utf-8")
        if not self.spaces():
            self.add_space("Личное")

    # --- файлы

    def _read(self, path, default):
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            if type(data) is not type(default):
                raise ValueError("не тот тип")
            return data
        except FileNotFoundError:
            return default
        except ValueError:
            # испорченный файл не затираем: откладываем в сторону
            path.replace(path.with_name(f"{path.name}.{_id()}.broken"))
            return default

    def _write(self, path, data):
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_name(path.name + ".tmp")
        text = data if isinstance(data, str) else json.dumps(data, ensure_ascii=False, indent=1) + "\n"
        tmp.write_text(text, encoding="utf-8")
        os.replace(tmp, path)
        journal.LOG.debug("запись %s, %d байт", path.name, len(text))

    def _space_dir(self, space):
        if not any(s["id"] == space for s in self.spaces()):
            raise Problem("Пространство не найдено")
        return self.root / "spaces" / space

    # --- пространства

    def spaces(self):
        return self._read(self.root / "spaces.json", [])

    def add_space(self, name):
        name = " ".join(name.split())
        if not name:
            raise Problem("Пустое название")
        items = self.spaces()
        item = {"id": _id(), "name": name, "color": COLORS[len(items) % len(COLORS)]}
        self._write(self.root / "spaces.json", items + [item])
        return item

    def rename_space(self, space, name):
        items = self.spaces()
        for item in items:
            if item["id"] == space and name.strip():
                item["name"] = " ".join(name.split())
        self._write(self.root / "spaces.json", items)

    def color_space(self, space, color):
        if color not in COLORS:
            raise Problem("Неизвестный цвет")
        items = self.spaces()
        for item in items:
            if item["id"] == space:
                item["color"] = color
        self._write(self.root / "spaces.json", items)

    # --- дела

    def tasks(self, space):
        return self._read(self._space_dir(space) / "tasks.json", [])

    def _save_tasks(self, space, items):
        self._write(self._space_dir(space) / "tasks.json", items)

    def add_task(self, space, text, now=None):
        task = parse_task(text, now or datetime.datetime.now())
        if not task["title"]:
            raise Problem("Пустая задача")
        task.update(id=_id(), column=next(c["id"] for c in self.columns(space) if c["id"] != "done"))
        self._save_tasks(space, self.tasks(space) + [task])
        return task

    def update_task(self, space, task, **fields):
        items = self.tasks(space)
        for item in items:
            if item["id"] == task:
                if fields.get("column") in {c["id"] for c in self.columns(space)}:
                    item["column"] = fields["column"]
                if str(fields.get("title", "")).strip():
                    item["title"] = str(fields["title"]).strip()
                if "tags" in fields:
                    item["tags"] = norm_tags(fields["tags"])
                if "due" in fields:
                    due = str(fields["due"])
                    if due:
                        datetime.datetime.fromisoformat(due)
                    item["due"] = due
        self._save_tasks(space, items)

    def columns(self, space):
        found = self._read(self._space_dir(space) / "columns.json", [])
        return found if any(c.get("id") == "done" for c in found) else [dict(c) for c in COLUMNS]

    def set_columns(self, space, columns):
        """Весь список по порядку. Дела из убранной колонки переезжают в первую."""
        known, result = {c["id"] for c in self.columns(space)}, []
        for item in columns:
            name = " ".join(str(item.get("name", "")).split())
            if not name:
                raise Problem("У колонки должно быть название")
            ident = item.get("id") if item.get("id") in known else _id()
            if ident not in [c["id"] for c in result]:
                result.append({"id": ident, "name": name})
        ids = [c["id"] for c in result]
        if "done" not in ids or len(ids) < 2:
            raise Problem("Нужна колонка «выполнено» и хотя бы ещё одна")
        first = next(i for i in ids if i != "done")
        tasks = self.tasks(space)
        for task in tasks:
            if task["column"] not in ids:
                task["column"] = first
        self._write(self._space_dir(space) / "columns.json", result)
        self._save_tasks(space, tasks)

    def delete_task(self, space, task):
        self._save_tasks(space, [t for t in self.tasks(space) if t["id"] != task])

    # --- заметки: md-файлы, картинки рядом в img/

    def _note(self, space, name):
        if not re.fullmatch(r"[\w-]+", name):
            raise Problem("Недопустимое имя заметки")
        return self._space_dir(space) / "notes" / f"{name}.md"

    def notes(self, space):
        folder = self._space_dir(space) / "notes"
        found = []
        for path in sorted(folder.glob("*.md"), key=lambda p: p.stat().st_mtime, reverse=True):
            text = path.read_text(encoding="utf-8", errors="replace")
            first = next((line for line in text.splitlines() if line.strip()), "")
            found.append({"name": path.stem, "title": first.lstrip("# ").strip() or path.stem,
                          "text": text, "changed": int(path.stat().st_mtime)})
        return found

    def add_note(self, space, title, body=""):
        title = " ".join(title.split()) or "Без названия"
        name, n = _slug(title), 1
        while self._note(space, name).exists():
            n += 1
            name = f"{_slug(title)}-{n}"
        self._write(self._note(space, name), f"# {title}\n\n{body}")
        return name

    def save_note(self, space, name, text):
        path = self._note(space, name)
        if not path.exists():
            raise Problem("Заметка удалена")
        self._write(path, text)

    def delete_note(self, space, name):
        self._note(space, name).unlink(missing_ok=True)

    # --- картинки

    def _save_image(self, folder, data):
        if len(data) > MAX_IMAGE:
            raise Problem("Картинка больше 20 МБ")
        ext = next((e for magic, e in IMAGE_TYPES.items() if data.startswith(magic)), None)
        if not ext:
            raise Problem("Это не картинка (нужны png, jpg, gif или webp)")
        folder.mkdir(parents=True, exist_ok=True)
        name = f"{datetime.date.today():%Y%m%d}-{_id()}.{ext}"
        (folder / name).write_bytes(data)
        return name

    def note_image(self, space, data):
        """data — base64; возвращает путь, который пишется в md."""
        return "img/" + self._save_image(self._space_dir(space) / "notes" / "img", base64.b64decode(data))

    def file(self, relative):
        """Картинка из папки данных по пути из интерфейса; наружу выйти нельзя."""
        path = (self.root / relative).resolve()
        if self.root.resolve() not in path.parents or not path.is_file() or ".git" in path.parts:
            raise Problem("Файл не найден")
        return path

    # --- вишлист, общий для всех пространств

    def wishes(self):
        # у записей, сделанных до появления валюты, цена в рублях
        return [{**w, "currency": w.get("currency") or "₽", "tags": w.get("tags", [])}
                for w in self._read(self.root / "wishlist" / "items.json", [])]

    def _save_wishes(self, items):
        self._write(self.root / "wishlist" / "items.json", items)

    def add_wish(self, title="", kind="thing", price=0, image=None, currency="₽", tags=""):
        item = {"id": _id(), "title": " ".join(title.split()) or "Без названия",
                "kind": kind if kind in KINDS else "thing", "price": _price(price), "currency": _currency(currency),
                "tags": norm_tags(tags), "state": "want", "link": "", "note": "", "image": ""}
        if image:
            item["image"] = self._save_image(self.root / "wishlist" / "img", base64.b64decode(image))
        self._save_wishes(self.wishes() + [item])
        return item

    def update_wish(self, wish, image=None, **fields):
        items = self.wishes()
        for item in items:
            if item["id"] != wish:
                continue
            for key in ("title", "link", "note"):
                if key in fields:
                    item[key] = str(fields[key]).strip()
            if fields.get("kind") in KINDS:
                item["kind"] = fields["kind"]
            if fields.get("state") in STATES:
                item["state"] = fields["state"]
            if "price" in fields:
                item["price"] = _price(fields["price"])
            if "currency" in fields:
                item["currency"] = _currency(fields["currency"])
            if "tags" in fields:
                item["tags"] = norm_tags(fields["tags"])
            if image:
                item["image"] = self._save_image(self.root / "wishlist" / "img", base64.b64decode(image))
        self._save_wishes(items)

    def delete_wish(self, wish):
        self._save_wishes([w for w in self.wishes() if w["id"] != wish])

    # --- долги: кому я должен и кто должен мне, общие для всех пространств

    def debts(self):
        items = self._read(self.root / "debts.json", [])
        for item in items:
            item.setdefault("tags", [])
            item["left"] = round(item["amount"] - sum(p["amount"] for p in item["paid"]), 2)
        return items

    def _save_debts(self, items):
        self._write(self.root / "debts.json", [{k: v for k, v in d.items() if k != "left"} for d in items])

    def add_debt(self, who="", amount="", direction="out", note="", due="", tags=""):
        who = " ".join(str(who).split())
        if not who:
            raise Problem("Укажите, с кем долг")
        value, currency = money(amount)
        if due and not re.fullmatch(r"\d{4}-\d{2}-\d{2}", str(due)):
            raise Problem("Срок вернуть: дата вида 2027-01-31")
        item = {"id": _id(), "who": who, "amount": value, "currency": currency,
                "direction": "in" if direction == "in" else "out", "note": str(note).strip(),
                "date": datetime.date.today().isoformat(), "due": due or "", "tags": norm_tags(tags), "paid": []}
        self._save_debts(self.debts() + [item])
        return item["id"]

    def pay_debt(self, debt, amount=""):
        items = self.debts()
        item = next((d for d in items if d["id"] == debt), None)
        if not item:
            raise Problem("Долг не найден")
        value, _ = money(amount, item["currency"])
        if value > item["left"] + 0.005:
            raise Problem(f"Остаток меньше: {item['left']:g} {item['currency']}")
        item["paid"].append({"date": datetime.date.today().isoformat(), "amount": value})
        self._save_debts(items)

    def more_debt(self, debt, amount=""):
        """Занял (или одолжил) ещё: сумма долга растёт, прибавка остаётся в истории."""
        items = self.debts()
        item = next((d for d in items if d["id"] == debt), None)
        if not item:
            raise Problem("Долг не найден")
        value, _ = money(amount, item["currency"])
        item["amount"] = round(item["amount"] + value, 2)
        item.setdefault("more", []).append({"date": datetime.date.today().isoformat(), "amount": value})
        self._save_debts(items)

    def edit_debt(self, debt, who=None, amount=None, note=None, due=None, tags=None):
        items = self.debts()
        item = next((d for d in items if d["id"] == debt), None)
        if not item:
            raise Problem("Долг не найден")
        if who is not None:
            who = " ".join(str(who).split())
            if not who:
                raise Problem("Укажите, с кем долг")
            item["who"] = who
        if amount not in (None, ""):
            value, currency = money(amount, item["currency"])
            if value + 0.005 < item["amount"] - item["left"]:
                raise Problem("Сумма меньше уже возвращённого")
            item["amount"], item["currency"] = value, currency
        if note is not None:
            item["note"] = str(note).strip()
        if due is not None:
            if due and not re.fullmatch(r"\d{4}-\d{2}-\d{2}", str(due)):
                raise Problem("Срок вернуть: дата вида 2027-01-31")
            item["due"] = due
        if tags is not None:
            item["tags"] = norm_tags(tags)
        self._save_debts(items)

    def delete_debt(self, debt):
        self._save_debts([d for d in self.debts() if d["id"] != debt])

    # --- теги: общий слой для всех разделов

    def tag_rename(self, old, new):
        """Переименовывает тег везде, где он записан в данных стола; если новый уже есть — теги сливаются.
        Возвращает, сколько объектов изменилось."""
        old, new = tag_pair(old, new)
        if old == new:
            return 0
        inline = re.compile(r"(?<!\S)#" + re.escape(old) + r"(?![\w-])", re.I)
        changed = 0
        for space in self.spaces():
            sid = space["id"]
            tasks = self.tasks(sid)
            if n := swap_tag(tasks, old, new):
                self._save_tasks(sid, tasks)
                changed += n
            zones = self.zones(sid)
            if n := swap_tag(zones, old, new):
                self._save_zones(sid, zones)
                changed += n
            stickers = self.stickers(sid)
            hit = [t for t in stickers if inline.search(t["text"])]
            for t in hit:
                t["text"] = inline.sub("#" + new, t["text"])
            if hit:
                self._write(self._space_dir(sid) / "stickers.json", stickers)
                changed += len(hit)
            for path in (self._space_dir(sid) / "notes").glob("*.md"):
                text = path.read_text(encoding="utf-8", errors="replace")
                if inline.search(text):
                    self._write(path, inline.sub("#" + new, text))
                    changed += 1
        wishes = self.wishes()
        if n := swap_tag(wishes, old, new):
            self._save_wishes(wishes)
            changed += n
        debts = self.debts()
        if n := swap_tag(debts, old, new):
            self._save_debts(debts)
            changed += n
        return changed

    # --- стикеры и зоны на холсте

    def stickers(self, space):
        return self._read(self._space_dir(space) / "stickers.json", [])

    def add_sticker(self, space, text="", image=None):
        items = self.stickers(space)
        item = {"id": _id(), "text": str(text), "color": len(items) % 4, "image": ""}
        if image:
            item["image"] = self._save_image(self._space_dir(space) / "notes" / "img", base64.b64decode(image))
        self._write(self._space_dir(space) / "stickers.json", items + [item])
        return item["id"]

    def update_sticker(self, space, sticker, text=None, color=None):
        items = self.stickers(space)
        for item in items:
            if item["id"] == sticker:
                if text is not None:
                    item["text"] = str(text)
                if color is not None:
                    item["color"] = int(color) % 4
        self._write(self._space_dir(space) / "stickers.json", items)

    def delete_sticker(self, space, sticker):
        self._write(self._space_dir(space) / "stickers.json",
                    [s for s in self.stickers(space) if s["id"] != sticker])

    def zones(self, space):
        return [dict(z, tags=z.get("tags", [])) for z in self._read(self._space_dir(space) / "zones.json", [])]

    def _save_zones(self, space, items):
        self._write(self._space_dir(space) / "zones.json", items)

    def add_zone(self, space, title, box=None):
        items = self.zones(space)
        box = [max(0, int(v)) for v in box][:4] if box else [20, 20, 520, 360]
        name, tags = _split_tags(title)
        self._save_zones(space, items + [{"id": _id(), "title": name or "зона", "tags": tags, "box": box}])

    def update_zone(self, space, zone, title=None, box=None, folded=None, members=None, tags=None):
        items = self.zones(space)
        for item in items:
            if item["id"] == zone:
                if title is not None and title.strip():
                    # «сайт #ромашка» в названии зоны: слово остаётся названием, #тег уходит в теги
                    # (в поле названия теги видны и правятся вместе с ним, поэтому набор тегов заменяется)
                    name, found = _split_tags(title)
                    if name:
                        item["title"] = name
                    item["tags"] = found
                if tags is not None:
                    item["tags"] = norm_tags(tags)
                if box is not None:
                    item["box"] = [max(0, int(v)) for v in box][:4]
                if folded is not None:
                    item["folded"] = bool(folded)
                if members is not None:  # что было внутри в момент сворачивания
                    item["members"] = [str(m) for m in members]
        self._save_zones(space, items)

    def delete_zone(self, space, zone):
        self._save_zones(space, [z for z in self.zones(space) if z["id"] != zone])

    # --- закреплённое: что угодно со стола можно положить на холст отдельной карточкой

    def pins(self, space):
        return self._read(self._space_dir(space) / "pins.json", [])

    def add_pin(self, space, kind, ref="", title=""):
        if kind not in PIN_KINDS:
            raise Problem("Такую карточку добавить нельзя")
        items = self.pins(space)
        if any(p["kind"] == kind and p["ref"] == str(ref) for p in items):
            raise Problem("Она уже на холсте")
        title = " ".join(str(title).split())[:80] or kind
        self._write(self._space_dir(space) / "pins.json", items + [{"id": _id(), "kind": kind, "ref": str(ref), "title": title}])

    def remove_pin(self, space, pin):
        self._write(self._space_dir(space) / "pins.json", [p for p in self.pins(space) if p["id"] != pin])
        layout = self.canvas(space)
        if layout.pop("pin:" + pin, None) is not None:
            self._write(self._space_dir(space) / "canvas.json", layout)

    # --- холст

    def canvas(self, space):
        return self._read(self._space_dir(space) / "canvas.json", {})

    def place(self, space, card, box):
        """box = [x, y, ширина, высота] или None, чтобы убрать карточку с холста."""
        layout = self.canvas(space)
        layout[str(card)] = None if box is None else [max(0, int(v)) for v in box][:4]
        self._write(self._space_dir(space) / "canvas.json", layout)

    def arrange(self, space):
        self._write(self._space_dir(space) / "canvas.json", {})

    def state(self, space):
        return {"spaces": [dict(s, open=sum(t["column"] != "done" for t in self.tasks(s["id"])))
                           for s in self.spaces()],
                "space": space, "tasks": self.tasks(space), "columns": self.columns(space), "pins": self.pins(space), "notes": self.notes(space),
                "wishes": self.wishes(), "debts": self.debts(), "canvas": self.canvas(space),
                "stickers": self.stickers(space), "zones": self.zones(space)}

    def board(self):
        """Дела всех пространств — для сигналов о срочном."""
        return [dict(t, space=s["id"], sheet=s["name"]) for s in self.spaces() for t in self.tasks(s["id"])]


# --- git

def git(root, *args, check=True, env=None):
    env = dict(env or os.environ, GIT_TERMINAL_PROMPT="0", LC_ALL="C")
    env.setdefault("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=10")
    started = time.perf_counter()
    try:
        done = subprocess.run(["git", "-C", str(root), *args], capture_output=True, text=True,
                              env=env, timeout=90, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        journal.LOG.error("git %s: нет ответа за 90 с", " ".join(args[:2]))
        raise Problem("git не ответил за 90 секунд") from None
    except OSError as error:
        journal.LOG.error("git не запустился: %s", error)
        raise Problem("Не найден git") from None
    ms = (time.perf_counter() - started) * 1000
    journal.LOG.debug("git %s → код %d, %.0f мс", " ".join(args[:3]), done.returncode, ms)
    if done.returncode:
        journal.LOG.log(30 if check else 10, "git %s → код %d: %s", " ".join(args[:3]), done.returncode,
                        (done.stderr or done.stdout).strip()[-300:])
    if check and done.returncode:
        raise Problem((done.stderr or done.stdout).strip()[-400:] or "git вернул ошибку")
    return done


def web_address(url):
    """Адрес, по которому репозиторий виден без входа; None для папки на этом компьютере."""
    match = (re.fullmatch(r"(?:ssh://)?[\w.-]+@([\w.-]+)(?::\d+/|:|/)(.+)", url)
             or re.fullmatch(r"https?://(?:[^@/]+@)?([\w.:-]+)/(.+)", url))
    if match:
        return f"https://{match.group(1)}/{match.group(2)}"
    if url.startswith(("/", "file://")):
        return None
    raise Problem("Адрес вида git@github.com:логин/репозиторий.git")


def ensure_private(root, url):
    """Отправляем только туда, куда посторонний без входа не заглянет."""
    address = web_address(url)
    if address is None:
        return
    # без настроек и паролей пользователя: смотрим глазами постороннего
    env = dict(os.environ, HOME="/dev/null", XDG_CONFIG_HOME="/dev/null", GIT_CONFIG_NOSYSTEM="1",
               GIT_ASKPASS="/bin/false", SSH_ASKPASS="/bin/false")
    done = git(root, "-c", "credential.helper=", "ls-remote", address, check=False, env=env)
    if done.returncode == 0:
        raise Problem("Репозиторий открытый. Личные данные в него не отправляются.")
    closed = ("Authentication failed", "could not read Username", "terminal prompts disabled",
              "not found", "returned error: 401", "returned error: 403", "returned error: 404")
    if not any(sign in done.stderr for sign in closed):
        raise Problem("Не удалось проверить, что репозиторий закрыт. Проверьте сеть.")


class Sync:
    def __init__(self, root):
        self.root = pathlib.Path(root)

    def _init(self):
        if not (self.root / ".git").exists():
            git(self.root, "init", "-q", "-b", "main")

    def remote(self):
        if not (self.root / ".git").exists():
            return ""
        return git(self.root, "remote", "get-url", "origin", check=False).stdout.strip()

    def set_remote(self, url):
        url = url.strip()
        self._init()
        if url:
            web_address(url)
        git(self.root, "remote", "remove", "origin", check=False)
        if url:
            git(self.root, "remote", "add", "origin", url)

    def author(self):
        return {key: git(self.root, "config", f"user.{key}", check=False).stdout.strip() for key in ("name", "email")}

    def set_author(self, name, email):
        self._init()
        for key, value in (("name", name.strip()), ("email", email.strip())):
            if value:
                git(self.root, "config", f"user.{key}", value)
            else:
                git(self.root, "config", "--unset", f"user.{key}", check=False)

    def status(self):
        if not shutil.which("git"):
            return {"remote": "", "changes": [], "ahead": 0}
        self._init()
        changes = git(self.root, "-c", "core.quotepath=off", "status", "--porcelain", "-uall").stdout.splitlines()
        count = git(self.root, "rev-list", "--count", "HEAD", "--not", "--remotes", check=False)
        home = str(pathlib.Path.home())
        return {"folder": str(self.root).replace(home, "~", 1), "author": self.author(),
                "remote": self.remote(), "changes": [line[3:] for line in changes],
                "ahead": int(count.stdout or 0) if count.returncode == 0 else 0}

    def commit(self):
        self._init()
        git(self.root, "add", "-A")
        if git(self.root, "diff", "--cached", "--quiet", check=False).returncode == 0:
            return False
        who = []
        if not git(self.root, "config", "user.email", check=False).stdout.strip():
            who = ["-c", "user.name=desk", "-c", "user.email=desk@localhost"]
        git(self.root, *who, "commit", "-q", "-m", f"стол: {datetime.datetime.now():%d.%m.%Y %H:%M}")
        return True

    def push(self):
        made = self.commit()
        url = self.remote()
        if not url:
            return "Сохранено в git на этом компьютере. Адрес репозитория задаётся в настройках."
        ensure_private(self.root, url)
        done = git(self.root, "push", "-u", "origin", "HEAD", check=False)
        if done.returncode:
            if "rejected" in done.stderr:
                raise Problem("В репозитории есть изменения новее. Сначала «забрать».")
            raise Problem(done.stderr.strip()[-400:])
        return "Отправлено" if made or "up-to-date" not in done.stderr else "Отправлять нечего"

    def pull(self):
        url = self.remote()
        if not url:
            raise Problem("Сначала укажите адрес репозитория")
        self.commit()
        branch = git(self.root, "symbolic-ref", "--short", "HEAD").stdout.strip()
        if not git(self.root, "ls-remote", "--heads", "origin", branch).stdout.strip():
            return "В репозитории пока пусто"
        who = []
        if not git(self.root, "config", "user.email", check=False).stdout.strip():
            who = ["-c", "user.name=desk", "-c", "user.email=desk@localhost"]
        done = git(self.root, *who, "pull", "--rebase", "origin", branch, check=False)
        if done.returncode:
            git(self.root, "rebase", "--abort", check=False)
            raise Problem("Изменения пересеклись, всё оставлено как было. " + done.stderr.strip()[-200:])
        return "Забрано"
