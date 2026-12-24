"""Переключатели и ползунки системы: яркость, звук, Bluetooth, «не засыпать»; запуск программ."""
from gi.repository import Gio
import glob
import pathlib
import shutil
import subprocess
import sys

SINK, SOURCE = "@DEFAULT_AUDIO_SINK@", "@DEFAULT_AUDIO_SOURCE@"


def output(*command):
    try:
        return subprocess.run(command, capture_output=True, text=True, timeout=3).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def run(*command):
    try:
        subprocess.Popen(command, stdout=subprocess.DEVNULL, start_new_session=True)
    except OSError as error:
        print(error, file=sys.stderr)


def bluetooth_on():
    return ": no" in output("rfkill", "list", "bluetooth").split("Soft blocked", 1)[-1].split("\n")[0]


def no_sleep_on():
    return '"alt": "on"' in output("inhibit-idle").replace('":"', '": "')


# подпись, «включено ли», команда включения, команда выключения
TOGGLES = [
    ("Wi-Fi", lambda: output("nmcli", "radio", "wifi") == "enabled",
     ["nmcli", "radio", "wifi", "on"], ["nmcli", "radio", "wifi", "off"]),
    ("Bluetooth", bluetooth_on, ["rfkill", "unblock", "bluetooth"], ["rfkill", "block", "bluetooth"]),
    ("Не беспокоить", lambda: "do-not-disturb" in output("makoctl", "mode"),
     ["makoctl", "mode", "-a", "do-not-disturb"], ["makoctl", "mode", "-r", "do-not-disturb"]),
    ("Тёплый свет", lambda: bool(output("pgrep", "-x", "wlsunset")),
     ["/usr/share/sway/scripts/sunset.sh", "toggle"], ["/usr/share/sway/scripts/sunset.sh", "toggle"]),
    ("Авто-яркость", lambda: output("systemctl", "--user", "is-active", "wluma") == "active",
     ["systemctl", "--user", "enable", "--now", "wluma"], ["systemctl", "--user", "disable", "--now", "wluma"]),
    ("Не засыпать", no_sleep_on, ["inhibit-idle", "interactive"], ["inhibit-idle", "off"]),
    ("Микрофон", lambda: (v := output("wpctl", "get-volume", SOURCE)) != "" and "MUTED" not in v,
     ["wpctl", "set-mute", SOURCE, "0"], ["wpctl", "set-mute", SOURCE, "1"]),
]


def volume():
    parts = output("wpctl", "get-volume", SINK).split()
    return round(float(parts[1]) * 100) if len(parts) > 1 else None


def brightness():
    parts = output("brightnessctl", "-m").split(",")
    return int(parts[3].rstrip("%")) if len(parts) > 3 else None


SLIDERS = [("Звук", 0, volume, lambda v: run("wpctl", "set-volume", SINK, f"{v}%")),
           ("Яркость", 5, brightness, lambda v: run("brightnessctl", "-q", "set", f"{v}%"))]


def desktop_app(pattern):
    for folder in (pathlib.Path.home() / ".local/share/applications", pathlib.Path("/usr/share/applications")):
        for path in sorted(glob.glob(str(folder / pattern))):
            app = Gio.DesktopAppInfo.new_from_filename(path)
            if app:
                return lambda app=app: app.launch([], None)
    return None


def program(name):
    return (lambda: run(name)) if shutil.which(name) else None


def launchers():
    board = str(pathlib.Path.home() / ".config/sway/chernila/board.sh")
    found = [("терминал", program("terminator")), ("chrome", program("google-chrome-stable")),
             ("webstorm", desktop_app("jetbrains-webstorm*.desktop")),
             ("goland", desktop_app("jetbrains-goland*.desktop")),
             ("telegram", desktop_app("org.telegram.desktop*.desktop")),
             ("файлы", program("pcmanfm-qt")),
             ("доска", (lambda: run(board)) if shutil.which("rnote") else None)]
    return [(label, start) for label, start in found if start]
