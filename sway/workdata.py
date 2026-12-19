"""Фриланс: конторы, часы и счета. Только данные и подсчёты, без окон.

Связующая нить — тег конторы (#ромашка): по нему находятся её дела, папки, стикеры и заметки.
Всё лежит в ~/.config/chernila/work.json (права 600) и в репозиторий не попадает.
"""
import datetime
import json
import os
import pathlib
import re
import uuid

STORE = pathlib.Path.home() / ".config/chernila/work.json"
INVOICES = pathlib.Path.home() / "Documents/chernila-счета"
CURRENCIES = {"₽": "₽", "р": "₽", "руб": "₽", "$": "$", "usd": "$", "€": "€", "eur": "€",
              "₸": "₸", "тг": "₸", "₴": "₴", "грн": "₴"}
TAG = r"(?<!\S)#([\w-]+)"


def empty():
    return {"clients": [], "entries": [], "invoices": []}


def load():
    try:
        data = json.loads(STORE.read_text(encoding="utf-8"))
        return {key: list(data.get(key, [])) for key in empty()}
    except FileNotFoundError:
        return empty()
    except (ValueError, AttributeError, TypeError):
        STORE.rename(STORE.with_suffix(".broken"))
        return empty()


def save(data):
    STORE.parent.mkdir(parents=True, exist_ok=True)
    tmp = STORE.with_suffix(".tmp")
    with open(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, indent=1)
    os.replace(tmp, STORE)


def new_id():
    return uuid.uuid4().hex[:8]


def slug(name):
    return re.sub(r"[^\w-]+", "-", name.lower()).strip("-")


def tags_in(text):
    """Текст без тегов и сами теги."""
    tags = [t.lower() for t in re.findall(TAG, text)]
    return " ".join(re.sub(TAG, "", text).split()), tags


def parse_client(text):
    """«Ромашка 2000 ₽ #ромашка» -> название, ставка в час, валюта, тег. Всё, кроме названия, по желанию."""
    text, tags = tags_in(text)
    rate, currency = 0.0, ""
    match = re.search(r"(?<!\S)(\d+(?:[.,]\d+)?)\s*(₽|руб|р|\$|usd|€|eur|₸|тг|₴|грн)?(?:/ч)?$", text, re.I)
    if match and match.start():
        rate = float(match[1].replace(",", "."))
        currency = CURRENCIES.get((match[2] or "").lower(), "")
        text = text[:match.start()].strip()
    name = text.replace("/", "-").lstrip(".").strip()
    return {"name": name, "rate": rate, "currency": currency, "tag": tags[0] if tags else slug(name)}


def add_client(data, text):
    """Новая контора или новая ставка у существующей. Возвращает её или None."""
    new = parse_client(text)
    if not new["name"] or not new["tag"]:
        return None
    for client in data["clients"]:
        if client["name"].lower() == new["name"].lower():
            if new["rate"]:
                client["rate"] = new["rate"]
                client["currency"] = new["currency"] or client["currency"]
            return client
    client = dict(new, id=new_id(), currency=new["currency"] or "₽")
    data["clients"].append(client)
    return client


def parse_hours(text):
    """«1:30 правки», «1,5 созвон», «45м» -> (часы, остаток). Часы None, если числа в начале нет."""
    text = text.strip()
    match = re.match(r"(\d{1,2}):([0-5]\d)(?=\s|$)", text)
    if match:
        hours = int(match[1]) + int(match[2]) / 60
    else:
        match = re.match(r"(\d+(?:[.,]\d+)?)\s*(мин|м|ч)?(?=\s|$)", text)
        if not match:
            return None, text
        hours = float(match[1].replace(",", ".")) / (60 if match[2] in ("м", "мин") else 1)
    if not 0 < hours <= 24:
        return None, text
    return hours, text[match.end():].strip()


def stamp(when):
    return when.isoformat(timespec="seconds")


def running(data):
    return next((e for e in data["entries"] if not e["end"]), None)


def hours(entry, now):
    end = datetime.datetime.fromisoformat(entry["end"]) if entry["end"] else now
    return max((end - datetime.datetime.fromisoformat(entry["start"])).total_seconds(), 0) / 3600


def clock(value):
    minutes = int(value * 60 + 0.5)
    return f"{minutes // 60}:{minutes % 60:02d}"


def money(value, currency):
    text = f"{value:,.2f}".replace(",", " ")
    return f"{text.removesuffix('.00')} {currency}"


def entry_for(client, note, start, end, extra_tags=()):
    note, tags = tags_in(note)
    return {"id": new_id(), "client": client["id"], "start": stamp(start), "end": stamp(end) if end else "",
            "note": note, "tags": sorted({client["tag"], *tags, *extra_tags}), "rate": client["rate"],
            "invoice": ""}


def stop(data, now):
    entry = running(data)
    if entry:
        entry["end"] = stamp(now)


def start(data, client, note, now, extra_tags=()):
    stop(data, now)  # идёт только один таймер
    data["entries"].append(entry_for(client, note, now, None, extra_tags))


def log(data, client, text, now):
    """Часы задним числом: «1.5 что сделано #тег»."""
    value, note = parse_hours(text)
    if value is None:
        return False
    data["entries"].append(entry_for(client, note, now - datetime.timedelta(hours=value), now))
    return True


def totals(data, client, now):
    mine = [e for e in data["entries"] if e["client"] == client["id"]]
    month = [e for e in mine if e["start"][:7] == now.strftime("%Y-%m")]
    open_ = [e for e in mine if not e["invoice"]]
    return {"month_hours": sum(hours(e, now) for e in month),
            "month_sum": sum(hours(e, now) * e["rate"] for e in month),
            "open_hours": sum(hours(e, now) for e in open_),
            "open_sum": sum(hours(e, now) * e["rate"] for e in open_),
            "waiting": sum(i["sum"] for i in data["invoices"] if i["client"] == client["id"] and not i["paid"])}


def invoice(data, client, now, folder=None):
    """Собирает все невыставленные часы в счёт (markdown-файл). None, если выставлять нечего."""
    chosen = sorted((e for e in data["entries"] if e["client"] == client["id"] and e["end"] and not e["invoice"]),
                    key=lambda e: e["start"])
    if not chosen:
        return None
    total_hours, total, lines = 0.0, 0.0, []
    for e in chosen:
        value = round(hours(e, now), 2)
        cost = round(value * e["rate"], 2)
        total_hours, total = total_hours + value, total + cost
        what = (e["note"] or "работа").replace("|", "/")
        lines.append(f"| {e['start'][8:10]}.{e['start'][5:7]} | {what} | {value:g} "
                     f"| {money(e['rate'], client['currency'])} | {money(cost, client['currency'])} |")
    folder = folder or INVOICES
    folder.mkdir(parents=True, exist_ok=True)
    key = new_id()
    path = folder / f"{now:%Y-%m-%d}-{client['tag']}-{key[:4]}.md"
    path.write_text("\n".join([
        f"# Счёт от {now:%d.%m.%Y} — {client['name']}", "",
        "| дата | работа | часы | ставка | сумма |", "|---|---|---:|---:|---:|", *lines, "",
        f"**Итого: {round(total_hours, 2):g} ч — {money(round(total, 2), client['currency'])}**", ""]),
        encoding="utf-8")
    for e in chosen:
        e["invoice"] = key
    bill = {"id": key, "client": client["id"], "date": now.date().isoformat(), "hours": round(total_hours, 2),
            "sum": round(total, 2), "currency": client["currency"], "paid": "", "file": str(path)}
    data["invoices"].append(bill)
    return bill


def cancel_invoice(data, key):
    data["invoices"] = [i for i in data["invoices"] if i["id"] != key]
    for e in data["entries"]:
        if e["invoice"] == key:
            e["invoice"] = ""


def name_of(data, key):
    return next((c["name"] for c in data["clients"] if c["id"] == key), "?")
