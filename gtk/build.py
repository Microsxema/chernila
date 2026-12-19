#!/usr/bin/env python3
"""Делает GTK-тему chernila-ink из Matcha-dark-sea: бирюзовый -> оранжевый, серо-зелёные -> чернильные."""
import colorsys
import functools
import pathlib
import re
import shutil

import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf, GLib  # noqa: E402

SOURCE = pathlib.Path("/usr/share/themes/Matcha-dark-sea")
TARGET = pathlib.Path.home() / ".themes/chernila-ink"
# нейтральные цвета Flexoki от тёмного к светлому
GREYS = ["100f0f", "1c1b1a", "282726", "343331", "403e3c", "575653", "6f6e69", "878580", "b7b5ac", "cecdc3", "fffcf0"]
ACCENT = colorsys.rgb_to_hls(0xda / 255, 0x70 / 255, 0x2c / 255)


def lightness(rgb):
    return colorsys.rgb_to_hls(*(c / 255 for c in rgb))[1]


@functools.lru_cache(maxsize=None)
def paint(r, g, b):
    hue, light, saturation = colorsys.rgb_to_hls(r / 255, g / 255, b / 255)
    if max(r, g, b) == 0 or min(r, g, b) == 255:
        return r, g, b  # тени и белые блики
    teal = 0.38 < hue < 0.56
    if teal and saturation > 0.3 and light > 0.22:
        # та же разница по яркости, что была у оттенков бирюзового (#2eb398 — основной)
        shifted = min(max(ACCENT[1] + light - 0.44, 0.08), 0.92)
        return tuple(round(c * 255) for c in colorsys.hls_to_rgb(ACCENT[0], shifted, ACCENT[2]))
    if 0.38 < hue < 0.62 and saturation < 0.4:
        nearest = min(GREYS, key=lambda x: abs(lightness(bytes.fromhex(x)) - light))
        return tuple(bytes.fromhex(nearest))
    return r, g, b


def recolor_text(text):
    text = re.sub(r"#([0-9a-fA-F]{6})\b", lambda m: "#%02x%02x%02x" % paint(*bytes.fromhex(m[1])), text)
    return re.sub(r"rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)",
                  lambda m: m[0].split("(")[0] + "(%d, %d, %d" % paint(*(int(v) for v in m.groups())), text)


def recolor_png(path):
    image = GdkPixbuf.Pixbuf.new_from_file(str(path))
    if not image.get_has_alpha():
        image = image.add_alpha(False, 0, 0, 0)
    data, stride = bytearray(image.get_pixels()), image.get_rowstride()
    for y in range(image.get_height()):
        for x in range(image.get_width()):
            i = y * stride + x * 4
            data[i:i + 3] = bytes(paint(*data[i:i + 3]))
    GdkPixbuf.Pixbuf.new_from_bytes(GLib.Bytes.new(bytes(data)), image.get_colorspace(), True, 8,
                                    image.get_width(), image.get_height(), stride).savev(str(path), "png", [], [])


def main():
    if not SOURCE.is_dir():
        print("Нет", SOURCE, "— тему GTK пропускаю")
        return
    for part in ("gtk-2.0", "gtk-3.0", "gtk-4.0"):
        if not (SOURCE / part).is_dir():
            continue
        shutil.copytree(SOURCE / part, TARGET / part, dirs_exist_ok=True)
        for path in (TARGET / part).rglob("*"):
            if path.is_file() and (path.suffix in (".css", ".svg", ".rc") or path.name == "gtkrc"):
                path.write_text(recolor_text(path.read_text(encoding="utf-8")), encoding="utf-8")
            elif path.is_file() and path.suffix == ".png" and path.name != "thumbnail.png":
                recolor_png(path)


if __name__ == "__main__":
    main()
