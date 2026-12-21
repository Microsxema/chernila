"""Виртуальная мышь для проверок в скрытом sway (протокол wlr-virtual-pointer, без библиотек)."""
import os
import socket
import struct
import time

MANAGER = "zwlr_virtual_pointer_manager_v1"
LEFT = 0x110


class Pointer:
    def __init__(self, width=1920, height=1200):
        self.size = width, height
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"]))
        self._send(1, 1, struct.pack("I", 2))   # wl_display.get_registry -> 2
        self._send(1, 0, struct.pack("I", 3))   # wl_display.sync -> 3
        name, data = None, b""
        while True:
            data += self.sock.recv(65536)
            while len(data) >= 8:
                obj, word = struct.unpack_from("II", data)
                size = word >> 16
                if len(data) < size:
                    break
                body, data = data[8:size], data[size:]
                if obj == 2 and word & 0xffff == 0:
                    number, length = struct.unpack_from("II", body)
                    if body[8:8 + length - 1].decode() == MANAGER:
                        name = number
                if obj == 3:
                    if name is None:
                        raise RuntimeError("sway без виртуальной мыши")
                    text = MANAGER.encode() + b"\0"
                    text += b"\0" * (-len(text) % 4)
                    self._send(2, 0, struct.pack("II", name, len(MANAGER) + 1) + text + struct.pack("II", 1, 4))
                    self._send(4, 0, struct.pack("II", 0, 5))   # create_virtual_pointer -> 5
                    time.sleep(0.3)
                    return

    def _send(self, obj, opcode, body=b""):
        self.sock.sendall(struct.pack("II", obj, (8 + len(body)) << 16 | opcode) + body)

    def _done(self):
        self._send(5, 4)   # frame
        time.sleep(0.08)

    def _now(self):
        return int(time.monotonic() * 1000) & 0xffffffff

    def move(self, x, y):
        self._send(5, 1, struct.pack("IIIII", self._now(), x, y, *self.size))
        self._done()

    def press(self, down):
        self._send(5, 2, struct.pack("III", self._now(), LEFT, int(down)))
        self._done()
