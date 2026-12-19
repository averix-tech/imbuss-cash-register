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
gi.require_version("Gtk", "3.0")
from gi.repository import GdkPixbuf, Gtk, Gdk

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
        except Exception:
            with tempfile.NamedTemporaryFile(suffix=".png", prefix="desktop-error-", delete=False) as image:
                subprocess.run(["scrot", "-oz", image.name])
                print("Letzter Bildschirm:", image.name, flush=True)
            raise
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
    wait_screen(proc, lambda rgb: rgb.count(ACTIVE) + rgb.count(DISABLED) > 10000 or rgb.count(bytes.fromhex("122840")) > 36000,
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


def expect_rows(proc, conn, sql, expected):
    def matches():
        return conn.execute(sql).fetchall() == expected
    try:
        wait_for(proc, matches, sql, 6)
    except RuntimeError as err:
        raise AssertionError(f"{sql}: erwartet {expected!r}, gelesen {conn.execute(sql).fetchall()!r}") from err


def button_y(proc, x, low, high, color=ACTIVE):
    # Die Dialoghöhe hängt von Zahlart, Steuersätzen und Bestätigungsstatus ab.
    result = []
    def visible(rgb):
        hits = [y for y in range(low, high)
                if rgb[(1024*y+x)*3:(1024*y+x)*3+3] == color]
        if len(hits) < 24:
            return False
        result.append((hits[0]+hits[-1])//2)
        return len(result) > 1 and result[-1] == result[-2]
    wait_screen(proc, visible, f"Aktiver Knopf bei x={x} fehlt")
    return result[-1]


def tap(x, y):
    click(x, y)
    time.sleep(0.15)


def enter(proc, x, y, value):
    # Nur die isolierte Xvfb-Zwischenablage verwenden. Vor dem Abschicken
    # die gesamte Eingabe aus dem fokussierten Feld zurücklesen.
    clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    actual = None
    for _ in range(4):
        tap(x, y)
        assert xdo("getwindowfocus") in xdo("search", "--onlyvisible", "--name", "Imbuss-bude.*Demomodus").splitlines()
        xdo("key", "ctrl+a")
        xdo("type", "--delay", 75, value)
        clipboard.set_text("...", -1)
        xdo("key", "--delay", 60, "ctrl+a", "ctrl+c")
        for _ in range(12):
            while Gtk.events_pending():
                Gtk.main_iteration_do(False)
            actual = clipboard.wait_for_text()
            if actual == value:
                xdo("key", "End")
                return
            time.sleep(.04)
        assert proc.poll() is None
    raise AssertionError(f"Feld {x},{y}: erwartet {value!r}, gelesen {actual!r}")


def settlement_ready(proc):
    # Die Reservierung kann bereits geschrieben sein, solange die WebView
    # noch die vorherige Schaltfläche „Zahlung vorbereiten“ zeigt.
    def header(rgb):
        ink = bytes.fromhex("122840")
        return sum(rgb[(1024*y+720)*3:(1024*y+720)*3+3] == ink for y in range(90, 300)) > 68
    wait_screen(proc, header, "Gesicherte Zahlung ist noch nicht bedienbar")


def reserve(proc, home, method, amount):
    tap(812, button_y(proc, 905, 520, 740))
    with closing(sqlite3.connect(home / APP_ID / "checkout.sqlite3")) as journal:
        def ready():
            row = journal.execute("SELECT request FROM reservation").fetchone()
            if not row:
                return False
            payments = json.loads(row[0])["payments"]
            assert all(not p["confirmed"] for p in payments), payments
            assert [(p["method"], p["amountCents"]) for p in payments if p["method"] == method] == [(method, amount)], payments
            return True
        wait_for(proc, ready, "Reservierung fehlt", 4)
    settlement_ready(proc)


def confirm_card(proc, home, y):
    tap(294, y)
    with closing(sqlite3.connect(home / APP_ID / "checkout.sqlite3")) as journal:
        expect_rows(proc, journal, "SELECT card_confirmed FROM reservation", [(1,)])


def settle(proc, twice=False):
    settlement_ready(proc)
    y = button_y(proc, 744, 470, 730)
    if twice:
        xdo("mousemove", 719, y-7, "mousedown", 1, "mouseup", 1, "sleep", "0.09",
            "mousemove", 726, y-3, "click", 1, "mousemove", 500, 20)
        time.sleep(.5)
    else:
        tap(679, y)


def cash_payment(proc, home, amount):
    tap(190, 680)
    wait_screen(proc, lambda rgb: rgb.count(FOOD) < 1000, "Zahlungsdialog fehlt")
    tap(160, 452)
    reserve(proc, home, "cash", amount)


def double_tap():
    home = tmp / "normal"
    items = [("kaesekrainer", 2), ("bosna", 1), ("radler", 1)]
    with launch(home) as proc:
        main_window(proc)
        for i, (x, y) in enumerate([(480, 160), (690, 160), (905, 530), (137, 215)], 1):
            click(x, y)
            wait_screen(proc, lambda rgb: rgb.count(PLUS) > 1400 * i, f"Bestellschritt {i} fehlt")
        cash_payment(proc, home, 1710)
        settle(proc, twice=True)
        with closing(sqlite3.connect(home / APP_ID / "demo.sqlite3")) as conn:
            expect_rows(proc, conn, "SELECT total_cents FROM sales", [(1710,)])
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


def parked_split_and_reversal():
    home = tmp / "parked"
    db = home / APP_ID / "demo.sqlite3"

    with launch(home) as proc:
        main_window(proc)
        tap(480, 160)  # Käsekrainer
        tap(285, 215)
        tap(301, 264)  # Extra Käse
        enter(proc, 354, 427, "gut durch")
        tap(690, 651)
        tap(692, 538)  # Cola
        tap(132, 563)
        enter(proc, 325, 255, "Abholung")
        tap(510, 405)
        tap(353, 451)  # 10 %
        tap(682, 704)
        tap(668, 31)
        enter(proc, 325, 343, "Anton")
        tap(753, 346)
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, "SELECT name,note,discount_cents FROM parked_orders", [("Anton", "Abholung", 84)])
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Erste Bestellung fehlt")
        tap(682, 167)  # Bosna
        tap(661, 32)
        enter(proc, 310, 303, "Berta")
        xdo("key", "Return")
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, "SELECT name FROM parked_orders ORDER BY name", [("Anton",), ("Berta",)])
    with launch(home) as proc, closing(sqlite3.connect(db)) as conn:
        main_window(proc)
        expect_rows(proc, conn, "SELECT name, note, discount_cents FROM parked_orders ORDER BY name", [
            ("Anton", "Abholung", 84), ("Berta", "", 0)])
        tap(664, 32)
        tap(692, button_y(proc, 687, 330, 440, bytes.fromhex("edf4ff")))
        tap(180, 682)
        tap(479, 254)  # Bar + Karte
        enter(proc, 164, 311, "2,56")
        tap(244, 495)  # 10 Euro gegeben
        reserve(proc, home, "card", 256)
        tap(662, 591)  # ohne Kartenbestätigung gesperrt
        assert conn.execute("SELECT COUNT(*) FROM sales").fetchone() == (0,)
        confirm_card(proc, home, 375)
        settle(proc, twice=True)
        expect_rows(proc, conn, "SELECT total_cents FROM sales", [(756,)])
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Geteilte Zahlung fehlt")
        assert conn.execute("SELECT name FROM parked_orders").fetchall() == [("Berta",)]
        note, extras = conn.execute("SELECT note, extras_json FROM sale_lines WHERE line_index=0").fetchone()
        assert note == "gut durch" and json.loads(extras)[0]["priceCents"] == 100
        assert conn.execute("SELECT vat_permille, gross_cents, vat_cents FROM sale_vat ORDER BY vat_permille").fetchall() == [
            (100, 495, 45), (200, 261, 44)]
        tap(830, 32)
        tap(800, 578)
        enter(proc, 394, 495, "Teststorno")
        tap(646, 591)
        wait_for(proc, lambda: conn.execute("SELECT COUNT(*) FROM sales").fetchone() == (2,),
                 "Storno fehlt")
        assert conn.execute("SELECT id, total_cents, reversal_of_sale_id, reversal_reason FROM sales ORDER BY id").fetchall() == [
            (1, 756, None, None), (2, -756, 1, "Teststorno")]
        assert conn.execute("SELECT sale_id, method, amount_cents, change_cents FROM payments ORDER BY id").fetchall() == [
            (1, "cash", 500, 500), (1, "card", 256, 0), (2, "cash", -500, -500), (2, "card", -256, 0)]
        tap(664, 32)
        tap(616, button_y(proc, 536, 365, 510, bytes.fromhex("edf4ff")))
        tap(184, 680)
        tap(326, 265)  # Karte
        reserve(proc, home, "card", 490)
        confirm_card(proc, home, 435)
        settle(proc)
        wait_for(proc, lambda: conn.execute("SELECT COUNT(*) FROM parked_orders").fetchone() == (0,),
                 "Zweite Parkbestellung nicht abgerechnet")
        assert conn.execute("SELECT method, amount_cents, confirmed FROM payments WHERE sale_id=3").fetchall() == [
            ("card", 490, 1)]
        assert not conn.execute("PRAGMA foreign_key_check").fetchall()
    print("Parken, Neustart, Extras, Notizen, Rabatt, USt, geteilte Zahlung, Storno und Karte geprüft.")


def interrupted_payment():
    for method, limited in [("cash", False), ("card", False), ("card", True)]:
        home = tmp / ("failed-journal-" + method + ("-limit" if limited else ""))
        directory = home / APP_ID
        with launch(home) as proc:
            main_window(proc)
            tap(690, 160)
            if method == "card":
                tap(190, 680)
                tap(325, 265)
                reserve(proc, home, method, 490)
                confirm_card(proc, home, 436)
                xdo("key", "Escape")
                wait_screen(proc, lambda rgb: rgb.count(bytes.fromhex("fff1d6")) > 10000,
                            "Warnung zur externen Rückabwicklung fehlt")
                xdo("key", "Escape")
            else:
                cash_payment(proc, home, 490)
            with closing(sqlite3.connect(directory / "checkout.sqlite3")) as lock:
                if limited:
                    subprocess.run(["prlimit", "--pid", str(proc.pid), "--fsize=1:1"], check=True)
                else:
                    lock.execute("BEGIN IMMEDIATE")
                request = lock.execute("SELECT request FROM reservation").fetchone()[0]
                settle(proc)
                if limited:
                    wait_screen(proc, lambda rgb: rgb.count(FOOD) < 300 and rgb.count(ACTIVE) > 16000,
                                "Schreibfehler fehlt")
                else:
                    wait_screen(proc, lambda rgb: rgb.count(ACTIVE) < 2000, "Speicherung startet nicht")
                proc.kill()
                proc.wait(timeout=5)
        with launch(home) as proc, closing(sqlite3.connect(directory / "demo.sqlite3")) as conn:
            main_window(proc)
            with closing(sqlite3.connect(directory / "checkout.sqlite3")) as journal:
                expect_rows(proc, journal, "SELECT request,card_confirmed FROM reservation",
                            [(request, int(method == "card"))])
            expect_rows(proc, conn, "SELECT COUNT(*) FROM sales", [(0,)])
            settle(proc)
            expect_rows(proc, conn, "SELECT request_id,total_cents FROM sales",
                        [(json.loads(request)["requestId"], 490)])
            expect_rows(proc, conn, "SELECT method,amount_cents FROM payments", [(method, 490)])
    print("Journal-Schreibsperre, Dateigrößenlimit und Prozessabbruch bei Bar und Karte mit einmaliger Wiederaufnahme geprüft.")


def interrupted_sale():
    home = tmp / "crash"
    directory = home / APP_ID
    items = [("bosna", 1)]
    with launch(home) as proc:
        main_window(proc)
        click(690, 160)
        wait_screen(proc, lambda rgb: rgb.count(PLUS) > 1400, "Bosna fehlt")
        cash_payment(proc, home, 490)
        with closing(sqlite3.connect(directory / "demo.sqlite3")) as lock:
            lock.execute("BEGIN IMMEDIATE")
            settle(proc)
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
            interrupted_payment()
            parked_split_and_reversal()
        except Exception:
            print((tmp / "app.log").read_text(errors="replace")[-1400:])
            raise
