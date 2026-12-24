"""Проекты: папки, открытие в программах и терминале."""
import glob
import json
import os
import pathlib
import shutil
import subprocess
import workdata


STORE = pathlib.Path.home() / ".config/chernila/projects.json"


def find(name):
    """Где лежит программа: sway может не знать про nvm, Toolbox и ~/.local/bin."""
    home = str(pathlib.Path.home())
    for path in [shutil.which(name), f"{home}/.local/bin/{name}",
                 f"{home}/.local/share/JetBrains/Toolbox/scripts/{name}", f"/opt/jetbrains/{name}/bin/{name}",
                 *sorted(glob.glob(f"{home}/.config/nvm/versions/node/*/bin/{name}"), reverse=True),
                 *sorted(glob.glob(f"{home}/.nvm/versions/node/*/bin/{name}"), reverse=True)]:
        if path and os.access(path, os.X_OK):
            return path
    return None


def environment(program):
    # codex из nvm — скрипт: ему нужен node из той же папки
    return dict(os.environ, PATH=os.path.dirname(program) + os.pathsep + os.environ.get("PATH", ""))


def in_terminal(folder, program=None, *args):
    """Терминал в папке проекта; с программой не закрывается сам, чтобы было видно ошибку."""
    if not shutil.which("terminator"):
        return
    command = ["terminator", f"--working-directory={folder}"]
    if program:
        command += ["-x", "sh", "-c", '"$@"; printf "\\nEnter — закрыть "; read _', "sh", program, *args]
    subprocess.Popen(command, start_new_session=True, env=environment(program) if program else None)


def load():
    try:
        return [{"name": str(p["name"]), "path": str(p["path"]), "tags": [str(t) for t in p.get("tags", [])],
                 **({"space": str(p["space"])} if p.get("space") else {})}
                for p in json.loads(STORE.read_text(encoding="utf-8"))]
    except FileNotFoundError:
        return []
    except (ValueError, KeyError, TypeError):
        STORE.rename(STORE.with_suffix(".broken"))
        return []


def save(items):
    STORE.parent.mkdir(parents=True, exist_ok=True)
    tmp = STORE.with_suffix(".tmp")
    tmp.write_text(json.dumps(items, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, STORE)


def add(items, text, name=""):
    """Добавляет папку. Пустая строка — получилось, иначе причина."""
    path = os.path.abspath(os.path.expanduser(text.strip()))
    if not text.strip() or not os.path.isdir(path):
        return "такой папки нет"
    if any(p["path"] == path for p in items):
        return "эта папка уже есть"
    name, tags = workdata.tags_in(name)
    items.append({"name": name or os.path.basename(path) or path, "path": path, "tags": tags})
    save(items)
    return ""
