"""Журнал стола: уровни, сокращение аргументов, чтение с фильтрами, очистка."""
import os
import pathlib
import sys
import tempfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "desk"))
tmp = tempfile.mkdtemp()
os.environ["XDG_STATE_HOME"] = tmp
os.environ.pop("CHERNILA_DEBUG", None)
import journal  # noqa: E402


def check(ok, what):
    if not ok:
        print("журнал: ", what)
        sys.exit(1)


journal.setup(False)
journal.LOG.debug("подробность-скрыта")
journal.LOG.info("событие-видно")
journal.LOG.warning("предупреждение")
text = journal.read()["text"]
check("подробность-скрыта" not in text and "событие-видно" in text, "без отладки подробности не пишутся")
check(journal.path().parent == pathlib.Path(tmp) / "chernila", "файл не там, где ждём")

journal.set_debug(True)
journal.LOG.debug("подробность-видна")
check("подробность-видна" in journal.read()["text"], "в отладке подробности пишутся")
check(journal.debugging(), "debugging() не знает про отладку")

# фильтры
check(all(e["level"] in ("warning", "error", "critical") for e in journal.read(level="warn")["entries"]), "фильтр по уровню")
check(journal.read(query="СОБЫТИЕ")["shown"] == 1, "поиск без учёта регистра")
check(journal.read(lines=2)["shown"] == 2, "число записей")

# трассировка прикрепляется к своей записи
try:
    1 / 0
except ZeroDivisionError:
    journal.LOG.exception("сбой-проба")
entry = journal.read(query="сбой-проба")["entries"][0]
check("ZeroDivisionError" in entry["text"] and entry["level"] == "error", "трассировка не слилась с записью")

# запись от интерфейса
journal.write("error", "ui", "ошибка в js")
journal.write("debug", "ui", "тихая")
check("[ui] ошибка в js" in journal.read(level="error")["text"], "запись интерфейса")

# сокращение аргументов
short = journal.brief({"title": "я" * 300, "image": "A" * 5000, "token": "секрет", "list": list(range(20))})
check("секрет" not in short and "***" in short, "секрет не скрыт")
check("5000 зн." in short and "AAAA" not in short, "картинка не сокращена")
check(len(short) < 400, "аргументы не сокращены")

# вращение и очистка
journal.clear()
rest = journal.read()
check(rest["total"] == 1 and "очищен" in rest["text"], "очистка")
print("журнал: ok")
