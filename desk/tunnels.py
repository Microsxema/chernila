"""Туннели ssh: разбор команды, запуск и остановка (systemd-run), проверка."""
import json
import os
import pathlib
import re
import shlex
import subprocess


STORE = pathlib.Path.home() / ".config/chernila/tunnels.json"


FIELDS = ("id", "name", "note", "kind", "server", "port", "target")


KINDS = {"L": "-L  порт сервера к себе", "R": "-R  свой порт на сервер", "D": "-D  SOCKS-прокси"}


SSH_OPTIONS = ["-N", "-o", "BatchMode=yes", "-o", "ExitOnForwardFailure=yes",
               "-o", "ServerAliveInterval=30", "-o", "ConnectTimeout=10"]


def problem(t):
    """Почему такой туннель нельзя сохранить; пустая строка — можно."""
    if not t["name"]:
        return "нужно название"
    if not re.fullmatch(r"(?![-])[\w.@:\[\]-]+", t["server"]):
        return "сервер: user@host, user@host:2222 или имя из ~/.ssh/config"
    if not (t["port"].isdigit() and 0 < int(t["port"]) < 65536):
        return "порт: число от 1 до 65535"
    if t["kind"] != "D":
        match = re.fullmatch(r"([\w.-]+|\[[0-9a-fA-F:]+\]):(\d+)", t["target"])
        if not match or not 0 < int(match[2]) < 65536:
            return "куда: host:port, например db.local:5432"
    return ""


def parse(text):
    """Разбирает вставленную команду ssh; None, если это не она."""
    try:
        words = shlex.split(text.replace("↵", " "))
    except ValueError:
        return None
    if words[:1] == ["ssh"]:
        words = words[1:]
    found, server, port, skipped = None, "", "", []
    words = iter(words)
    for word in words:
        if word[:2] in ("-L", "-R", "-D"):
            found = (word[1], word[2:] or next(words, ""))
        elif word[:2] == "-p":
            port = word[2:] or next(words, "")
        elif word[:2] in ("-i", "-o", "-J", "-l", "-F"):
            skipped.append(word[:2])
            if len(word) == 2:
                next(words, "")
        elif not word.startswith("-"):
            server = server or word
    if not found or not server:
        return None
    kind, spec = found
    parts = re.findall(r"\[[^\]]*\]|[^:]+", spec)
    if kind == "D":
        local, target = parts[-1] if parts else "", ""
    elif len(parts) >= 3:  # возможный адрес привязки впереди отбрасываем
        local, target = parts[-3], f"{parts[-2]}:{parts[-1]}"
    else:
        return None
    return dict(kind=kind, server=f"{server}:{port}" if port else server, port=local, target=target,
                skipped=" ".join(skipped))


def forward(t):
    return t["port"] if t["kind"] == "D" else f"{t['port']}:{t['target']}"


def destination(server):
    return f"ssh://{server}" if re.search(r":\d+$", server) else server


def command(t, options=SSH_OPTIONS):
    return ["ssh", *options, f"-{t['kind']}", forward(t), "--", destination(t["server"])]


def describe(t):
    if t["kind"] == "L":
        return f"localhost:{t['port']}  →  {t['target']}  через {t['server']}"
    if t["kind"] == "R":
        return f"{t['server']}:{t['port']}  →  {t['target']}  на этом ноутбуке"
    return f"SOCKS localhost:{t['port']}  через {t['server']}"


def unit(t):
    return f"chernila-tunnel-{t['id']}"


def output(*args):
    try:
        return subprocess.run(args, capture_output=True, text=True, timeout=5).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def listening(port):
    wanted = f":{int(port):04X}"
    for name in ("/proc/net/tcp", "/proc/net/tcp6"):
        try:
            with open(name) as table:
                for line in list(table)[1:]:
                    fields = line.split()
                    if fields[3] == "0A" and fields[1].endswith(wanted):
                        return True
        except OSError:
            pass
    return False


def status(t):
    """('off'|'wait'|'on'|'error', пояснение)."""
    state = output("systemctl", "--user", "is-active", unit(t))
    if state == "active":
        return ("on", "работает") if t["kind"] == "R" or listening(t["port"]) else ("wait", "подключается…")
    if state == "failed":
        log = output("journalctl", "--user", "-u", unit(t), "_COMM=ssh", "-n", "1", "-o", "cat")
        return "error", log or "ssh завершился с ошибкой"
    return ("wait", "подключается…") if state == "activating" else ("off", "выключен")


def start(t):
    """Возвращает текст ошибки или пустую строку."""
    if t["kind"] != "R" and listening(t["port"]):
        return f"порт {t['port']} уже занят"
    output("systemctl", "--user", "reset-failed", unit(t))
    environment = [f"--setenv=SSH_AUTH_SOCK={os.environ['SSH_AUTH_SOCK']}"] if os.environ.get("SSH_AUTH_SOCK") else []
    result = subprocess.run(["systemd-run", "--user", "--quiet", f"--unit={unit(t)}", *environment, *command(t)],
                            capture_output=True, text=True)
    return result.stderr.strip() if result.returncode else ""


def stop(t):
    output("systemctl", "--user", "stop", unit(t))
    output("systemctl", "--user", "reset-failed", unit(t))


def load():
    try:
        items = [{**{key: str(item[key]) for key in FIELDS}, "tags": [str(t) for t in item.get("tags", [])]}
                 for item in json.loads(STORE.read_text(encoding="utf-8"))]
        return [t for t in items if t["kind"] in KINDS and re.fullmatch(r"\w+", t["id"]) and not problem(t)]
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
