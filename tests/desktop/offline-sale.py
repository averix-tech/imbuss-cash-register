#!/usr/bin/env python3
"""Bedient die eingebettete Release-Oberfläche auf einer eigenen Xvfb-Anzeige."""
import argparse
import json
import os
import re
import signal
import sqlite3
import subprocess
import tempfile
import time
import zlib
from contextlib import closing, contextmanager, suppress
from pathlib import Path

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gdk

ROOT = Path(__file__).resolve().parents[2]
# IMBUSS_BINARY erlaubt einen Release-Build aus einem anderen Zielverzeichnis.
BINARY = Path(os.environ.get("IMBUSS_BINARY") or ROOT / "src-tauri/target/release/imbuss")
APP_ID = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["identifier"]
PRODUCTS = {p["productId"]: p for p in json.loads((ROOT / "app/domain/products.json").read_text())}
FOOD = bytes.fromhex("ffebd4")
PLUS = bytes.fromhex("f3f7fc")
ACTIVE = bytes.fromhex("175cd3")
DISABLED = bytes.fromhex("dce7f6")
SUCCESS = bytes.fromhex("e1f7ee")
PENDING = bytes.fromhex("ffebeb")
WARNING = bytes.fromhex("fff1d6")
# Die Uhr oben rechts ändert sich minütlich und zählt nicht als Bedienwirkung.
CLOCK_X, CLOCK_HEIGHT = 900, 64
# Obergrenze für das Erscheinen eines erwarteten Zustands. Es wird nie
# pauschal gewartet, sondern bis zum sichtbaren bzw. gespeicherten Ergebnis.
TIMEOUT = 20
STEP = ["Start"]
SCREENSHOT_DIR = None
APP = []


def step(name):
    """Merkt den aktuellen Testschritt für die Fehlerdiagnose."""
    STEP[0] = name


def xdo(*args):
    return subprocess.check_output(["xdotool", *map(str, args)], timeout=15, text=True).strip()


@contextmanager
def launch(home, limited=False, cwd=None):
    env = dict(os.environ, XDG_DATA_HOME=str(home), XDG_CONFIG_HOME=str(tmp / "config"),
               XDG_CACHE_HOME=str(tmp / "cache"))
    command = ["prlimit", "--fsize=1:1", BINARY] if limited else [BINARY]
    with (tmp / "app.log").open("wb") as log:
        proc = subprocess.Popen(command, env=env, stdout=log, stderr=log, start_new_session=True, cwd=cwd)
        APP.append(proc)
        try:
            yield proc
        except Exception:
            with tempfile.NamedTemporaryFile(suffix=".png", prefix="desktop-error-", delete=False) as image:
                subprocess.run(["scrot", "-oz", image.name], timeout=10)
                print(f"Fehlgeschlagener Schritt: {STEP[0]}", flush=True)
                print("Letzter Bildschirm:", image.name, flush=True)
                for name in ("demo.sqlite3", "checkout.sqlite3"):
                    print(f"{name}:", database_state(home / APP_ID / name), flush=True)
            raise
        finally:
            APP.remove(proc)
            with suppress(ProcessLookupError):
                os.killpg(proc.pid, signal.SIGKILL)
            proc.wait(timeout=5)


def database_state(path):
    """Kurzer, schreibgeschützter Datenstand für die Fehlermeldung."""
    if not path.exists():
        return "fehlt"
    try:
        with closing(sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=1)) as conn:
            tables = [row[0] for row in conn.execute(
                "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")]
            return {table: conn.execute(f'SELECT COUNT(*) FROM "{table}"').fetchone()[0] for table in tables}
    except sqlite3.Error as err:
        return f"nicht lesbar: {err}"


def wait_for(proc, condition, message, timeout=TIMEOUT):
    end = time.monotonic() + timeout
    while time.monotonic() < end and proc.poll() is None:
        if condition():
            return
        time.sleep(0.08)
    raise RuntimeError(f"{message} (Exit {proc.poll()})")


def screen():
    # Direkt aus dem X-Server lesen: deutlich schneller als scrot mit PNG,
    # damit Ruhe- und Wirkungsprüfungen kurze Zustände nicht verpassen.
    while Gtk.events_pending():
        Gtk.main_iteration_do(False)
    pixbuf = Gdk.pixbuf_get_from_window(Gdk.get_default_root_window(), 0, 0, 1024, 768)
    assert pixbuf is not None and pixbuf.get_n_channels() == 3 and pixbuf.get_rowstride() == 1024 * 3
    return pixbuf.get_pixels()


def wait_screen(proc, condition, description):
    wait_for(proc, lambda: condition(screen()), description)


def frame():
    rgb = bytearray(screen())
    blank = bytes((1024 - CLOCK_X) * 3)
    for y in range(CLOCK_HEIGHT):
        rgb[(1024*y+CLOCK_X)*3:(1024*y+1024)*3] = blank
    return bytes(rgb)


def quiet(proc):
    """Wartet, bis drei aufeinanderfolgende Bilder gleich sind (keine laufende
    Darstellung, Übergang oder Antwort mehr), und liefert dieses Bild."""
    state = {"frame": None, "same": 0}
    def stable():
        current = frame()
        state["same"] = state["same"] + 1 if current == state["frame"] else 0
        state["frame"] = current
        return state["same"] >= 2
    wait_for(proc, stable, f"Oberfläche kommt nicht zur Ruhe ({STEP[0]})")
    return state["frame"]


def main_window(proc):
    def find_main():
        result = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "Imbuss.*Demomodus"],
                                capture_output=True, text=True, timeout=5)
        return result.stdout.strip() if result.returncode == 0 else None
    wait_for(proc, find_main, "Hauptfenster fehlt")
    wid = find_main().splitlines()[0]
    xdo("windowsize", "--sync", wid, 1024, 768)
    xdo("windowfocus", wid)
    def welcome(rgb):
        return rgb.count(bytes.fromhex("eef4ff")) > 8500 and rgb.count(WARNING) > 10000
    def ready(rgb):
        # Beim Neustart sind die Kacheln ggf. gesperrt. Die Schaltfläche
        # unten links erscheint erst nach der lokalen Bestandsprüfung.
        checkout = region(rgb, 70, 680)
        return checkout.count(ACTIVE) + checkout.count(DISABLED) > 250 or settlement_header(rgb)
    wait_screen(proc, lambda rgb: ready(rgb) or welcome(rgb), "Hauptfenster nicht bereit")
    if welcome(quiet(proc)):
        click(944, 38)
        wait_screen(proc, lambda rgb: ready(rgb) and not welcome(rgb), "Ersteinrichtung schließt nicht")


def click(x, y, repeat=1):
    xdo("mousemove", x, y, "click", "--repeat", repeat, "--delay", 35, 1, "mousemove", 200, 15)


def startup_errors():
    step("Speicherfehler beim Start")
    for path, limit in [("/sys", False), (tmp / "tiny", True)]:
        with launch(path, limit):
            xdo("search", "--sync", "--onlyvisible", "--name", "Imbuss – Speicherfehler")
    # Den Fehler beheben und im selben Prozess erneut prüfen.
    path = tmp / "retry"
    path.touch()
    with launch(path) as proc:
        wid = xdo("search", "--sync", "--onlyvisible", "--name", "Imbuss – Speicherfehler")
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
        wait_for(proc, matches, sql)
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


def region(rgb, x, y):
    rows = range(max(0, y - 8), min(768, y + 9))
    return b"".join(rgb[(1024*row+max(0, x-20))*3:(1024*row+min(1024, x+21))*3] for row in rows)


def hover_ready(proc, x, y):
    """Prüft, dass unter (x, y) ein aktiver Knopf direkt erreichbar ist.

    Aktive Knöpfe werden beim Überfahren leicht abgedunkelt. Die nach einem
    Verkauf kurz eingeblendete, unsichtbare Tippsperre und deaktivierte oder
    noch nicht dargestellte Knöpfe zeigen diese Rückmeldung nicht."""
    def ready():
        xdo("mousemove", 200, 15)
        away = region(quiet(proc), x, y)
        xdo("mousemove", x, y)
        end = time.monotonic() + .6
        while time.monotonic() < end:
            if region(frame(), x, y) != away:
                return True
            time.sleep(.03)
        return False
    wait_for(proc, ready, f"Knopf bei {x},{y} nicht bedienbar ({STEP[0]})")


def tap(x, y, effect=True, ready=False):
    """Tippt erst auf eine ruhende Oberfläche und wartet danach auf eine
    bleibende sichtbare Wirkung. Kein Tipp wird blind wiederholt."""
    proc = APP[-1]
    if ready:
        hover_ready(proc, x, y)
    before = quiet(proc)
    click(x, y)
    if effect:
        wait_for(proc, lambda: quiet(proc) != before, f"Tipp auf {x},{y} ohne sichtbare Wirkung ({STEP[0]})")


def key(name, effect=True):
    proc = APP[-1]
    before = quiet(proc)
    xdo("key", name)
    if effect:
        wait_for(proc, lambda: frame() != before, f"Taste {name} ohne sichtbare Wirkung ({STEP[0]})")


def field_text(clipboard):
    """Kopiert den Inhalt des fokussierten Felds in die isolierte
    Xvfb-Zwischenablage. Kopieren verändert die Eingabe nicht."""
    sentinel = "\u2063kein-inhalt\u2063"
    clipboard.set_text(sentinel, -1)
    xdo("key", "--delay", 60, "ctrl+a", "ctrl+c")
    end = time.monotonic() + 3
    while time.monotonic() < end:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        text = clipboard.wait_for_text()
        if text != sentinel:
            return text
        time.sleep(.05)
    return None


def enter(proc, x, y, value):
    # Nur die isolierte Xvfb-Zwischenablage verwenden. Vor dem Abschicken
    # die gesamte Eingabe aus dem fokussierten Feld zurücklesen. Unter Last
    # verarbeitet der WebView Tastendrücke deutlich nach xdotool; deshalb bis
    # zum vollständigen Text nachlesen und nur bei falschem Inhalt neu tippen.
    clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    actual = None
    for _ in range(2):
        tap(x, y, effect=False)
        window = xdo("search", "--onlyvisible", "--name", "Imbuss.*Demomodus").splitlines()
        assert xdo("getwindowfocus") in window, "Kassenfenster hat keinen Tastaturfokus"
        xdo("key", "ctrl+a")
        xdo("type", "--delay", 75, value)
        end = time.monotonic() + TIMEOUT
        while time.monotonic() < end and proc.poll() is None:
            quiet(proc)
            actual = field_text(clipboard)
            if actual == value:
                xdo("key", "End")
                return
            if actual is not None and not value.startswith(actual):
                break
        assert proc.poll() is None, "Kasse wurde während der Eingabe beendet"
    raise AssertionError(f"Feld {x},{y}: erwartet {value!r}, gelesen {actual!r} ({STEP[0]})")


def settlement_header(rgb):
    """Kopf des Abschlussdialogs „Vorgang lokal gesichert“ ist sichtbar."""
    ink = bytes.fromhex("122840")
    return sum(rgb[(1024*y+720)*3:(1024*y+720)*3+3] == ink for y in range(66, 300)) > 68


def settlement_ready(proc):
    # Die Reservierung kann bereits geschrieben sein, solange die WebView
    # noch die vorherige Schaltfläche „Zahlung vorbereiten“ zeigt.
    wait_screen(proc, settlement_header, "Gesicherte Zahlung ist noch nicht bedienbar")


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
        wait_for(proc, ready, "Reservierung fehlt")
    settlement_ready(proc)


def confirm_card(proc, home, y):
    # Das Journal wird vor dem Dialogwechsel geschrieben. Die weiße Fläche
    # von „Zahlung klären“ muss beim Überfahren tatsächlich dunkler werden.
    # Änderungen der Schrift oder des Fokus während der Tippsperre genügen nicht.
    settlement_ready(proc)
    row = 590 if y < 400 else 530
    def resolve_ready():
        xdo("mousemove", 200, 15)
        away = region(quiet(proc), 340, row)
        xdo("mousemove", 340, row)
        over = region(quiet(proc), 340, row)
        return away.count(b"\xff\xff\xff") > 150 and over.count(b"\xff\xff\xff") < 5
    wait_for(proc, resolve_ready, "Kartenzahlung noch nicht bedienbar")
    tap(294, y)
    with closing(sqlite3.connect(home / APP_ID / "checkout.sqlite3")) as journal:
        expect_rows(proc, journal, "SELECT card_confirmed FROM reservation", [(1,)])
    # Das Journal ist vor der IPC-Antwort geschrieben. Erst der wieder aktive
    # Buchungsknopf zeigt, dass der Dialog nicht mehr beschäftigt ist und
    # Eingaben wie Escape annimmt.
    button_y(proc, 744, 470, 730)


def settle(proc, twice=False):
    settlement_ready(proc)
    y = button_y(proc, 744, 470, 730)
    if twice:
        hover_ready(proc, 719, y-7)
        xdo("mousemove", 719, y-7, "mousedown", 1, "mouseup", 1, "sleep", "0.09",
            "mousemove", 726, y-3, "click", 1, "mousemove", 200, 15)
        # Statt einer festen Pause auf das tatsächliche Ende des Abschlusses
        # warten: Dialog geschlossen und Oberfläche wieder in Ruhe.
        wait_screen(proc, lambda rgb: not settlement_header(rgb), "Abschlussdialog schließt nach Doppeltipp nicht")
        quiet(proc)
    else:
        tap(679, y, ready=True)


def cash_payment(proc, home, amount):
    tap(190, 680, ready=True)
    wait_screen(proc, lambda rgb: rgb.count(FOOD) < 1000, "Zahlungsdialog fehlt")
    tap(86, 395)
    reserve(proc, home, "cash", amount)


def open_shift(proc, home):
    """Eröffnet über die Oberfläche eine Schicht mit 100 Euro Wechselgeld."""
    tap(186, 680, ready=True)
    # Der Dialog lädt den Schichtstand nach dem Öffnen. Erst wenn die
    # Schnellauswahl als aktiver Knopf auf Überfahren reagiert, ist die
    # Eröffnung bedienbar; vorher würde der Tipp ins Leere gehen und das
    # Nachladen fälschlich als Wirkung zählen.
    hover_ready(proc, 370, 283)
    tap(370, 283)
    # 100 € übernommen: „Schicht eröffnen“ wird erst mit gültigem Betrag aktiv.
    wait_screen(proc, lambda rgb: region(rgb, 756, 280).count(ACTIVE) > 200,
                "Anfangsbestand nicht übernommen")
    tap(756, 280, ready=True)
    with closing(sqlite3.connect(home / APP_ID / "demo.sqlite3")) as conn:
        expect_rows(proc, conn, "SELECT opening_cents FROM shifts WHERE open_slot = 1", [(10000,)])
        expect_rows(proc, conn, "SELECT kind,amount_cents FROM journal_entries", [("shift_open", 10000)])
    button_y(proc, 942, 280, 390)
    tap(962, 50)
    hover_ready(proc, 554, 32)
    xdo("mousemove", 200, 15)


# Systemdruckdialog von GTK (WebKitGTK ruft ihn für window.print() auf).
PRINT_DIALOG = "^(Print|Drucken)$"
PRINT_ROW = bytes.fromhex("3584e4")


def print_only_to_file():
    """Beschränkt GTK in der isolierten Konfiguration auf das Datei-Backend.
    Damit kann der Test keinen echten Drucker erreichen."""
    settings = tmp / "config" / "gtk-3.0" / "settings.ini"
    settings.parent.mkdir(parents=True, exist_ok=True)
    settings.write_text("[Settings]\ngtk-print-backends=file\n")


def print_dialog(proc, y):
    """Tippt auf den Druckknopf des Belegdialogs und wartet auf den Systemdruckdialog.
    Der Knopf ist bereits über button_y als aktiv und ruhend erkannt."""
    quiet(proc)
    click(743, y)
    def found():
        result = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", PRINT_DIALOG],
                                capture_output=True, text=True, timeout=5)
        return result.stdout.split()[0] if result.returncode == 0 and result.stdout.split() else None
    wait_for(proc, found, "Systemdruckdialog erscheint nicht")
    wid = found()
    geometry = {k: int(v) for k, v in (line.split("=", 1) for line in xdo("getwindowgeometry", "--shell", wid).splitlines())}
    quiet(proc)
    return wid, geometry


def print_dialog_closed(proc, wid):
    def gone():
        result = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", PRINT_DIALOG],
                                capture_output=True, text=True, timeout=5)
        return wid not in result.stdout.split()
    wait_for(proc, gone, "Systemdruckdialog schließt nicht")
    # Ohne Fenstermanager bleibt der Fokus nach dem GTK-Dialog teils auf
    # dem Root-Fenster. Escape muss sicher wieder die Kasse erreichen.
    wid = xdo("search", "--onlyvisible", "--name", "Imbuss.*Demomodus").splitlines()[0]
    xdo("windowfocus", "--sync", wid)


def paper_check(proc):
    """Wartet, bis der Belegdialog nach dem Systemdruckdialog die Papierfrage
    zeigt, und liefert die Höhe ihrer Knöpfe. Erst dann gehören „Nicht
    gedruckt“ und „Ausdruck vollständig“ zum sichtbaren Zustand; vorher
    könnte ein Tipp den alten Druckknopf treffen und das Umschalten selbst
    als Wirkung gelten."""
    wait_screen(proc, lambda rgb: rgb[1024*470*3:].count(WARNING) > 3000, "Papierfrage nach dem Druck fehlt")
    quiet(proc)
    return button_y(proc, 743, 490, 748)


def answer_paper(proc, x, y):
    """Beantwortet die Papierfrage und wartet, bis sie verschwunden ist."""
    # Der Belegdialog wird direkt in body gerendert. Seine Schaltflächen
    # haben keinen Hover-Effekt. Die sichtbare Papierfrage ist die Freigabe.
    tap(x, y)
    wait_screen(proc, lambda rgb: rgb[1024*470*3:].count(WARNING) < 1000, "Papierfrage bleibt nach der Antwort")


def print_receipts(proc, home, items, before):
    """Echter Druckpfad: Beleg-Druck abbrechen, Küchenbon in eine temporäre PDF drucken."""
    output = tmp / "druck" / "output.pdf"
    step("Druck: Systemdialog öffnen und abbrechen")
    tap(111, 567, ready=True)
    wid, g = print_dialog(proc, button_y(proc, 743, 490, 748))
    click(g["X"] + g["WIDTH"] - 146, g["Y"] + g["HEIGHT"] - 30)
    print_dialog_closed(proc, wid)
    # GTK meldet den Druckerfolg nicht an die WebView. Den Abbruch bestätigen.
    y = paper_check(proc)
    rgb = quiet(proc)
    assert not any(rgb[i:i+3] == PENDING for i in range(0, len(rgb), 3)), "Druckfehler nach Abbruch angezeigt"
    assert not output.exists()
    answer_paper(proc, 520, y)
    wait_screen(proc, lambda rgb: rgb.count(PENDING) > 4000, "Hinweis auf fehlenden Ausdruck fehlt")
    key("Escape")
    wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000 and rgb.count(ACTIVE) < 1000,
                "Druckfehler noch offen")
    step("Druck: Küchenbon als PDF ausgeben")
    tap(252, 567, ready=True)
    pdf = print_to_pdf(proc, output)
    button_y(proc, 743, 490, 748)
    key("Escape")
    assert snapshot(home, items) == before
    print(f"Systemdruckdialog geprüft: Abbruch ohne Fehler, Küchenbon als PDF ({len(pdf)} Byte, 1 Seite), kein Drucker.")


def print_to_pdf(proc, output):
    """Druckt den geöffneten Beleg über „Print to File“ in `output` und prüft
    eine fertige PDF-Seite mit Text."""
    wid, g = print_dialog(proc, button_y(proc, 743, 490, 748))
    row = (g["X"] + 83, g["Y"] + 86)
    click(*row)
    def selected(rgb):
        # Die gewählte Zeile „Print to File“ wird im Dialog flächig markiert.
        band = range(max(0, row[1] - 12), min(768, row[1] + 12))
        return sum(rgb[(1024*y+x)*3:(1024*y+x)*3+3] == PRINT_ROW
                   for y in band for x in range(g["X"], min(1024, g["X"] + g["WIDTH"]), 4)) > 300
    wait_screen(proc, selected, "Ausgabe in Datei nicht wählbar")
    click(g["X"] + g["WIDTH"] - 56, g["Y"] + g["HEIGHT"] - 30)
    print_dialog_closed(proc, wid)
    wait_for(proc, lambda: output.exists() and output.stat().st_size > 1000, "PDF-Ausgabe fehlt")
    size = -1
    def finished():
        nonlocal size
        current = output.stat().st_size
        done = current == size and output.read_bytes().rstrip().endswith(b"%%EOF")
        size = current
        return done
    wait_for(proc, finished, "PDF-Ausgabe wird nicht fertig")
    pdf = output.read_bytes()
    assert pdf.startswith(b"%PDF-"), pdf[:16]
    pages = len(re.findall(rb"/Type\s*/Page[^s]", pdf))
    assert pages == 1, f"{pages} Seiten statt einer Belegseite"
    def inflate(data):
        try:
            return zlib.decompressobj().decompress(data)
        except zlib.error:
            return b""
    streams = [inflate(m.group(1)) for m in re.finditer(rb"/FlateDecode.*?stream\r?\n(.*?)endstream", pdf, re.S)]
    assert any(re.search(rb"\bT[Jj]\b", stream) for stream in streams), "PDF enthält keinen Text"
    answer_paper(proc, 743, paper_check(proc))
    return pdf


def double_tap():
    home = tmp / "normal"
    items = [("kaesekrainer", 2), ("bosna", 1), ("radler", 1)]
    step("Doppeltipp: Bestellung aufnehmen")
    print_only_to_file()
    (tmp / "druck").mkdir(exist_ok=True)
    with launch(home, cwd=tmp / "druck") as proc:
        main_window(proc)
        open_shift(proc, home)
        for i, (x, y) in enumerate([(480, 160), (690, 160), (905, 530), (137, 215)], 1):
            click(x, y)
            wait_screen(proc, lambda rgb: rgb.count(PLUS) > 1400 * i, f"Bestellschritt {i} fehlt")
        step("Doppeltipp: Barzahlung vorbereiten und buchen")
        cash_payment(proc, home, 1710)
        settle(proc, twice=True)
        with closing(sqlite3.connect(home / APP_ID / "demo.sqlite3")) as conn:
            expect_rows(proc, conn, "SELECT total_cents FROM sales", [(1710,)])
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000 and rgb[:1024*440*3].count(PLUS) < 300
                    and rgb.count(DISABLED) > 10000 and rgb.count(ACTIVE) < 1000,
                    "Bestellung nicht sichtbar geleert oder Verkauf nicht bestätigt")
        before = snapshot(home, items)
        step("Beleg und Küchenbon")
        for x in (111, 252):
            tap(x, 567, ready=True)
            button_y(proc, 743, 490, 748)
            key("Escape")
            # Ein noch ausblendender Dialog enthält ebenfalls die blaue
            # Drucktaste. Erst die Verkaufsmeldung gibt den nächsten Tipp frei.
            wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000 and rgb.count(ACTIVE) < 1000,
                        "Belegvorschau nicht geschlossen")
        assert snapshot(home, items) == before
        print_receipts(proc, home, items, before)
    step("Doppeltipp: Neustart")
    with launch(home) as proc:
        main_window(proc)
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Letzter Verkauf fehlt")
        assert snapshot(home, items) == before
        click(190, 680)
        wait_screen(proc, lambda rgb: rgb.count(FOOD) > 20000, "Neue Bestellung nicht freigegeben")
        step("Kassensturz und CSV")
        tap(415, 32, ready=True)
        tap(710, 280, ready=True)
        enter(proc, 635, 249, "117")
        tap(562, 494)
        tap(870, 570, ready=True)
        with closing(sqlite3.connect(home / APP_ID / "demo.sqlite3")) as conn:
            expect_rows(proc, conn, "SELECT expected_cents, counted_cents, difference_cents FROM shifts",
                        [(11710, 11700, -10)])
            expect_rows(proc, conn, "SELECT kind, amount_cents, cash_cents FROM journal_entries ORDER BY id",
                        [("shift_open", 10000, 0), ("sale", 1710, 1710), ("shift_close", 11700, 0)])
        tap(350, 105)
        tap(878, 202, ready=True)
        def exported():
            files = list((home / APP_ID / "Exporte").glob("tagesbericht-*.csv"))
            return files and "Summe Bargeldbewegung" in files[0].read_text(encoding="utf-8-sig")
        wait_for(proc, exported, "CSV fehlt")
        report = next((home / APP_ID / "Exporte").glob("tagesbericht-*.csv")).read_text(encoding="utf-8-sig")
        assert "Umsatz;;17,10" in report and "Bar;17,10;0,00;17,10" in report
        assert ";100,00;117,10;117,00;-0,10" in report and "Summe Umsatz;;;;;17,10;17,10" in report
    print("Beleg, Küchenbon, Soll 117,10 €, Ist 117 €, Differenz −0,10 € und CSV gegen Journal geprüft.")
    print("Doppeltipp, Bestellungsleerung und Neustart geprüft. Ein Verkauf über 1.710 Cent.")


def dialog_transitions():
    step("940 × 640: Doppeltipps nach Übernehmen und Verwerfen")
    with launch(tmp / "dialoge") as proc:
        main_window(proc)
        open_shift(proc, tmp / "dialoge")
        xdo("windowsize", "--sync", xdo("getwindowfocus"), 940, 640)
        # Fenstergröße allein bestätigt noch kein neu gerendertes Raster.
        wait_screen(proc, lambda rgb: region(rgb, 960, 400).count(b"\x00\x00\x00") > 600,
                    "Kleines Raster noch nicht sichtbar")
        tap(440, 149, ready=True)
        wait_screen(proc, lambda rgb: rgb[:1024*300*3].count(PLUS) > 1400, "Erste Position fehlt")
        def basket():
            # Der komplette Bestellbereich einschließlich Menge, Position und Summe.
            rgb = quiet(proc)
            return b"".join(rgb[3*(1024*y+20):3*(1024*y+350)] for y in range(90, 525))
        expected = basket()

        def double_close(x, y):
            quiet(proc)
            xdo("mousemove", x, y, "mousedown", 1, "mouseup", 1, "sleep", "0.16",
                "mousedown", 1, "mouseup", 1, "mousemove", 200, 15)
            hover_ready(proc, 190, 560)
            xdo("mousemove", 200, 15)
            assert basket() == expected, "Menge oder Betrag hat sich beim Schließen geändert"

        tap(277, 209, ready=True)
        wait_screen(proc, lambda rgb: region(rgb, 655, 578).count(ACTIVE) > 300,
                    "Übernehmen im Positionsdialog nicht sichtbar")
        double_close(655, 592)
        tap(484, 28)
        tap(393, 268, ready=True)  # Sichtbarkeit der zweiten Artikelzeile ändern
        tap(704, 43)
        wait_screen(proc, lambda rgb: region(rgb, 604, 371).count(bytes.fromhex("b42318")) > 100,
                    "Verwerfen im Bestätigungsdialog nicht sichtbar")
        double_close(604, 371)
    print("Zwei Doppeltipps mit 160 ms Abstand, Bestellbereich und Summe unverändert.")


def catalog_limit():
    import resource
    for limit in [1, 4096]:
        step(f"Sortimentsentwurf nach Dateigrenze {limit} Byte")
        home = tmp / f"sortiment-{limit}"
        with launch(home) as proc:
            main_window(proc)
            tap(554, 32, ready=True)
            tap(437, 239)
            original = resource.prlimit(proc.pid, resource.RLIMIT_FSIZE)
            original = resource.prlimit(proc.pid, resource.RLIMIT_FSIZE, (limit, original[1]))
            try:
                click(929, 36)
                # Auch ein fehlender IPC-Rückruf muss in einen bedienbaren
                # Prüf- oder Fehlerzustand wechseln.
                def actionable(rgb):
                    return rgb.count(PENDING) > 4000 or region(rgb, 512, 402).count(ACTIVE) > 50
                wait_screen(proc, actionable, "Speicherung bleibt gesperrt")
            finally:
                resource.prlimit(proc.pid, resource.RLIMIT_FSIZE, original)
            with closing(sqlite3.connect(home / APP_ID / "demo.sqlite3")) as conn:
                query = "SELECT visible FROM catalog_products WHERE name='Bosna'"
                expect_rows(proc, conn, query, [(1,)])
                if screen().count(PENDING) < 4000:
                    tap(501, 399)
                wait_screen(proc, lambda rgb: rgb.count(PENDING) > 4000, "Speicherhinweis fehlt")
                tap(885, 36, ready=True)
                expect_rows(proc, conn, query, [(0,)])
    print("Sortiment bei 1 und 4096 Byte Dateigrenze ohne Neustart erneut gespeichert.")


def catalog_symbols():
    home = tmp / "symbole"
    db = home / APP_ID / "demo.sqlite3"
    query = "SELECT name,button_art FROM catalog_products WHERE product_id='kaesekrainer'"

    def fries(rgb):
        # Rote Pommes-Schachtel auf der ersten Kassentaste.
        return region(rgb, 554, 189).count(bytes.fromhex("f35136")) > 200

    step("Sortiment: manuelles Symbol wählen, speichern und Artikel umbenennen")
    with launch(home) as proc:
        main_window(proc)
        tap(554, 32, ready=True)
        tap(858, 176, ready=True)
        tap(832, 265, ready=True)  # Pommes
        tap(805, 615)  # Übernehmen
        tap(890, 36, ready=True)
        wait_screen(proc, fries, "Gewähltes Symbol fehlt auf der Kassentaste")
        tap(554, 32, ready=True)
        enter(proc, 690, 354, "Bosna Spezial")
        tap(890, 36, ready=True)
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, query, [("Bosna Spezial", "pommes")])

    step("Sortiment: Symbol nach Neustart prüfen und Automatik wiederherstellen")
    with launch(home) as proc:
        main_window(proc)
        wait_screen(proc, fries, "Manuelles Symbol nach Neustart verloren")
        tap(554, 32, ready=True)
        tap(858, 176, ready=True)
        tap(182, 260, ready=True)  # Automatisch
        tap(805, 615)
        tap(890, 36, ready=True)
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, query, [("Bosna Spezial", "auto")])
        wait_screen(proc, lambda rgb: region(rgb, 554, 176).count(bytes.fromhex("cb4321")) > 40,
                    "Automatisches Bosna-Symbol fehlt")
    print("Manuelles Symbol nach Umbenennen und Neustart sowie Rückkehr zur Automatik geprüft.")


def catalog_gallery_double_tap():
    """Doppeltipps beim Schließen der Symbolgalerie dürfen keine Editorfelder
    unter der Galerie verändern (Tippsperre wie in der Kasse)."""
    home = tmp / "symbol-doppeltipp"
    db = home / APP_ID / "demo.sqlite3"

    def table(conn, name, order):
        cursor = conn.execute(f'SELECT * FROM "{name}" ORDER BY {order}')
        columns = [column[0] for column in cursor.description]
        return [dict(zip(columns, row)) for row in cursor.fetchall()]

    def catalog(conn):
        return {"categories": table(conn, "catalog_categories", "position"),
                "products": table(conn, "catalog_products", "position"),
                "extras": table(conn, "catalog_extras", "product_id, position")}

    def gallery_open(rgb):
        # Weiße Galerie mit blauem „Übernehmen“ über dem abgedunkelten Editor.
        return region(rgb, 822, 625).count(ACTIVE) > 300

    def double_close(proc, x, y):
        quiet(proc)
        xdo("mousemove", x, y, "mousedown", 1, "mouseup", 1, "sleep", "0.16",
            "mousedown", 1, "mouseup", 1, "mousemove", 200, 15)
        wait_screen(proc, lambda rgb: not gallery_open(rgb), "Galerie schließt nicht")
        quiet(proc)

    step("Sortiment: Doppeltipp auf Übernehmen und Abbrechen der Symbolgalerie")
    with launch(home) as proc:
        main_window(proc)
        with closing(sqlite3.connect(db)) as conn:
            before = catalog(conn)
            revision = conn.execute("SELECT revision FROM catalog_meta").fetchone()[0]
        krainer = next(row for row in before["products"] if row["product_id"] == "kaesekrainer")
        assert (krainer["vat_permille"], krainer["vat_permille_with_extras"], krainer["button_art"]) == (100, 100, "auto")
        tap(554, 32, ready=True)
        tap(858, 176, ready=True)  # Symbol ändern (Käsekrainer ist gewählt)
        wait_screen(proc, gallery_open, "Symbolgalerie öffnet nicht")
        tap(832, 265, ready=True)  # Pommes
        double_close(proc, 765, 610)  # Übernehmen, zweiter Tipp 160 ms später
        tap(858, 176, ready=True)
        wait_screen(proc, gallery_open, "Symbolgalerie öffnet nicht erneut")
        tap(708, 400, ready=True)  # Cola, wird verworfen
        double_close(proc, 614, 610)  # Abbrechen über dem USt-Satz 4,9 %
        step("Sortiment: Escape nach Klick auf den Galeriekopf")
        tap(858, 176, ready=True)
        wait_screen(proc, gallery_open, "Symbolgalerie öffnet nicht nach Abbrechen")
        tap(708, 510, ready=True)  # Kaffee
        tap(182, 146, effect=False)  # Überschrift
        key("Escape")
        wait_screen(proc, lambda rgb: not gallery_open(rgb), "Escape schließt die Galerie nicht")
        tap(890, 36, ready=True)
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, "SELECT revision FROM catalog_meta", [(revision + 1,)])
            after = catalog(conn)
    expected = dict(before, products=[dict(row, button_art="pommes") if row["product_id"] == "kaesekrainer" else row
                                      for row in before["products"]])
    changed = {table: [(old, new) for old, new in zip(expected[table], after[table]) if old != new]
               for table in expected}
    assert after == expected, f"Sortiment nach Doppeltipps verändert (erwartet, gelesen): {changed}"
    print("Doppeltipps auf Übernehmen und Abbrechen sowie Escape nach Klick auf den Kopf geprüft. "
          "Nur das Pommes-Symbol gespeichert, "
          "USt 10/10 % und alle übrigen Sortimentswerte unverändert.")


def catalog_and_archive():
    home = tmp / "catalog"
    db = home / APP_ID / "demo.sqlite3"
    step("Sortiment: Artikel mit eigener Taste, Extra und USt")
    with launch(home) as proc:
        main_window(proc)
        open_shift(proc, home)
        tap(554, 32, ready=True)
        tap(485, 121)
        enter(proc, 680, 354, "Grillteller")
        enter(proc, 700, 436, "8,90")
        enter(proc, 846, 436, "Grillmix")
        tap(858, 176, ready=True)
        tap(445, 265, ready=True)  # Bosna
        tap(805, 615)
        tap(958, 597, ready=True)  # 20 % mit Extras
        xdo("mousemove", 865, 626, "click", "--repeat", 5, 5)
        tap(926, 555)  # Violett
        tap(945, 673)
        enter(proc, 668, 725, "Mais")
        key("Tab")
        xdo("key", "ctrl+a", "type", "1,10")
        quiet(proc)
        assert field_text(Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)) == "1,10"
        tap(482, 553)  # eine Position nach oben
        tap(437, 239)  # Bosna ausblenden
        tap(945, 33)
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, """SELECT name,unit_price_cents,button_color,button_art,position,
                vat_permille,vat_permille_with_extras FROM catalog_products WHERE button_label='Grillmix'""",
                [("Grillteller", 890, "violet", "bosna", 5, 100, 200)])
            expect_rows(proc, conn, "SELECT visible FROM catalog_products WHERE name='Bosna'", [(0,)])
        step("Sortiment: Sofortverkauf und Parken")
        for park in [False, True]:
            tap(702, 276, ready=True)
            tap(284, 214)
            tap(331, 310)
            tap(703, 630)
            if park:
                tap(677, 33, ready=True)
                enter(proc, 325, 343, "Otto")
                tap(753, 346)
                with closing(sqlite3.connect(db)) as conn:
                    expect_rows(proc, conn, "SELECT name FROM parked_orders", [("Otto",)])
            else:
                cash_payment(proc, home, 1000)
                settle(proc)
                with closing(sqlite3.connect(db)) as conn:
                    expect_rows(proc, conn, "SELECT total_cents FROM sales", [(1000,)])
    step("Sortiment: nach Neustart Preis ändern und archivieren")
    with launch(home) as proc:
        main_window(proc)
        tap(185, 680)
        wait_screen(proc, lambda rgb: rgb.count(bytes.fromhex("ece7ff")) > 10000, "Violette Taste fehlt")
        tap(554, 33)
        tap(335, 490)
        enter(proc, 696, 436, "12,50")
        tap(898, 123)
        tap(945, 33)
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, "SELECT unit_price_cents,archived FROM catalog_products WHERE button_label='Grillmix'",
                        [(1250, 1)])
    step("Sortiment: archivierte Parkposition zum Originalpreis kassieren")
    with launch(home) as proc, closing(sqlite3.connect(db)) as conn:
        main_window(proc)
        tap(185, 680)
        tap(663, 36, ready=True)
        tap(616, button_y(proc, 536, 365, 510, bytes.fromhex("edf4ff")))
        cash_payment(proc, home, 1000)
        settle(proc)
        expect_rows(proc, conn, "SELECT sale_id,method,amount_cents FROM payments ORDER BY id",
                    [(1, "cash", 1000), (2, "cash", 1000)])
        expect_rows(proc, conn, "SELECT name,unit_price_cents,vat_permille,line_total_cents FROM sale_lines",
                    [("Grillteller", 890, 200, 1000)] * 2)
        for (extras,) in conn.execute("SELECT extras_json FROM sale_lines"):
            extra, = json.loads(extras)
            assert (extra["name"], extra["priceCents"]) == ("Mais", 110)
        assert not conn.execute("SELECT 1 FROM parked_orders").fetchall()
    print("Sortiment, eigene Taste, Sofortverkauf, Archiv und Parkbestellung nach Neustart geprüft.")


def review_phase_two(proc, directory):
    """Ohne Parkreferenz bleibt die Kasse bis zur unabhängigen Prüfung gesperrt."""
    wid = xdo("search", "--sync", "--onlyvisible", "--name", "Imbuss.*Demomodus").splitlines()[0]
    xdo("windowsize", "--sync", wid, 1024, 768)
    xdo("windowfocus", wid)
    wait_screen(proc, lambda rgb: rgb.count(bytes.fromhex("fff4de")) > 10000, "Bestandsprüfung fehlt")
    y = button_y(proc, 874, 530, 755, bytes.fromhex("7fa5e6"))
    if SCREENSHOT_DIR:
        image = SCREENSHOT_DIR / f"imbuss-bestandspruefung-{os.getpid()}.png"
        quiet(proc)
        subprocess.run(["scrot", "-oz", str(image)], check=True, timeout=10)
        print("Bestandsprüfung:", image)
    click(800, y)
    quiet(proc)
    for name in ("demo.sqlite3", "checkout.sqlite3"):
        with closing(sqlite3.connect(directory / name)) as conn:
            expect_rows(proc, conn, "SELECT name FROM sqlite_master WHERE name='register_pair'", [])
    assert not (directory / "register.control").exists()
    tap(137, y - 70)
    tap(800, button_y(proc, 874, 530, 755))
    wait_screen(proc, lambda rgb: rgb.count(PENDING) > 2500, "Offene Zahlung nach Freigabe fehlt")
    with closing(sqlite3.connect(directory / "demo.sqlite3")) as conn:
        expect_rows(proc, conn, "SELECT request_id FROM sales", [("K-2026-1207",)])


def phase_two_payments():
    """Öffnet echte Phase-2-Dateien direkt mit der gebauten Desktop-App."""
    migrations = ROOT / "src-tauri" / "migrations"
    schema = "".join((migrations / name).read_text() for name in ("0001_init.sql", "0002_orders_payments.sql"))
    for method, tendered, park in [("cash", 500, "p2"), ("card", 470, "p2"), ("card", 470, None)]:
        step(f"Phase 2: Zahlung {method} fortsetzen, Parkreferenz {park}")
        home = tmp / f"phase-two-{method}-{park}"
        directory = home / APP_ID
        directory.mkdir(parents=True)
        db = directory / "demo.sqlite3"
        lines = [
            dict(lineId="a1", productId="ayran", name="Ayran", unitPriceCents=250, quantity=1, vatRate=20, extras=[], note=""),
            dict(lineId="k1", productId="kornspitz", name="Kornspitz", unitPriceCents=220, quantity=1, vatRate=10, extras=[], note=""),
        ]
        request = dict(requestId="K-2026-1208", lines=lines, note="", discountCents=0, parkedOrderId=park,
                       payments=[dict(method=method, amountCents=470, tenderedCents=tendered, confirmed=True)])
        with closing(sqlite3.connect(db)) as conn:
            conn.executescript(schema + """
                PRAGMA user_version=2;
                INSERT INTO parked_orders VALUES ('p2','Theke','',0,datetime('now'),datetime('now'));
                INSERT INTO parked_order_lines VALUES ('p2',0,'a1','ayran','Ayran',250,1,'[]','',20);
                INSERT INTO parked_order_lines VALUES ('p2',1,'k1','kornspitz','Kornspitz',220,1,'[]','',10);
            """)
            if not park:
                conn.executescript("""
                    INSERT INTO sales (id, request_id, created_at, is_demo_bar_sale, total_cents, change_cents)
                    VALUES (1,'K-2026-1207','2026-12-18T10:00:00.000Z',1,250,250);
                    INSERT INTO sale_lines VALUES (1,1,0,'a1','ayran','Ayran',250,1,'[]','',20,250,0,250);
                    INSERT INTO payments VALUES (1,1,0,'cash',250,500,1,250);
                    INSERT INTO sale_vat VALUES (1,20,250,208,42);
                """)
        with closing(sqlite3.connect(directory / "checkout.sqlite3")) as journal:
            journal.execute("CREATE TABLE checkout(slot INTEGER PRIMARY KEY CHECK(slot=1), request TEXT NOT NULL)")
            journal.execute("INSERT INTO checkout VALUES(1,?)", [json.dumps(request)])
            journal.commit()
        with launch(home) as proc:
            if park:
                main_window(proc)
            else:
                review_phase_two(proc, directory)
            wait_screen(proc, lambda rgb: rgb.count(PENDING) > 2500, "Offene Altzahlung fehlt")
            tap(180, 680, ready=True)
            wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Altzahlung wurde nicht gebucht")
        with launch(home) as proc, closing(sqlite3.connect(db)) as conn:
            main_window(proc)
            previous = [] if park else [("K-2026-1207", None, 250, 250)]
            expect_rows(proc, conn, "SELECT request_id,parked_order_id,total_cents,change_cents FROM sales ORDER BY id",
                        previous + [(request["requestId"], park, 470, tendered - 470)])
            sale = " WHERE sale_id=(SELECT MAX(id) FROM sales)"
            expect_rows(proc, conn, "SELECT method,amount_cents,confirmed FROM payments" + sale, [(method, 470, 1)])
            expect_rows(proc, conn, "SELECT vat_permille FROM sale_lines" + sale + " ORDER BY line_index", [(100,), (49,)])
            expect_rows(proc, conn, "SELECT id FROM parked_orders", [] if park else [("p2",)])
    print("Phase 2: Bar und Karte mit Parkreferenz sowie offene Karte nach Bestandsprüfung je einmal gebucht.")


def parked_split_and_reversal():
    home = tmp / "parked"
    db = home / APP_ID / "demo.sqlite3"

    step("Parken: erste Bestellung mit Extra, Notiz und Rabatt")
    with launch(home) as proc:
        main_window(proc)
        open_shift(proc, home)
        tap(480, 160)  # Käsekrainer
        tap(285, 215)
        tap(301, 264)  # Extra Käse
        enter(proc, 354, 427, "gut durch")
        tap(690, 651)
        tap(692, 538, ready=True)  # Cola
        tap(132, 505)  # Notiz und Rabatt
        enter(proc, 325, 255, "Abholung")
        tap(510, 405)
        tap(353, 451)  # 10 %
        tap(682, 704)
        step("Parken: Name Anton")
        tap(668, 31, ready=True)
        enter(proc, 325, 343, "Anton")
        tap(753, 346)
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, "SELECT name,note,discount_cents FROM parked_orders", [("Anton", "Abholung", 84)])
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Erste Bestellung fehlt")
        step("Parken: zweite Bestellung Berta")
        tap(682, 167, ready=True)  # Bosna
        tap(661, 32, ready=True)
        enter(proc, 310, 303, "Berta")
        xdo("key", "Return")
        with closing(sqlite3.connect(db)) as conn:
            expect_rows(proc, conn, "SELECT name FROM parked_orders ORDER BY name", [("Anton",), ("Berta",)])
    with launch(home) as proc, closing(sqlite3.connect(db)) as conn:
        step("Parken: Neustart und Wiederaufnahme Anton")
        main_window(proc)
        expect_rows(proc, conn, "SELECT name, note, discount_cents FROM parked_orders ORDER BY name", [
            ("Anton", "Abholung", 84), ("Berta", "", 0)])
        tap(664, 32, ready=True)
        tap(692, button_y(proc, 687, 330, 440, bytes.fromhex("edf4ff")))
        tap(180, 682, ready=True)
        step("Parken: geteilte Zahlung")
        tap(345, 206)  # Bar + Karte
        enter(proc, 164, 250, "2,56")
        tap(188, 432)  # 10 Euro gegeben
        reserve(proc, home, "card", 256)
        before = quiet(proc)
        click(662, 591)  # ohne Kartenbestätigung gesperrt
        # Der gesperrte Knopf darf weder buchen noch den Dialog verändern.
        assert quiet(proc) == before, "Buchungsknopf ohne Kartenbestätigung nicht gesperrt"
        assert conn.execute("SELECT COUNT(*) FROM sales").fetchone() == (0,)
        with closing(sqlite3.connect(home / APP_ID / "checkout.sqlite3")) as journal:
            assert journal.execute("SELECT card_confirmed FROM reservation").fetchall() == [(0,)]
        confirm_card(proc, home, 375)
        settle(proc, twice=True)
        expect_rows(proc, conn, "SELECT total_cents FROM sales", [(756,)])
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Geteilte Zahlung fehlt")
        assert conn.execute("SELECT name FROM parked_orders").fetchall() == [("Berta",)]
        note, extras = conn.execute("SELECT note, extras_json FROM sale_lines WHERE line_index=0").fetchone()
        assert note == "gut durch" and json.loads(extras)[0]["priceCents"] == 100
        assert conn.execute("SELECT vat_permille, gross_cents, vat_cents FROM sale_vat ORDER BY vat_permille").fetchall() == [
            (100, 495, 45), (200, 261, 44)]
        step("Parken: Storno")
        tap(830, 32, ready=True)
        # Den Stornoknopf des einzigen Belegs auch bei mehrzeiligen
        # Hinweisen und USt-Zeilen bis zum unteren Rand einblenden.
        xdo("mousemove", 560, 418, "click", "--repeat", 8, 5)
        def storno_y():
            rgb = quiet(proc)
            edges = [y for y in range(320, 675)
                     if rgb[3*(1024*y+778):3*(1024*y+840)].count(bytes.fromhex("f0b8b4")) > 45]
            return (edges[0]+edges[-1])//2 if len(edges) >= 2 else None
        wait_for(proc, storno_y, "Stornoknopf fehlt")
        tap(800, storno_y(), ready=True)
        enter(proc, 394, 495, "Teststorno")
        tap(646, 591, ready=True)
        wait_for(proc, lambda: conn.execute("SELECT COUNT(*) FROM sales").fetchone() == (2,),
                 "Storno fehlt")
        assert conn.execute("SELECT id, total_cents, reversal_of_sale_id, reversal_reason FROM sales ORDER BY id").fetchall() == [
            (1, 756, None, None), (2, -756, 1, "Teststorno")]
        assert conn.execute("SELECT sale_id, method, amount_cents, change_cents FROM payments ORDER BY id").fetchall() == [
            (1, "cash", 500, 500), (1, "card", 256, 0), (2, "cash", -500, -500), (2, "card", -256, 0)]
        step("Parken: Wiederaufnahme Berta mit Karte")
        tap(664, 32, ready=True)
        tap(616, button_y(proc, 536, 365, 510, bytes.fromhex("edf4ff")))
        tap(184, 680, ready=True)
        tap(217, 206)  # Karte
        reserve(proc, home, "card", 490)
        confirm_card(proc, home, 435)
        with closing(sqlite3.connect(home / APP_ID / "checkout.sqlite3")) as journal:
            request, confirmed = journal.execute("SELECT request,card_confirmed FROM reservation").fetchone()
            payment = json.loads(request)
            assert confirmed and payment["parkedOrderId"] == conn.execute("SELECT id FROM parked_orders").fetchone()[0]
        # launch beendet die App hart, bevor der Verkauf gebucht wird.
    step("Parken: bestätigte Bosna nach Abbruch genau einmal buchen")
    with launch(home) as proc, closing(sqlite3.connect(db)) as conn:
        main_window(proc)
        settlement_ready(proc)
        button_y(proc, 744, 470, 730)
        if SCREENSHOT_DIR:
            quiet(proc)
            image = SCREENSHOT_DIR / f"imbuss-bosna-neustart-{os.getpid()}.png"
            subprocess.run(["scrot", "-oz", str(image)], check=True, timeout=10)
            print("Bestätigte Bosna nach Neustart:", image)
        settle(proc, twice=True)
        expect_rows(proc, conn, "SELECT request_id,parked_order_id,total_cents FROM sales WHERE id>2",
                    [(payment["requestId"], payment["parkedOrderId"], 490)])
        wait_for(proc, lambda: conn.execute("SELECT COUNT(*) FROM parked_orders").fetchone() == (0,),
                 "Zweite Parkbestellung nicht abgerechnet")
        assert conn.execute("SELECT method, amount_cents, confirmed FROM payments WHERE sale_id=3").fetchall() == [
            ("card", 490, 1)]
        assert not conn.execute("PRAGMA foreign_key_check").fetchall()
    print("Parken, Neustart, Extras, Notizen, Rabatt, USt, geteilte Zahlung, Storno und Karte geprüft.")


def sale_record(home):
    """Vollständiger gespeicherter Verkauf mit Positionen, Zahlungsanteilen,
    Steuerbeträgen, Kassenjournal und bestätigter Zuordnung im Zahlungsjournal."""
    directory = home / APP_ID
    record = {}
    with closing(sqlite3.connect(f"file:{directory}/demo.sqlite3?mode=ro", uri=True)) as conn:
        for table in ("sales", "sale_lines", "payments", "sale_vat", "journal_entries"):
            record[table] = conn.execute(f"SELECT * FROM {table} ORDER BY rowid").fetchall()
    with closing(sqlite3.connect(f"file:{directory}/checkout.sqlite3?mode=ro", uri=True)) as journal:
        for table in ("checkout", "confirmed_sale", "reservation"):
            record[table] = journal.execute(f"SELECT * FROM {table}").fetchall()
    return record


def print_crash():
    """Erzwungener Prozessabbruch bei geöffnetem Systemdruckdialog direkt nach
    einem bestätigten Verkauf. Nach dem Neustart: genau derselbe Verkauf und ein
    Nachdruck als PDF ohne weitere Buchung."""
    home = tmp / "druckabbruch"
    output_dir = tmp / "druck-abbruch"
    output_dir.mkdir(exist_ok=True)
    output = output_dir / "output.pdf"
    items = [("bosna", 1), ("cola", 1)]
    print_only_to_file()
    step("Druckabbruch: Verkauf buchen")
    with launch(home, cwd=output_dir) as proc:
        main_window(proc)
        open_shift(proc, home)
        for i, (x, y) in enumerate([(690, 160), (692, 538)], 1):
            click(x, y)
            wait_screen(proc, lambda rgb: rgb.count(PLUS) > 1400 * i, f"Bestellschritt {i} fehlt")
        total = sum(PRODUCTS[k]["unitPriceCents"] * q for k, q in items)
        cash_payment(proc, home, total)
        settle(proc)
        with closing(sqlite3.connect(home / APP_ID / "demo.sqlite3")) as conn:
            expect_rows(proc, conn, "SELECT total_cents FROM sales", [(total,)])
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Verkauf nicht bestätigt")
        snapshot(home, items)
        # Zahlungsjournal ist abgeschlossen: keine Reservierung, Zuordnung bestätigt.
        before = sale_record(home)
        assert not before["reservation"] and len(before["confirmed_sale"]) == 1, before
        with closing(sqlite3.connect(home / APP_ID / "demo.sqlite3")) as conn:
            assert conn.execute("SELECT kind, amount_cents, cash_cents FROM journal_entries ORDER BY id").fetchall() == [
                ("shift_open", 10000, 0), ("sale", total, total)]
        step("Druckabbruch: Systemdruckdialog offen, Prozess hart beenden")
        tap(111, 567, ready=True)
        wid, _ = print_dialog(proc, button_y(proc, 743, 490, 748))
        os.killpg(proc.pid, signal.SIGKILL)
        proc.wait(timeout=5)
        def dialog_gone():
            result = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", PRINT_DIALOG],
                                    capture_output=True, text=True, timeout=5)
            return wid not in result.stdout.split()
        end = time.monotonic() + TIMEOUT
        while not dialog_gone():
            assert time.monotonic() < end, "Druckdialog bleibt nach dem Abbruch sichtbar"
            time.sleep(.08)
        assert not output.exists(), "Abgebrochener Druck hat eine Ausgabe erzeugt"
    assert sale_record(home) == before
    step("Druckabbruch: Neustart mit bestätigtem Verkauf")
    with launch(home, cwd=output_dir) as proc:
        main_window(proc)
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Bestätigter Verkauf nach Neustart fehlt")
        assert sale_record(home) == before
        if SCREENSHOT_DIR:
            quiet(proc)
            image = SCREENSHOT_DIR / f"imbuss-druckabbruch-neustart-{os.getpid()}.png"
            subprocess.run(["scrot", "-oz", str(image)], check=True, timeout=10)
            print("Bildschirmfoto nach Neustart:", image)
        step("Druckabbruch: Nachdruck ohne Buchung")
        tap(111, 451, ready=True)
        pdf = print_to_pdf(proc, output)
        button_y(proc, 743, 490, 748)
        key("Escape")
        assert sale_record(home) == before
    with closing(sqlite3.connect(f"file:{home / APP_ID}/demo.sqlite3?mode=ro", uri=True)) as conn:
        assert conn.execute("SELECT COUNT(*) FROM sales").fetchone() == (1,)
    print(f"Prozessabbruch bei offenem Druckdialog: genau ein Verkauf über {total} Cent mit derselben ID, "
          f"Positionen, Zahlungen, USt und Journal; Nachdruck als PDF ({len(pdf)} Byte) ohne Buchung.")


def interrupted_payment():
    for method, limited in [("cash", False), ("card", False), ("card", True), ("cash", True)]:
        home = tmp / ("failed-journal-" + method + ("-limit" if limited else ""))
        step(f"Journalfehler {method}{' mit Dateigrößenlimit' if limited else ''}")
        directory = home / APP_ID
        with launch(home) as proc:
            main_window(proc)
            open_shift(proc, home)
            tap(690, 160)
            if method == "card":
                tap(190, 680, ready=True)
                tap(217, 206)
                reserve(proc, home, method, 490)
                confirm_card(proc, home, 436)
                key("Escape")
                wait_screen(proc, lambda rgb: rgb.count(WARNING) > 10000,
                            "Warnung zur externen Rückabwicklung fehlt")
                key("Escape")
                wait_screen(proc, lambda rgb: rgb.count(WARNING) < 1000,
                            "Klärungsansicht schließt nicht")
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
                    # Speichererschöpfung während der Finalisierung: weder
                    # Erfolgsmeldung noch gespeicherter Verkauf.
                    rgb = quiet(proc)
                    assert rgb.count(SUCCESS) < 1000, "Falscher Erfolg trotz Schreibfehler sichtbar"
                    with closing(sqlite3.connect(f"file:{directory}/demo.sqlite3?mode=ro", uri=True)) as conn:
                        assert conn.execute("SELECT COUNT(*) FROM sales").fetchone() == (0,)
                else:
                    wait_screen(proc, lambda rgb: rgb.count(ACTIVE) < 2000, "Speicherung startet nicht")
                proc.kill()
                proc.wait(timeout=5)
        with launch(home) as proc, closing(sqlite3.connect(directory / "demo.sqlite3")) as conn:
            step(f"Journalfehler {method}: Neustart und Abgleich")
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
    step("Abbruch vor COMMIT")
    with launch(home) as proc:
        main_window(proc)
        open_shift(proc, home)
        click(690, 160)
        wait_screen(proc, lambda rgb: rgb.count(PLUS) > 1400, "Bosna fehlt")
        cash_payment(proc, home, 490)
        with closing(sqlite3.connect(directory / "demo.sqlite3")) as lock:
            lock.execute("BEGIN IMMEDIATE")
            settle(proc)
            with closing(sqlite3.connect(directory / "checkout.sqlite3")) as journal:
                def pending():
                    return journal.execute("SELECT request FROM checkout").fetchone()
                wait_for(proc, pending, "Kein dauerhaft gesicherter Vorgang")
                request_id = json.loads(pending()[0])["requestId"]
            # Absturz vor COMMIT, solange die Schreibsperre gehalten wird.
            proc.kill()
            proc.wait(timeout=5)

    step("Abbruch nach COMMIT ohne Bestätigung")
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
    step("Abbruch: Bestätigung nach Neustart")
    with launch(home) as proc:
        main_window(proc)
        wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Verlorene Bestätigung fehlt")
        sales, _ = snapshot(home, items)
        assert sales[0][1] == request_id
    print("Abbruch vor und nach COMMIT geprüft. Dieselbe Buchungs-ID und genau eine Bosna.")


def capture_reservation():
    """W06: Dieselbe unbestätigte Reservierung in einem zweiten Prozess prüfen."""
    SCREENSHOT_DIR.mkdir(parents=True, exist_ok=True)
    for width, height in [(940, 640), (1024, 768)]:
        home = tmp / f"reservation-{width}"
        step(f"W06: geteilte Zahlung vor Neustart {width}")
        with launch(home) as proc:
            main_window(proc)
            open_shift(proc, home)
            tap(682, 167)
            tap(692, 538)
            tap(180, 682)
            tap(345, 206)
            enter(proc, 164, 250, "2,80")
            tap(100, 432)
            reserve(proc, home, "card", 280)
        step(f"W06: Neustart {width}")
        with launch(home) as proc:
            main_window(proc)
            settlement_ready(proc)
            with closing(sqlite3.connect(home / APP_ID / "checkout.sqlite3")) as journal:
                request, confirmed = journal.execute("SELECT request,card_confirmed FROM reservation").fetchone()
                assert confirmed == 0
                payments = json.loads(request)["payments"]
                assert {p["method"]: p["amountCents"] for p in payments} == {"card": 280, "cash": 500}
                assert all(p["amountCents"] == p["tenderedCents"] for p in payments)
            wid = xdo("getwindowfocus")
            xdo("windowsize", "--sync", wid, width, height)
            xdo("mousemove", 1, 1)
            quiet(proc)
            path = SCREENSHOT_DIR / f"W06-{width}x{height}.png"
            subprocess.run(["scrot", "-oz", "-a", f"0,0,{width},{height}", str(path)], check=True)
            print(f"W06: {path}")
            if width == 940:
                xdo("mousemove", 460, 420, "click", "5", "mousemove", 1, 1)
                quiet(proc)
                lower = path.with_stem(path.stem + "-unten")
                subprocess.run(["scrot", "-oz", "-a", f"0,0,{width},{height}", str(lower)], check=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="imbuss-desktop-") as workdir:
        tmp = Path(workdir)
        try:
            parser = argparse.ArgumentParser()
            parser.add_argument("--group", choices=["catalog", "payments", "reservation"])
            parser.add_argument("--screenshot-dir", type=Path,
                                help="Bildschirmfotos der Wiederaufnahme ablegen")
            args = parser.parse_args()
            group = args.group
            SCREENSHOT_DIR = args.screenshot_dir
            if group == "reservation":
                if not SCREENSHOT_DIR:
                    parser.error("--group reservation benötigt --screenshot-dir")
                capture_reservation()
            if group in (None, "catalog"):
                dialog_transitions()
                catalog_limit()
                catalog_symbols()
                catalog_gallery_double_tap()
                catalog_and_archive()
            if group in (None, "payments"):
                phase_two_payments()
                startup_errors()
                double_tap()
                interrupted_sale()
                print_crash()
                interrupted_payment()
                parked_split_and_reversal()
        except Exception:
            print(f"Fehlgeschlagener Schritt: {STEP[0]}")
            print((tmp / "app.log").read_text(errors="replace")[-1400:])
            raise
