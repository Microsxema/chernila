"""Подсчёты и разбор строк — без окон. HOME подменяется до импорта: настоящие данные не трогаются."""
import datetime as dt
import json
import os
import pathlib
import sys
import tempfile
import unittest

HOME = tempfile.mkdtemp()
os.environ["HOME"] = HOME
sys.dont_write_bytecode = True
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "desk"))

import projects  # noqa: E402
import servers  # noqa: E402
import signals  # noqa: E402
import workdata  # noqa: E402

NOW = dt.datetime(2026, 12, 19, 12, 0)


class Work(unittest.TestCase):
    def test_client(self):
        self.assertEqual(workdata.parse_client("Рога и копыта 30$ #рога"),
                         {"name": "Рога и копыта", "rate": 30.0, "currency": "$", "tag": "рога"})
        self.assertEqual(workdata.parse_client("1С")["name"], "1С")
        self.assertEqual([workdata.parse_hours(x)[0] for x in ("1:30 а", "1,5", "45м", "3d модель", "30")],
                         [1.5, 1.5, 0.75, None, None])

    def test_timer_and_invoice(self):
        data = workdata.empty()
        client = workdata.add_client(data, "Ромашка 2000")
        workdata.start(data, client, "правки #сайт", NOW - dt.timedelta(hours=3))
        workdata.start(data, client, "созвон", NOW - dt.timedelta(hours=1))  # первый таймер останавливается
        self.assertEqual(sum(not e["end"] for e in data["entries"]), 1)
        bill = workdata.invoice(data, client, NOW, pathlib.Path(HOME, "bills"))
        self.assertEqual((bill["hours"], bill["sum"]), (2.0, 4000.0))  # идущий таймер не входит
        self.assertIn("Итого: 2 ч — 4 000 ₽", pathlib.Path(bill["file"]).read_text(encoding="utf-8"))
        workdata.save(data)
        self.assertEqual(workdata.load(), data)
        self.assertEqual(workdata.STORE.stat().st_mode & 0o777, 0o600)
        workdata.cancel_invoice(data, bill["id"])
        self.assertFalse(data["invoices"] or any(e["invoice"] for e in data["entries"]))

    def test_signals(self):
        data = workdata.empty()
        client = workdata.add_client(data, "Ромашка 2000")
        workdata.start(data, client, "", NOW - dt.timedelta(hours=5))
        data["invoices"].append({"id": "b", "client": client["id"], "date": "2026-12-01", "sum": 1,
                                 "currency": "₽", "paid": ""})
        keys = [s[1].split(":")[0] for s in signals.signals([], {"work": data}, NOW)]
        self.assertEqual(sorted(keys), ["bill", "timer"])


class Projects(unittest.TestCase):
    def test_tag(self):
        folder = pathlib.Path(HOME, "shop")
        folder.mkdir()
        items = []
        self.assertEqual(projects.add(items, str(folder), "магазин #ромашка"), "")
        self.assertEqual(projects.load()[0]["tags"], ["ромашка"])


class Servers(unittest.TestCase):
    def test_address(self):
        self.assertEqual(servers.address("ssh -p 2222 user@host"), "user@host:2222")
        self.assertEqual(servers.address("-oProxyCommand=evil"), "")  # опция не станет адресом
        self.assertNotIn("Proxy", servers.address("ssh -o ProxyCommand=evil user@host"))


if __name__ == "__main__":
    unittest.main(verbosity=1)
