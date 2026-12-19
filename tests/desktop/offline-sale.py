#!/usr/bin/env python3
"""Bedient die eingebettete Release-Oberfläche auf einer eigenen Xvfb-Anzeige."""
import json
import os
import signal
import sqlite3
import subprocess
import tempfile
import time
from contextlib import closing, contextmanager, suppress
from pathlib import Path

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf

ROOT = Path(__file__).resolve().parents[2]
BINARY = ROOT / "src-tauri/target/release/imbuss-bude"
APP_ID = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["identifier"]
PRODUCTS = {p["productId"]: p for p in json.loads((ROOT / "app/domain/products.json").read_text())}
FOOD = bytes.fromhex("ffebd4")
PLUS = bytes.fromhex("f3f7fc")
ACTIVE = bytes.fromhex("175cd3")
DISABLED = bytes.fromhex("dce7f6")
SUCCESS = bytes.fromhex("e1f7ee")
PENDING = bytes.fromhex("ffebeb")


def xdo(*args):
    return subprocess.check_output(["xdotool", *map(str, args)], timeout=15, text=True).strip()


@contextmanager
def launch(home, limited=False):
    env = dict(os.environ, XDG_DATA_HOME=str(home), XDG_CONFIG_HOME=str(tmp / "config"),
               XDG_CACHE_HOME=str(tmp / "cache"))
    command = ["prlimit", "--fsize=1:1", BINARY] if limited else [BINARY]
    with (tmp / "app.log").open("wb") as log:
        proc = subprocess.Popen(command, env=env, stdout=log, stderr=log, start_new_session=True)
        try:
            yield proc
        finally:
            with suppress(ProcessLookupError):
                os.killpg(proc.pid, signal.SIGKILL)
            proc.wait(timeout=5)


def wait_for(proc, condition, message, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end and proc.poll() is None:
        if condition():
            return
        time.sleep(0.08)
    raise RuntimeError(f"{message} (Exit {proc.poll()})")


def screen():
    path = tmp / "current.png"
    subprocess.run(["scrot", "-oz", path], check=True, timeout=5)
    pixbuf = GdkPixbuf.Pixbuf.new_from_file(str(path))
    assert pixbuf.get_n_channels() == 3
    return pixbuf.get_pixels()


def wait_screen(proc, condition, description):
    wait_for(proc, lambda: condition(screen()), description)


def main_window(proc):
    def find_main():
        result = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "Imbuss-bude.*Demomodus"],
                                capture_output=True, text=True, timeout=5)
        return result.stdout.strip() if result.returncode == 0 else None
    wait_for(proc, find_main, "Hauptfenster fehlt")
    wid = find_main().splitlines()[0]
    xdo("windowsize", "--sync", wid, 1024, 768)
    xdo("windowfocus", wid)
    wait_screen(proc, lambda rgb: rgb.count(ACTIVE) + rgb.count(DISABLED) > 10000,
                "Hauptfenster nicht bereit")


def click(x, y, repeat=1):
    xdo("mousemove", x, y, "click", "--repeat", repeat, "--delay", 35, 1, "mousemove", 500, 20)


def startup_errors():
    for path, limit in [("/sys", False), (tmp / "tiny", True)]:
        with launch(path, limit):
            xdo("search", "--sync", "--onlyvisible", "--name", "Imbuss-bude – Speicherfehler")
    # Den Fehler beheben und im selben Prozess erneut prüfen.
    path = tmp / "retry"
    path.touch()
    with launch(path) as proc:
        wid = xdo("search", "--sync", "--onlyvisible", "--name", "Imbuss-bude – Speicherfehler")
        path.unlink()
        geometry = dict(line.split("=", 1) for line in xdo("getwindowgeometry", "--shell", wid).splitlines())
        click(int(geometry["X"]) + int(geometry["WIDTH"]) - 60,
              int(geometry["Y"]) + int(geometry["HEIGHT"]) - 24)
        main_window(proc)
    print("Startfehler bei schreibgeschütztem Verzeichnis und 1-Byte-Limit sowie Wiederholung geprüft.")


def snapshot(home, items):
    directory = home / APP_ID
    assert directory.stat().st_mode & 0o777 == 0o700
    with closing(sqlite3.connect(f"file:{directory}/demo.sqlite3?mode=ro", uri=True)) as conn:
        sales = conn.execute("SELECT id, request_id, created_at, is_demo_bar_sale, total_cents FROM sales").fetchall()
        assert len(sales) == 1, sales
        sale_id, request_id, created, demo, total = sales[0]
        assert sale_id > 0 and request_id.strip() and created.endswith("Z") and demo == 1
        lines = conn.execute("""SELECT sale_id, line_index, product_id, name, unit_price_cents,
                                quantity, line_total_cents FROM sale_lines ORDER BY line_index""").fetchall()
        expected = []
        for i, (key, quantity) in enumerate(items):
            price = PRODUCTS[key]["unitPriceCents"]
            expected.append((sale_id, i, key, PRODUCTS[key]["name"], price, quantity, price * quantity))
        assert lines == expected, (lines, expected)
        assert total == sum(line[-1] for line in expected)
        assert not conn.execute("PRAGMA foreign_key_check").fetchall()
        return sales, lines


def double_tap():
    home = tmp / "normal"
    items = [("kaesekrainer", 2), ("bosna", 1), ("radler", 1)]
    with launch(home) as proc:
        main_window(proc)
        for i, (x, y) in enumerate([(480, 160), (690, 160), (905, 530), (137, 215)], 1):
            click(x, y)
            wait_screen(proc, lambda rgb: rgb.count(PLUS) > 1400 * i, f"Bestellschritt {i} fehlt")
        click(190, 680, repeat=2)
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000 and rgb.count(PLUS) < 300
                    and rgb.count(DISABLED) > 10000 and rgb.count(ACTIVE) < 1000,
                    "Bestellung nicht sichtbar geleert oder Verkauf nicht bestätigt")
        before = snapshot(home, items)
    with launch(home) as proc:
        main_window(proc)
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Letzter Verkauf fehlt")
        assert snapshot(home, items) == before
        click(190, 680)
        wait_screen(proc, lambda rgb: rgb.count(FOOD) > 20000, "Neue Bestellung nicht freigegeben")
    print("Doppeltipp, Bestellungsleerung und Neustart geprüft. Ein Verkauf über 1.710 Cent.")


def interrupted_sale():
    home = tmp / "crash"
    directory = home / APP_ID
    items = [("bosna", 1)]
    with launch(home) as proc:
        main_window(proc)
        click(690, 160)
        wait_screen(proc, lambda rgb: rgb.count(PLUS) > 1400, "Bosna fehlt")
        with closing(sqlite3.connect(directory / "demo.sqlite3")) as lock:
            lock.execute("BEGIN IMMEDIATE")
            click(190, 680)
            with closing(sqlite3.connect(directory / "checkout.sqlite3")) as journal:
                def pending():
                    return journal.execute("SELECT request FROM checkout").fetchone()
                wait_for(proc, pending, "Kein dauerhaft gesicherter Vorgang", 4)
                request_id = json.loads(pending()[0])["requestId"]
            # Absturz vor COMMIT, solange die Schreibsperre gehalten wird.
            proc.kill()
            proc.wait(timeout=5)

    with launch(home) as proc:
        main_window(proc)
        wait_screen(proc, lambda rgb: rgb.count(PENDING) > 3000, "Offener Vorgang fehlt")
        with closing(sqlite3.connect(directory / "demo.sqlite3")) as lock:
            lock.execute("BEGIN IMMEDIATE")
            click(190, 680)
            wait_screen(proc, lambda rgb: rgb.count(DISABLED) > 10000, "Speichern startet nicht")
            # WebView vor der Antwort anhalten. Nach COMMIT ohne Bestätigung beenden.
            webviews = subprocess.check_output(
                ["pgrep", "-g", str(proc.pid), "-f", "WebKitWebProcess"], text=True
            ).splitlines()
            assert webviews
            for pid in webviews:
                os.kill(int(pid), signal.SIGSTOP)
            lock.rollback()
            wait_for(proc, lambda: lock.execute("SELECT COUNT(*) FROM sales").fetchone()[0],
                     "Fortgesetzter Verkauf fehlt")
    with launch(home) as proc:
        main_window(proc)
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Verlorene Bestätigung fehlt")
        sales, _ = snapshot(home, items)
        assert sales[0][1] == request_id
    print("Abbruch vor und nach COMMIT geprüft. Dieselbe Buchungs-ID und genau eine Bosna.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="imbuss-desktop-") as workdir:
        tmp = Path(workdir)
        try:
            startup_errors()
            double_tap()
            interrupted_sale()
        except Exception:
            print((tmp / "app.log").read_text(errors="replace")[-1400:])
            raise
