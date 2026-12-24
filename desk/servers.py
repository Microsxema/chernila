"""Серверы: адреса, проверка доступа, вход, список из ~/.ssh/config."""
import json
import os
import pathlib
import re
import shlex
import shutil
import subprocess
import time


STORE = pathlib.Path.home() / ".config/chernila/servers.json"


SERVER = r"(?!-)[\w.@:\[\]-]+"


def destination(server):
    return f"ssh://{server}" if re.search(r":\d+$", server) else server


def address(text):
    """«user@host», «user@host:2222» или «ssh -p 2222 user@host» -> адрес; пусто, если не разобрать."""
    try:
        words = shlex.split(text)
    except ValueError:
        return ""
    if words[:1] == ["ssh"]:
        words = words[1:]
    server, port = "", ""
    words = iter(words)
    for word in words:
        if word.startswith("-p"):
            port = word[2:] or next(words, "")
        elif word in ("-i", "-o", "-J", "-F", "-l", "-L", "-R", "-D"):
            next(words, "")
        elif not word.startswith("-"):
            server = server or word
    if port:
        server = f"{server}:{port}" if port.isdigit() else ""
    return server if re.fullmatch(SERVER, server) else ""


def from_config():
    """Имена Host из ~/.ssh/config, кроме шаблонов."""
    try:
        text = (pathlib.Path.home() / ".ssh/config").read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return []
    names = [name for line in re.findall(r"(?im)^\s*host[\s=]+(.+)$", text) for name in line.split()]
    return [n for n in dict.fromkeys(names) if re.fullmatch(SERVER, n)]


def load():
    try:
        return [{"name": str(s["name"]), "note": str(s["note"]), "server": str(s["server"]),
                 "tags": [str(t) for t in s.get("tags", [])],
                 **({"hidden": True} if s.get("hidden") else {})}
                for s in json.loads(STORE.read_text(encoding="utf-8")) if re.fullmatch(SERVER, str(s["server"]))]
    except FileNotFoundError:
        return []
    except (ValueError, KeyError, TypeError):
        STORE.rename(STORE.with_suffix(".broken"))
        return []


def save(items):
    STORE.parent.mkdir(parents=True, exist_ok=True)
    tmp = STORE.with_suffix(".tmp")
    tmp.touch(mode=0o600)
    tmp.write_text(json.dumps(items, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, STORE)


def connect(server):
    """Терминал с ssh; не закрывается сам, чтобы было видно ошибку."""
    if shutil.which("terminator"):
        subprocess.Popen(["terminator", "-x", "sh", "-c",
                          'ssh -- "$1"; printf "\\nEnter — закрыть "; read _', "sh", destination(server)],
                         start_new_session=True)


def check(server):
    """Пробует войти без пароля и ничего не выполняет. Возвращает (стиль, текст)."""
    started = time.monotonic()
    try:
        done = subprocess.run(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "--",
                               destination(server), "true"], capture_output=True, text=True, timeout=20,
                              stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return "error", "не отвечает"
    except OSError:
        return "error", "ssh не найден"
    if done.returncode == 0:
        return "on", f"доступен · вход по ключу · {(time.monotonic() - started) * 1000:.0f} мс"
    last = (done.stderr.strip().splitlines() or ["ошибка"])[-1]
    if "Permission denied" in last:
        return "wait", "сервер отвечает, нужен пароль или другой ключ"
    if "Host key verification failed" in done.stderr:
        return "wait", "ключ сервера не подтверждён: нажми «подключиться»"
    return "error", last
