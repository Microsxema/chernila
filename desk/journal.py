"""Журнал стола: файл ~/.local/state/chernila/desk.log с вращением (3 файла по 1 МБ).

Обычно пишет главное (запуск, ошибки, медленные запросы); в режиме отладки — каждый запрос
интерфейса, системные команды, записи на диск и сообщения самого интерфейса."""
import json
import logging
import logging.handlers
import os
import pathlib
import re
import sys
import threading

LOG = logging.getLogger("desk")
LOG.addHandler(logging.NullHandler())   # пока журнал не настроен (тесты), в stderr ничего не просачивается
LOG.propagate = False
LOG.setLevel(logging.INFO)

LEVELS = {"debug": logging.DEBUG, "info": logging.INFO, "warn": logging.WARNING, "warning": logging.WARNING,
          "error": logging.ERROR}
ORDER = {"DEBUG": 0, "INFO": 1, "WARNING": 2, "ERROR": 3, "CRITICAL": 3}
LINE = re.compile(r"^\d{4}-\d{2}-\d{2} [\d:.]+ (\w+)\s")
SECRET = re.compile(r"token|pass|secret", re.I)
_handler = None


def path():
    base = os.environ.get("XDG_STATE_HOME") or pathlib.Path.home() / ".local" / "state"
    return pathlib.Path(base) / "chernila" / "desk.log"


def setup(debug=False):
    """Открывает файл журнала; повторный вызов только переключает подробность."""
    global _handler
    if _handler is None:
        try:
            path().parent.mkdir(parents=True, exist_ok=True)
            _handler = logging.handlers.RotatingFileHandler(path(), maxBytes=1_000_000, backupCount=2, encoding="utf-8")
            _handler.setFormatter(logging.Formatter("%(asctime)s.%(msecs)03d %(levelname)-7s [%(threadName)s] %(message)s",
                                                    "%Y-%m-%d %H:%M:%S"))
            LOG.addHandler(_handler)
        except OSError as error:
            print(f"журнал недоступен: {error}", file=sys.stderr)
            _handler = False
        # необработанные ошибки (в том числе в потоках) попадают в журнал, а не пропадают в stderr
        sys.excepthook = lambda kind, error, trace: LOG.critical("необработанная ошибка", exc_info=(kind, error, trace))
        threading.excepthook = lambda args: LOG.critical("необработанная ошибка в потоке %s", getattr(args.thread, "name", "?"),
                                                         exc_info=(args.exc_type, args.exc_value, args.exc_traceback))
    set_debug(debug or os.environ.get("CHERNILA_DEBUG") == "1")


def set_debug(on):
    LOG.setLevel(logging.DEBUG if on else logging.INFO)
    LOG.info("режим отладки %s", "включён" if on else "выключен")


def debugging():
    return LOG.isEnabledFor(logging.DEBUG)


def write(level, source, text):
    """Запись от интерфейса (JS): уровень debug попадёт в файл только в режиме отладки."""
    LOG.log(LEVELS.get(str(level).lower(), logging.INFO), "[%s] %s", str(source)[:12], str(text)[:2000])


def brief(value, limit=60):
    """Короткая безопасная запись аргументов запроса: длинные тексты и картинки сокращаются, секреты скрыты."""
    def cut(item, key=""):
        if SECRET.search(str(key)):
            return "***"
        if key == "image" and item:
            return f"<картинка, {len(str(item))} зн.>"
        if isinstance(item, str):
            return item if len(item) <= limit else f"{item[:limit]}…(+{len(item) - limit})"
        if isinstance(item, dict):
            return {k: cut(v, k) for k, v in item.items()}
        if isinstance(item, (list, tuple)):
            return [cut(v) for v in item[:6]] + ([f"…(+{len(item) - 6})"] if len(item) > 6 else [])
        return item
    try:
        return json.dumps(cut(value), ensure_ascii=False, default=str)[:400]
    except (TypeError, ValueError):
        return "<не показать>"


def size(value):
    """Примерный размер ответа для журнала."""
    try:
        return f"{len(json.dumps(value, ensure_ascii=False, default=str)) / 1024:.1f} КБ"
    except (TypeError, ValueError):
        return "?"


def _entries():
    """Записи журнала по порядку; строки трассировки прикрепляются к своей записи."""
    found = []
    for file in (path().with_name(path().name + ".2"), path().with_name(path().name + ".1"), path()):
        try:
            text = file.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for line in text.splitlines():
            match = LINE.match(line)
            if match:
                found.append({"level": match.group(1).lower(), "text": line})
            elif found:
                found[-1]["text"] += "\n" + line
    return found


def read(lines=300, level="debug", query=""):
    """Последние записи не ниже уровня и с подстрокой; text — те же записи одним куском."""
    floor = ORDER[{"info": "INFO", "warn": "WARNING", "warning": "WARNING", "error": "ERROR"}.get(str(level).lower(), "DEBUG")]
    needle = str(query).strip().lower()
    everything = _entries()
    shown = [e for e in everything if ORDER.get(e["level"].upper(), 0) >= floor and needle in e["text"].lower()]
    shown = shown[-max(1, min(int(lines), 5000)):]
    try:
        total_size = sum(f.stat().st_size for f in path().parent.glob(path().name + "*"))
    except OSError:
        total_size = 0
    return {"entries": shown, "total": len(everything), "shown": len(shown), "path": str(path()),
            "size": f"{total_size / 1024:.0f} КБ", "text": "\n".join(e["text"] for e in shown)}


def clear():
    for file in path().parent.glob(path().name + "*"):
        try:
            file.write_text("", encoding="utf-8") if file == path() else file.unlink()
        except OSError:
            pass
    LOG.info("журнал очищен")
