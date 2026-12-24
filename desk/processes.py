"""Процессы: список для диспетчера и завершение."""
import os
import signal

PAGE, TICKS = os.sysconf("SC_PAGE_SIZE"), os.sysconf("SC_CLK_TCK")


# без этих программ рабочий стол развалится: кнопки завершения у них нет
KEEP = {"sway", "swaybg", "waybar", "systemd", "(sd-pam)", "dbus-daemon", "dbus-broker", "dbus-broker-lau",
        "pipewire", "pipewire-pulse", "wireplumber", "Xwayland", "python3", "gtklock", "swayidle"}


def processes():
    """{pid: (имя, тики процессора, байты памяти)} для своих процессов."""
    found, me = {}, os.getuid()
    for entry in os.scandir("/proc"):
        if not entry.name.isdigit():
            continue
        try:
            if entry.stat().st_uid != me:
                continue
            with open(f"/proc/{entry.name}/stat") as f:
                head, tail = f.read().rsplit(")", 1)
            with open(f"/proc/{entry.name}/statm") as f:
                memory = f.read().split()
        except OSError:
            continue  # процесс успел завершиться
        fields = tail.split()
        # общие страницы вычитаем, иначе у многопроцессных программ память считается много раз
        found[int(entry.name)] = (head.split("(", 1)[1], int(fields[11]) + int(fields[12]),
                                  (int(memory[1]) - int(memory[2])) * PAGE)
    return found


def summarize(before, now, seconds):
    groups = {}
    for pid, (name, ticks, memory) in now.items():
        g = groups.setdefault(name, {"name": name, "cpu": 0.0, "memory": 0, "pids": []})
        old = before.get(pid)
        if old and old[0] == name and seconds > 0:
            g["cpu"] += max(ticks - old[1], 0) / TICKS / seconds / os.cpu_count() * 100
        g["memory"] += memory
        g["pids"].append(pid)
    return list(groups.values())


def finish(group):
    for pid in group["pids"]:
        try:
            with open(f"/proc/{pid}/comm") as f:
                if f.read().rstrip("\n") != group["name"]:
                    continue  # номер достался другой программе
            os.kill(pid, signal.SIGTERM)
        except OSError:
            pass
