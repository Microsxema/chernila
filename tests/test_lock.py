"""Своя разметка экрана блокировки не должна потерять ничего, что нужно gtklock: иначе не войти."""
import pathlib
import subprocess
import sys
import xml.etree.ElementTree as ET

LAYOUT = pathlib.Path(__file__).resolve().parent.parent / "gtklock/layout.ui"


def parts(text):
    root = ET.fromstring(text)
    ids = {o.get("id"): o.get("class") for o in root.iter("object") if o.get("id")}
    signals = {(o.get("id"), s.get("name"), s.get("handler")) for o in root.iter("object") for s in o.findall("signal")}
    return ids, signals


try:
    built_in = subprocess.run(["gresource", "extract", "/usr/bin/gtklock", "/gtklock/gtklock.ui"],
                              capture_output=True, text=True, check=True).stdout
except (OSError, subprocess.CalledProcessError):
    sys.exit(print("пропуск: нет gtklock"))
ids, signals = parts(built_in)
ours, our_signals = parts(LAYOUT.read_text(encoding="utf-8"))
assert ids == ours, f"разные элементы: {set(ids.items()) ^ set(ours.items())}"
needed = {s for s in signals if s[2] == "window_pw_check"}  # Enter и кнопка
assert needed and needed <= our_signals, f"пропали обработчики: {needed - our_signals}"
print("экран блокировки: ok")
