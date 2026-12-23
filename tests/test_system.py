#!/usr/bin/env python3
"""Системная часть «Рабочего стола»: в пустой домашней папке, без запуска чужих программ."""
import json
import os
import pathlib
import sys
import tempfile

sys.dont_write_bytecode = True
home = pathlib.Path(tempfile.mkdtemp())
os.environ["HOME"] = str(home)
repo = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(repo / "desk"))
import store  # noqa: E402
import system  # noqa: E402


def refused(action):
    try:
        action()
    except store.Problem:
        return True
    return False


# прежние списки копируются в стол, оригиналы не трогаются
(home / ".config/chernila").mkdir(parents=True)
(home / ".config/chernila/projects.json").write_text(json.dumps([{"name": "старый", "path": str(home), "tags": []}]))
root = home / "Desk"
desk = store.Store(root)
s = system.System(root)
assert s.projects()["items"][0]["name"] == "старый" and (root / "projects.json").exists()

# трей уведомлений: журнал из mako с временем, удалением и очисткой
fake = {"list": [], "history": [{"id": 1, "app_name": "a", "summary": "первое", "body": "x\n"}]}
s._mako = lambda command: fake[command]
tray = s.notifications()["items"]
assert [i["summary"] for i in tray] == ["первое"] and tray[0]["time"] is None and tray[0]["body"] == "x"
fake["history"] = [{"id": 2, "app_name": "b", "summary": "второе", "body": None}, {"id": 1, "app_name": "a", "summary": "первое", "body": "x"}]
fake["list"] = [{"id": 3, "app_name": "c", "summary": "третье", "body": ""}]
tray = s.notifications()["items"]
assert [i["summary"] for i in tray] == ["третье", "второе", "первое"] and tray[0]["time"] and len(s.notifications()["items"]) == 3
s.notification_remove(tray[1]["n"])
assert [i["summary"] for i in s.notifications()["items"]] == ["третье", "первое"]
fake.update(list=[], history=[{"id": 1, "app_name": "z", "summary": "после перезапуска", "body": ""}])
assert s.notifications()["items"][0]["summary"] == "после перезапуска"
s.notifications_clear()
assert s.notifications()["items"] == []
del s._mako

(home / "work").mkdir()
space = desk.spaces()[0]["id"]
s.project_add(str(home / "work"), "сайт #ромашка", space)
added = s.projects()["items"][1]
assert added["space"] == space and added["tags"] == ["ромашка"] and added["short"] == "~/work"
assert refused(lambda: s.project_add(str(home / "нет"))) and refused(lambda: s.project_open("/etc", "terminal"))
assert len(json.loads((home / ".config/chernila/projects.json").read_text())) == 1
s.project_remove(added["path"])
assert (home / "work").is_dir() and len(s.projects()["items"]) == 1

s.server_save("стенд", "ssh -p 2222 me@example.invalid", "тест")
assert s.servers()["servers"][0]["server"] == "me@example.invalid:2222"
s.server_save("стенд2", "me@example.invalid", old="me@example.invalid:2222")
assert [x["name"] for x in s.servers()["servers"]] == ["стенд2"]
assert refused(lambda: s.server_save("x", "-oProxyCommand=id")) and refused(lambda: s.server_check("other.invalid"))
# хосты из ~/.ssh/config: правка и «убрать» не трогают сам файл
(home / ".ssh").mkdir(exist_ok=True)
(home / ".ssh/config").write_text("Host alpha\n  HostName a.invalid\nHost beta\n  HostName b.invalid\n")
names = lambda: [x["name"] for x in s.servers()["servers"]]
assert names() == ["стенд2", "alpha", "beta"]
s.server_hide("alpha")
assert names() == ["стенд2", "beta"] and s.servers()["hidden"][0]["name"] == "alpha"
s.server_unhide("alpha")
assert names() == ["стенд2", "beta", "alpha"] or sorted(names()) == sorted(["стенд2", "alpha", "beta"])
s.server_save("бета", "beta", "заметка", old="beta")
assert "бета" in names() and names().count("beta") == 0 and s.servers()["hidden"] == []
assert refused(lambda: s.server_hide("нет-такого")) and "Host alpha" in (home / ".ssh/config").read_text()
s.server_remove("beta", "бета")
s.tunnel_save("база", "me@example.invalid", "5433", target="localhost:5432")
tunnel = s.servers()["tunnels"][0]
assert tunnel["command"] == "ssh -N -L 5433:localhost:5432 -- me@example.invalid"
assert refused(lambda: s.tunnel_save("плохой", "me@example.invalid", "99999", target="a:1"))
assert s.tunnel_parse("ssh -L 8080:db:80 u@h")["port"] == "8080"

key = s.client_add("Ромашка 2000 ₽")
s.hours_log(key, "1.5 созвон")
assert refused(lambda: s.client_remove(key)) and refused(lambda: s.hours_log(key, "без часов"))
work = s.work()
assert work["clients"][0]["open_sum"] == 3000 and work["entries"][0]["spent"] == "1:30"
made = pathlib.Path(s.invoice(key))
assert made.parent == root / "invoices" and "3 000 ₽" in made.read_text(encoding="utf-8")
bill = s.work()["invoices"][0]["id"]
s.invoice_paid(bill)
assert s.work()["invoices"][0]["paid"]
# путь из репозитория не заставит открыть чужой файл
data = json.loads((root / "work.json").read_text())
data["invoices"][0]["file"] = "/etc/passwd"
(root / "work.json").write_text(json.dumps(data))
assert refused(lambda: s.invoice_open(bill))

table = s.processes()
assert table["total"] > 0 and any(g["keep"] for g in table["groups"] if g["name"] == "python3")
assert refused(lambda: s.end_process("sway")) and refused(lambda: s.end_process("нет-такой"))
assert refused(lambda: s.call("adopt", {})) and refused(lambda: s.call("__init__", {}))

desk.add_task(space, "горит 01.01")
desk.update_task(space, desk.tasks(space)[0]["id"], due="2020-01-01")
assert any(a["kind"] == "task" and a["level"] == 2 and a["data"]["space"] == space for a in s.signals(desk.board()))

opened = []
system.projects.find = lambda name: "/bin/" + name
system.projects.in_terminal = lambda *args: opened.append(args)
system.shutil.which = lambda name: "/bin/" + name
(home / "site").mkdir()
s.project_add(str(home / "site"), "site", space)
task = desk.tasks(space)[0]
s.ask("codex", space, task["id"])
assert opened == [(str(home / "site"), "/bin/codex", "--", task["title"])]
assert refused(lambda: s.ask("sh", space, task["id"]))

sticker = desk.add_sticker(space, "молоко")
desk.update_sticker(space, sticker, color=5)
assert desk.stickers(space)[0]["color"] == 1
desk.add_zone(space, "идеи")
zone = desk.zones(space)[0]["id"]
desk.update_zone(space, zone, title="жду", box=[1, 2, 300, 200])
assert desk.zones(space)[0]["box"] == [1, 2, 300, 200]
desk.delete_zone(space, zone)
desk.delete_sticker(space, sticker)
assert desk.zones(space) == [] and desk.stickers(space) == []

notes = home / "Notes"
(notes / "Идеи").mkdir(parents=True)
(notes / "images").mkdir()
(notes / "images/снимок 1.png").write_bytes(b"\x89PNG")
(notes / "Идеи/лодка.md").write_text("про лодку ![x](../images/снимок 1.png)\n", encoding="utf-8")
assert system.import_notes(desk, notes) == 1 and system.import_notes(desk, notes) == 0
note = next(n for n in desk.notes(space) if n["title"] == "Идеи: лодка")
link = note["text"].split("](")[1].split(")")[0]
assert (root / "spaces" / space / "notes" / link).is_file() and (notes / "Идеи/лодка.md").exists()
print("desk system: ok")


# значки в панели: замены в своём файле, файл ставится только после проверки
s = system.System(root)
assert s.tray_icons()["included"] is False and s._bar_read() == {}
refused_cases = [lambda: s.tray_icon_set("Happ", ""), lambda: s.tray_icon_set("Happ", "/нет/такого.png"),
                 lambda: s.tray_icon_set("Happ", "не имя!"), lambda: s.tray_icon_set("../x", "ok")]
assert all(refused(case) for case in refused_cases)
picture = home / "a.png"
picture.write_bytes(b"x")
s.tray_icon_set("Happ", str(picture))
s.tray_icon_set("telegram", "telegram-panel")
assert s._bar_read() == {"Happ": str(picture), "telegram": "telegram-panel"}
written = (home / ".config/waybar/chernila-tray.jsonc").read_text()
assert json.loads(written.split("\n", 1)[1])["tray"]["icons"]["Happ"] == str(picture)
s.tray_icon_reset("Happ")
s.tray_icon_reset("нет")
assert s._bar_read() == {"telegram": "telegram-panel"}
print("tray icons: ok")


# теги в серверах, туннелях, проектах, клиентах: свои и общее переименование
s = system.System(root)
s.server_save("стенд", "deploy@stage.example.invalid", tags="#сайт #стенд")
import servers as _servers  # noqa: E402
import tunnels as _tunnels  # noqa: E402
import projects as _projects  # noqa: E402
assert [x["tags"] for x in _servers.load() if x["name"] == "стенд"] == [["сайт", "стенд"]]
s.server_save("стенд", "deploy@stage.example.invalid", note="новое", old="deploy@stage.example.invalid")  # теги не заданы — прежние
assert [x["tags"] for x in _servers.load() if x["name"] == "стенд"] == [["сайт", "стенд"]]
s.tunnel_save("база тегов", "deploy@stage.example.invalid", "5434", "L", "localhost:5432", tags="сайт")
assert [t["tags"] for t in _tunnels.load() if t["name"] == "база тегов"] == [["сайт"]]
s.project_tags(str(home), "#сайт личное")  # папка home уже добавлена выше
assert [p["tags"] for p in _projects.load() if p["path"] == str(home)] == [["сайт", "личное"]]
s.client_add("Лютик 100 ₽ #сайт")
n = s.tag_rename_system("сайт", "проект")
assert n >= 4, n
assert [x["tags"] for x in _servers.load() if x["name"] == "стенд"] == [["проект", "стенд"]]
assert [t["tags"] for t in _tunnels.load() if t["name"] == "база тегов"] == [["проект"]]
assert [p["tags"] for p in _projects.load() if p["path"] == str(home)] == [["проект", "личное"]]
assert [c["tag"] for c in s.work()["clients"] if c["name"] == "Лютик"] == ["проект"]
assert refused(lambda: s.tag_rename_system("а б", "в"))
print("tags: ok")
