"""Сигналы о срочном и чтение состояния системы (батарея, диск, процессор)."""
import datetime
import pathlib
import shutil
import subprocess
import sys
import tunnels
import workdata

RED, YELLOW = 2, 1   # уровни сигналов


def due_text(due, now):
    when = datetime.datetime.fromisoformat(due)
    return when.strftime("%H:%M" if when.date() == now.date() else "%d.%m %H:%M")


def output(*args):
    try:
        return subprocess.run(args, capture_output=True, text=True, timeout=10).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def read_system():
    """Медленная часть проверок: выполняется в отдельном потоке."""
    state = {"battery": None, "temp": None, "disk": shutil.disk_usage(pathlib.Path.home()).free}
    for bat in pathlib.Path("/sys/class/power_supply").glob("BAT*"):
        try:
            state["battery"] = (int((bat / "capacity").read_text()), (bat / "status").read_text().strip())
        except (OSError, ValueError):
            pass
    for zone in pathlib.Path("/sys/class/thermal").glob("thermal_zone*"):
        try:
            if (zone / "type").read_text().strip() == "x86_pkg_temp":
                state["temp"] = int((zone / "temp").read_text()) // 1000
        except (OSError, ValueError):
            pass
    state["tunnels"] = [(t, *tunnels.status(t)) for t in tunnels.load()]
    state["failed"] = [(scope, line.split()[0]) for scope in ("--system", "--user")
                       for line in output("systemctl", scope, "--failed", "--plain", "--no-legend").splitlines()
                       if line.split() and not line.startswith("chernila-tunnel-")]
    return state


def signals(tasks, state, now):
    """[(уровень, ключ, название, пояснение, вид)] — красные первыми."""
    found = []
    for t in tasks:
        if not t["due"] or t["column"] == "done":
            continue
        minutes = (datetime.datetime.fromisoformat(t["due"]) - now).total_seconds() / 60
        if minutes <= 0:
            found.append((RED, "task:" + t["id"], t["title"], f"срок был в {due_text(t['due'], now)}", ("task", t)))
        elif minutes <= 60:
            found.append((YELLOW, "task:" + t["id"], t["title"], f"через {int(minutes) + 1} мин", ("task", t)))
    battery = state.get("battery")
    if battery and battery[1] == "Discharging" and battery[0] <= 20:
        found.append((RED if battery[0] <= 8 else YELLOW, "battery", f"батарея {battery[0]}%",
                      "зарядка не подключена", ("battery", None)))
    free = state.get("disk")
    if free is not None and free < 15 * 2**30:
        found.append((RED if free < 5 * 2**30 else YELLOW, "disk", "диск почти полон",
                      f"свободно {free / 2**30:.1f} ГБ", ("disk", None)))
    for tunnel, kind, text in state.get("tunnels", []):
        if kind in ("error", "wait"):
            found.append((RED if kind == "error" else YELLOW, "tunnel:" + tunnel["id"],
                          f"туннель «{tunnel['name']}» " + ("отключился" if kind == "error" else "подключается"),
                          text, ("tunnel", tunnel)))
    for scope, unit in state.get("failed", []):
        found.append((RED, "unit:" + unit, f"служба {unit} упала",
                      "системная" if scope == "--system" else "пользовательская", ("unit", (scope, unit))))
    if state.get("temp") and state.get("hot"):
        found.append((RED if state["temp"] >= 95 else YELLOW, "temp", f"процессор {state['temp']}°",
                      "держится дольше минуты", ("temp", None)))
    work = state.get("work") or workdata.empty()
    timer = workdata.running(work)
    if timer:
        spent = workdata.hours(timer, now)
        found.append((YELLOW if spent >= 4 else 0, "timer:" + timer["id"],
                      f"идёт таймер {workdata.clock(spent)} · {workdata.name_of(work, timer['client'])}",
                      "давно не останавливался" if spent >= 4 else (timer["note"] or "работа"), ("timer", timer)))
    for bill in work["invoices"]:
        days = (now.date() - datetime.date.fromisoformat(bill["date"])).days
        if not bill["paid"] and days >= 14:
            found.append((YELLOW, "bill:" + bill["id"], f"{workdata.name_of(work, bill['client'])} не оплатила счёт",
                          f"{workdata.money(bill['sum'], bill['currency'])} · {days} дн. назад", ("bill", bill)))
    return sorted(found, key=lambda s: -s[0])
