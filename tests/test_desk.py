#!/usr/bin/env python3
"""Хранилище «Рабочего стола» и отправка в git (в локальный репозиторий)."""
import base64
import datetime
import json
import os
import pathlib
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "desk"))
import store  # noqa: E402

PNG = base64.b64encode(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWmMIQAAAABJRU5ErkJggg==")).decode()


def refused(action):
    try:
        action()
    except store.Problem:
        return True
    return False


with tempfile.TemporaryDirectory() as tmp:
    base = pathlib.Path(tmp)
    saved_home, os.environ["HOME"] = os.environ["HOME"], str(base)
    os.environ.pop("DESK_DATA", None)
    assert store.data_root() == base / "Desk"
    store.Store(base / "Desk").add_space("второе")
    (base / "чужая").mkdir()
    (base / "чужая/секрет").write_text("x")
    for bad in ("", str(base), str(base / "чужая"), str(base / "Desk/внутри")):
        assert refused(lambda: store.move_data(base / "Desk", bad)), bad
    moved = store.move_data(base / "Desk", "~/новая")
    assert store.data_root() == moved and len(store.Store(moved).spaces()) == 2 and (base / "Desk/spaces.json").exists()
    sync = store.Sync(moved)
    sync.set_author("Имя", "a@example.invalid")
    assert sync.status()["author"] == {"name": "Имя", "email": "a@example.invalid"}
    assert store.settings()["notify"] is True and store.settings()["zoom"] == 1.0
    store.save_setting("zoom", 1.15)
    store.save_setting("notify", False)
    assert store.data_root() == moved and store.settings()["zoom"] == 1.15 and store.settings()["notify"] is False
    assert refused(lambda: store.save_setting("zoom", "9")) and refused(lambda: store.save_setting("shell", "x"))
    first = store.Store(moved).spaces()[0]["id"]
    store.Store(moved).color_space(first, store.COLORS[3])
    assert store.Store(moved).spaces()[0]["color"] == store.COLORS[3]
    assert refused(lambda: store.Store(moved).color_space(first, "red"))
    os.environ["HOME"] = saved_home

now = datetime.datetime(2026, 12, 20, 15, 0)
assert store.parse_task("созвон завтра 15:00 #Сайт", now) == {"title": "созвон", "tags": ["сайт"], "due": "2026-12-21T15:00"}
assert store.parse_task("отчёт 25.12", now)["due"] == "2026-12-25"
assert store.parse_task("отчёт 5.01", now)["due"] == "2027-01-05"
assert store.parse_task("версия 45.99 и 99:99", now) == {"title": "версия 45.99 и 99:99", "tags": [], "due": ""}
print("разбор дела: ok")

with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    desk = store.Store(tmp / "data")
    space = desk.spaces()[0]["id"]
    task = desk.add_task(space, "поправить корзину сегодня")
    assert [c["id"] for c in desk.columns(space)] == ["todo", "doing", "done"]
    cols = desk.columns(space)
    desk.set_columns(space, cols + [{"name": "проверка"}])
    review = desk.columns(space)[-1]["id"]
    desk.update_task(space, task["id"], column=review)
    assert desk.tasks(space)[0]["column"] == review
    desk.set_columns(space, cols)
    assert desk.tasks(space)[0]["column"] == "todo"
    for bad in (cols[:2], cols[2:], cols + [{"name": " "}]):
        try:
            desk.set_columns(space, bad)
        except store.Problem:
            pass
        else:
            raise AssertionError(bad)
    desk.add_pin(space, "server", "deploy@host", "стенд")
    assert desk.pins(space)[0]["title"] == "стенд" and desk.state(space)["pins"][0]["kind"] == "server"
    for bad in (("server", "deploy@host"), ("virus", "x")):
        try:
            desk.add_pin(space, *bad)
        except store.Problem:
            pass
        else:
            raise AssertionError(bad)
    desk.place(space, "pin:" + desk.pins(space)[0]["id"], [1, 2, 3, 4])
    desk.remove_pin(space, desk.pins(space)[0]["id"])
    assert desk.pins(space) == [] and not any(k.startswith("pin:") for k in desk.canvas(space))
    desk.update_task(space, task["id"], column="doing", title="корзина")
    assert desk.tasks(space)[0]["column"] == "doing" and desk.tasks(space)[0]["title"] == "корзина"
    assert refused(lambda: desk.add_task(space, "  #только-тег "))
    assert refused(lambda: desk.tasks("../.."))

    first, second = desk.add_note(space, "Созвон"), desk.add_note(space, "Созвон")
    assert (first, second) == ("созвон", "созвон-2")
    assert refused(lambda: desk.save_note(space, "../x", "y"))
    image = desk.note_image(space, PNG)
    assert desk.file(f"spaces/{space}/notes/{image}").stat().st_size > 0
    assert refused(lambda: desk.file("../../etc/passwd"))
    assert refused(lambda: desk.note_image(space, base64.b64encode(b"#!/bin/sh").decode()))

    wish = desk.add_wish("Остров маяков", "nintendo", 4599, PNG)
    desk.update_wish(wish["id"], state="playing", price=-5)
    assert desk.wishes()[0]["state"] == "playing" and desk.wishes()[0]["price"] == 0
    assert desk.wishes()[0]["currency"] == "₽"
    desk.update_wish(wish["id"], price="59,99".replace(",", "."), currency="$")
    assert (desk.wishes()[0]["price"], desk.wishes()[0]["currency"]) == (59.99, "$")
    desk.update_wish(wish["id"], price="60", currency="usd")
    assert (desk.wishes()[0]["price"], desk.wishes()[0]["currency"]) == (60, "$")
    for bad in ({"currency": "монеты"}, {"price": "много"}):
        try:
            desk.update_wish(wish["id"], **bad)
            raise AssertionError("принято лишнее")
        except store.Problem:
            pass
    desk.update_wish(wish["id"], price=4599, currency="₽")

    # теги: один и тот же слой у задач, желаний, долгов, стикеров, заметок и зон
    assert store.norm_tags("#Сайт, срочно  сайт !!") == ["сайт", "срочно"]
    desk.update_wish(wish["id"], tags="#игры #сайт")
    assert desk.wishes()[0]["tags"] == ["игры", "сайт"]
    debt = desk.add_debt("Леха", "1000", tags="#сайт")
    assert [d["tags"] for d in desk.debts() if d["id"] == debt] == [["сайт"]]
    desk.edit_debt(debt, tags="сайт, личное")
    assert [d["tags"] for d in desk.debts() if d["id"] == debt] == [["сайт", "личное"]]
    tagged = desk.add_task(space, "проверить #сайт")
    desk.update_task(space, tagged["id"], tags="сайт срочно")
    assert [t["tags"] for t in desk.tasks(space) if t["id"] == tagged["id"]] == [["сайт", "срочно"]]
    sticker = desk.add_sticker(space, "купить #сайт-хостинг и #сайт")
    note = desk.add_note(space, "План", "делаем #сайт завтра, а #сайты потом")
    desk.add_zone(space, "Работа #сайт")
    assert desk.zones(space)[-1]["title"] == "Работа" and desk.zones(space)[-1]["tags"] == ["сайт"]
    zone = desk.zones(space)[-1]["id"]
    desk.update_zone(space, zone, title="Работа #сайт #срочно")
    assert desk.zones(space)[-1]["tags"] == ["сайт", "срочно"]
    desk.update_zone(space, zone, title="Работа #срочно")  # убранный из названия тег снимается
    assert desk.zones(space)[-1]["tags"] == ["срочно"]
    desk.update_zone(space, zone, title="Работа #сайт")
    assert refused(lambda: desk.tag_rename("два слова", "x")) and refused(lambda: desk.tag_rename("сайт", ""))
    changed = desk.tag_rename("сайт", "проект")
    assert changed >= 6, changed
    assert desk.wishes()[0]["tags"] == ["игры", "проект"]
    assert [d["tags"] for d in desk.debts() if d["id"] == debt] == [["проект", "личное"]]
    assert [t["tags"] for t in desk.tasks(space) if t["id"] == tagged["id"]] == [["проект", "срочно"]]
    assert [s["text"] for s in desk.stickers(space) if s["id"] == sticker] == ["купить #сайт-хостинг и #проект"]
    assert "#проект завтра, а #сайты потом" in next(n["text"] for n in desk.notes(space) if n["name"] == note)
    # слияние: перенос в уже существующий тег не плодит повторов
    desk.tag_rename("срочно", "проект")
    assert [t["tags"] for t in desk.tasks(space) if t["id"] == tagged["id"]] == [["проект"]]
    for undo in (lambda: desk.delete_debt(debt), lambda: desk.delete_task(space, tagged["id"]), lambda: desk.delete_sticker(space, sticker),
                 lambda: desk.delete_note(space, note), lambda: desk.delete_zone(space, zone)):
        undo()  # остальные проверки ниже рассчитаны на прежний набор данных

    desk.place(space, "tasks", [10, -5, 700, 300])
    assert desk.canvas(space)["tasks"] == [10, 0, 700, 300]
    desk.arrange(space)
    assert desk.canvas(space) == {}

    (tmp / "data/spaces" / space / "tasks.json").write_text("{сломано", encoding="utf-8")
    assert desk.tasks(space) == [] and list((tmp / "data/spaces" / space).glob("*.broken"))
    desk.add_task(space, "после поломки")
    print("хранилище: ok")

    d1 = desk.add_debt("Иван", "5 000 ₽", "out", "на ремонт")
    d2 = desk.add_debt("Анна", "30 $", "in")
    assert [d["left"] for d in desk.debts()] == [5000, 30] and desk.debts()[1]["currency"] == "$"
    desk.pay_debt(d1, "2000")
    assert desk.debts()[0]["left"] == 3000
    assert refused(lambda: desk.pay_debt(d1, "9999")) and refused(lambda: desk.add_debt("", "5")) and refused(lambda: desk.add_debt("x", "abc"))
    assert refused(lambda: desk.add_debt("x", "0")) and refused(lambda: desk.add_debt("x", "5", due="завтра"))
    desk.pay_debt(d1, "3000")
    assert desk.debts()[0]["left"] == 0
    desk.more_debt(d2, "20")
    assert desk.debts()[1]["left"] == 50 and desk.debts()[1]["more"][0]["amount"] == 20
    desk.edit_debt(d2, who="Анна К", amount="45", note="книги", due="2027-02-01")
    assert desk.debts()[1]["who"] == "Анна К" and desk.debts()[1]["left"] == 45 and desk.debts()[1]["due"] == "2027-02-01"
    assert refused(lambda: desk.edit_debt(d1, amount="100")) and refused(lambda: desk.edit_debt(d2, who="")) and refused(lambda: desk.more_debt(d2, "0"))
    desk.delete_debt(d2)
    assert [d["id"] for d in desk.debts()] == [d1] and "left" not in json.loads((tmp / "data/debts.json").read_text())[0]
    print("долги: ok")

    os.environ["GIT_CONFIG_GLOBAL"] = "/dev/null"
    subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(tmp / "remote.git")], check=True)
    sync = store.Sync(tmp / "data")
    assert "на этом компьютере" in sync.push()
    assert sync.status()["ahead"] == 1
    sync.set_remote(str(tmp / "remote.git"))
    assert sync.push() == "Отправлено"
    assert sync.status()["changes"] == [] and sync.status()["ahead"] == 0
    listed = subprocess.run(["git", "-C", str(tmp / "remote.git"), "ls-tree", "-r", "--name-only", "main"],
                            capture_output=True, text=True, check=True).stdout
    assert "wishlist/items.json" in listed and ".broken" not in listed

    other = tmp / "other"
    subprocess.run(["git", "clone", "-q", str(tmp / "remote.git"), str(other)], check=True)
    store.Store(other).add_wish("с другого компьютера")
    store.Sync(other).push()
    desk.add_task(space, "местное дело")
    assert sync.pull() == "Забрано"
    assert any(w["title"] == "с другого компьютера" for w in desk.wishes())
    assert any(t["title"] == "местное дело" for t in desk.tasks(space))

    assert store.web_address("git@github.com:me/data.git") == "https://github.com/me/data.git"
    assert store.web_address("ssh://git@host.example:2222/me/data") == "https://host.example/me/data"
    assert store.web_address("https://token@github.com/me/data") == "https://github.com/me/data"
    assert refused(lambda: store.web_address("ext::sh -c id"))
    assert refused(lambda: sync.set_remote("--upload-pack=x"))

    # открытость проверяется без сети: подменяем ответ git
    real = store.git
    for code, error, ok in ((0, "", False), (128, "fatal: could not read Username", True),
                            (128, "fatal: Could not resolve host", False)):
        store.git = lambda *a, **k: subprocess.CompletedProcess(a, code, "", error)
        assert refused(lambda: store.ensure_private(tmp, "git@github.com:me/data.git")) != ok, error
    store.git = real
    print("git: ok")
