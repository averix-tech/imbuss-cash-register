#!/usr/bin/env python3
"""Simulierter Verkaufstag an der gebauten Release-App auf einer eigenen Xvfb-Anzeige.

Ein zusammenhängender Ablauf auf isolierten Testdaten: Schichteröffnung,
schnelle Artikelfolge, Mengenänderung, Parken und Wiederaufnahme, Barzahlung,
externe Karte, geteilte Zahlung, Korrektur vor dem Kassieren, Storno samt
Kartenabgleich, Belegausgabe mit Druckabbruch und Wiederholung, Kassensturz,
Tagesbericht, geprüfte Sicherung und Neustart.

Alle Sollwerte werden unabhängig von der App aus dem Demokatalog und dem
Ablauf unten berechnet und mit SQLite, CSV-Bericht und Oberfläche verglichen.
Die Bedienhilfen (Ruhe vor jedem Tipp, sichtbare Wirkung, Zwischenablage,
Datei-Druck) stammen aus offline-sale.py.
"""
import argparse
import csv
import importlib.util
import io
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from contextlib import closing
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("offline_sale", HERE / "offline-sale.py")
h = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(h)

APP_ID, PRODUCTS = h.APP_ID, h.PRODUCTS
ACTIVE, PLUS, FOOD, SUCCESS, PENDING = h.ACTIVE, h.PLUS, h.FOOD, h.SUCCESS, h.PENDING
RESUME = bytes.fromhex("edf4ff")
STORNO_EDGE = bytes.fromhex("f0b8b4")
DANGER = bytes.fromhex("b42318")
OK_GREEN = bytes.fromhex("e3f6ea")
ERROR_RED = bytes.fromhex("ffebeb")
OPENING_CENTS = 10000
BACKUP_PASSWORD = "Testtag-Sicherung"

# Kacheln des Demokatalogs bei 1024 × 768.
TILE = {
    "kaesekrainer": (480, 160), "bosna": (690, 160), "duerum": (905, 160),
    "pommes": (690, 270), "leberkaes-semmel": (905, 270),
    "ayran": (480, 430), "cola": (692, 538), "radler": (905, 530),
    "kornspitz": (480, 695),
}

# Der Ablauf des Tages. Aus diesen Angaben entstehen alle Sollwerte.
SALES = [
    {"lines": [("kaesekrainer", 2), ("pommes", 1), ("cola", 1)], "cash": 1570, "card": 0, "tendered": 2000},
    {"lines": [("duerum", 1), ("ayran", 1)], "cash": 0, "card": 900, "tendered": 0},
    {"lines": [("bosna", 1), ("radler", 1)], "cash": 500, "card": 310, "tendered": 500},
    {"lines": [("leberkaes-semmel", 1)], "cash": 390, "card": 0, "tendered": 390},
]
REVERSED_SALE = 2
TIMES = []


def timed(name):
    """Merkt Schritt und Laufzeit je Abschnitt für den Bericht."""
    now = time.monotonic()
    if TIMES:
        TIMES[-1][2] = now
    TIMES.append([name, now, None])
    h.step(name)


def permille(key):
    return round(Decimal(str(PRODUCTS[key]["vatRate"])) * 10)


def contained_vat(gross, rate):
    """Enthaltene USt in Cent, kaufmännisch gerundet, unabhängig von der App."""
    value = Decimal(gross) * rate / (1000 + rate)
    return int(value.copy_abs().quantize(Decimal(1), rounding=ROUND_HALF_UP)) * (1 if gross >= 0 else -1)


def expected_day():
    sales = []
    for index, sale in enumerate(SALES, 1):
        lines = [(key, PRODUCTS[key]["name"], PRODUCTS[key]["unitPriceCents"], qty,
                  PRODUCTS[key]["unitPriceCents"] * qty) for key, qty in sale["lines"]]
        total = sum(line[-1] for line in lines)
        assert total == sale["cash"] + sale["card"], (index, total)
        by_rate = {}
        for key, qty in sale["lines"]:
            by_rate[permille(key)] = by_rate.get(permille(key), 0) + PRODUCTS[key]["unitPriceCents"] * qty
        vat = [(index, rate, gross, contained_vat(gross, rate)) for rate, gross in sorted(by_rate.items())]
        sales.append({**sale, "id": index, "lines": lines, "total": total, "vat": vat})
    original = sales[REVERSED_SALE - 1]
    reversal = {"id": len(SALES) + 1, "total": -original["total"], "cash": -original["cash"],
                "card": -original["card"],
                "vat": [(len(SALES) + 1, rate, -gross, -vat) for _, rate, gross, vat in original["vat"]]}
    revenue = sum(s["total"] for s in sales) + reversal["total"]
    cash = sum(s["cash"] for s in sales) + reversal["cash"]
    card = sum(s["card"] for s in sales) + reversal["card"]
    vat = {}
    for row in [v for s in sales for v in s["vat"]] + reversal["vat"]:
        gross, tax = vat.get(row[1], (0, 0))
        vat[row[1]] = (gross + row[2], tax + row[3])
    return {"sales": sales, "reversal": reversal, "revenue": revenue, "cash": cash, "card": card,
            "vat": vat, "expected_drawer": OPENING_CENTS + cash, "receipts": len(SALES) + 1}


DAY = expected_day()


def euro(cents):
    sign = "-" if cents < 0 else ""
    return f"{sign}{abs(cents) // 100},{abs(cents) % 100:02d}"


def db(home):
    return sqlite3.connect(f"file:{home / APP_ID}/demo.sqlite3?mode=ro", uri=True)


def booked(home):
    """Alle gespeicherten Buchungsdaten für den Vergleich vor und nach Nachdruck und Neustart."""
    with closing(db(home)) as conn:
        return {table: conn.execute(f"SELECT * FROM {table} ORDER BY rowid").fetchall()
                for table in ("sales", "sale_lines", "payments", "sale_vat", "journal_entries", "shifts")}


def lines_visible(count):
    """Bestellbereich zeigt genau `count` Positionen (je Position ein Plusknopf)."""
    return lambda rgb: 1400 * count < rgb[:1024 * 465 * 3].count(PLUS) <= 1400 * (count + 1) + 1400


def rapid_order(proc, keys):
    """Tippt die Artikel ohne Zwischenwarten in schneller Folge (Mittagsansturm)
    und wartet danach auf genau diese Anzahl Positionen."""
    h.hover_ready(proc, *TILE[keys[0]])
    args = []
    for key in keys:
        args += ["mousemove", *TILE[key], "click", 1, "sleep", "0.12"]
    h.xdo(*args, "mousemove", 200, 15)
    h.wait_screen(proc, lines_visible(len(keys)), f"{len(keys)} Positionen nicht sichtbar")


def reserved_lines(home):
    with closing(sqlite3.connect(home / APP_ID / "checkout.sqlite3")) as journal:
        request = json.loads(journal.execute("SELECT request FROM reservation").fetchone()[0])
    return [(line["productId"], line["quantity"]) for line in request["lines"]]


def open_payment(proc):
    h.tap(190, 680, ready=True)
    h.wait_screen(proc, lambda rgb: rgb.count(FOOD) < 1000, "Zahlungsdialog fehlt")


def expect_sales(proc, home, count):
    with closing(db(home)) as conn:
        h.wait_for(proc, lambda: conn.execute("SELECT COUNT(*) FROM sales").fetchone() == (count,),
                   f"{count} Buchungen erwartet")


def check_sale(home, sale):
    with closing(db(home)) as conn:
        lines = conn.execute("SELECT product_id,name,unit_price_cents,quantity,line_total_cents "
                             "FROM sale_lines WHERE sale_id=? ORDER BY line_index", (sale["id"],)).fetchall()
        assert lines == [tuple(line) for line in sale["lines"]], (lines, sale["lines"])
        payments = conn.execute("SELECT method,amount_cents,confirmed FROM payments WHERE sale_id=? "
                                "ORDER BY payment_index", (sale["id"],)).fetchall()
        expected = [(m, a, 1) for m, a in (("cash", sale["cash"]), ("card", sale["card"])) if a]
        assert sorted(payments) == sorted(expected), (payments, expected)
        vat = conn.execute("SELECT sale_id,vat_permille,gross_cents,vat_cents FROM sale_vat WHERE sale_id=? "
                           "ORDER BY vat_permille", (sale["id"],)).fetchall()
        assert vat == sale["vat"], (vat, sale["vat"])
        total, = conn.execute("SELECT total_cents FROM sales WHERE id=?", (sale["id"],)).fetchone()
        assert total == sale["total"]


def print_receipt_with_retry(proc, home, output):
    """Beleg drucken: Systemdruckdialog abbrechen, „Nicht gedruckt“ bestätigen,
    erneut über „Print to File“ drucken und den Ausdruck bestätigen.
    Danach müssen alle Buchungsdaten unverändert sein."""
    before = booked(home)
    h.tap(111, 567, ready=True)
    y = h.button_y(proc, 743, 490, 748)
    wid, g = h.print_dialog(proc, y)
    h.click(g["X"] + g["WIDTH"] - 146, g["Y"] + g["HEIGHT"] - 30)
    h.print_dialog_closed(proc, wid)
    assert not output.exists(), "Abgebrochener Druck hat eine Ausgabe erzeugt"
    # Die Kasse fragt nach dem Papier. Abbruch melden: Hinweis statt Erfolg.
    h.answer_paper(proc, 520, h.paper_check(proc))
    h.wait_screen(proc, lambda rgb: rgb.count(PENDING) > 4000, "Hinweis auf fehlenden Ausdruck fehlt")
    assert booked(home) == before, "Druckabbruch hat Buchungsdaten verändert"
    # „Erneut drucken“ in die Datei, danach „Ausdruck vollständig“.
    pdf = h.print_to_pdf(proc, output)
    h.wait_screen(proc, lambda rgb: rgb.count(PENDING) < 1000, "Druckhinweis bleibt nach Bestätigung")
    h.key("Escape")
    assert booked(home) == before, "Nachdruck hat Buchungsdaten verändert"
    return pdf


def history_search(proc, number):
    h.tap(862, 32, ready=True)
    h.hover_ready(proc, 190, 204)
    h.enter(proc, 208, 144, str(number))
    h.tap(190, 204)
    # Erst der blaue Text „Gefiltert · Beleg-Nr. …“ unter dem Suchfeld
    # bestätigt den Wechsel von der alten Liste zum Suchergebnis.
    def filtered(rgb):
        return sum(rgb[3*(1024*y+123):3*(1024*y+285)].count(bytes.fromhex("164eb2"))
                   for y in range(230, 267)) > 80
    h.wait_screen(proc, filtered, "Belegfilter wurde nicht übernommen")


def storno_and_refund(proc, home):
    original = DAY["sales"][REVERSED_SALE - 1]
    history_search(proc, REVERSED_SALE)

    button = None
    def storno_ready():
        nonlocal button
        rgb = h.quiet(proc)
        edges = [y for y in range(260, 675)
                 if rgb[3*(1024*y+778):3*(1024*y+840)].count(STORNO_EDGE) > 45]
        center = (edges[0] + edges[1]) // 2 if len(edges) == 2 and edges[1] - edges[0] == 43 else None
        stable = center is not None and button == center
        button = center
        return stable
    h.wait_for(proc, storno_ready, "Stornoknopf fehlt")
    h.tap(800, button, ready=True)
    h.enter(proc, 511, 494, "Falsches Gericht")
    h.tap(641, 603, ready=True)
    expect_sales(proc, home, DAY["receipts"])
    with closing(db(home)) as conn:
        rows = conn.execute("SELECT id,total_cents,reversal_of_sale_id,reversal_reason FROM sales "
                            "WHERE reversal_of_sale_id IS NOT NULL").fetchall()
        assert rows == [(DAY["reversal"]["id"], -original["total"], REVERSED_SALE, "Falsches Gericht")], rows
        assert conn.execute("SELECT method,amount_cents,refund_status FROM payments WHERE sale_id=?",
                            (DAY["reversal"]["id"],)).fetchall() == [("card", -original["card"], "open")]
        vat = conn.execute("SELECT sale_id,vat_permille,gross_cents,vat_cents FROM sale_vat WHERE sale_id=? "
                           "ORDER BY vat_permille", (DAY["reversal"]["id"],)).fetchall()
        assert vat == DAY["reversal"]["vat"], vat
    # Kartenabgleich: Erstattung am Terminal ausdrücklich bestätigen.
    h.wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Stornohinweis fehlt")
    history_search(proc, REVERSED_SALE)
    h.xdo("mousemove", 560, 418, "click", "--repeat", 8, 5)
    h.tap(742, 633, ready=True)
    h.tap(297, 403)
    h.tap(645, 481, ready=True)
    with closing(db(home)) as conn:
        h.expect_rows(proc, conn, f"SELECT refund_status FROM payments WHERE sale_id={DAY['reversal']['id']}",
                      [("confirmed",)])
        h.expect_rows(proc, conn, "SELECT kind,amount_cents FROM journal_entries WHERE kind='card_refund'",
                      [("card_refund", -original["card"])])
    # SQLite ist schon vor der Antwort an die Oberfläche aktualisiert.
    # Erst nach der sichtbaren Erstattung ist der Verlauf wieder bedienbar.
    # Stornierte Belege haben 86 % Deckkraft. Beim Compositing schwankt
    # das Grün geringfügig. Rechts vom Text liegt ein durchgehender Streifen.
    def refund_visible(rgb):
        green = 0
        for y in range(430, 640):
            i = 3 * (1024*y + 800)
            red, lime, blue = rgb[i:i+3]
            if 223 <= red <= 233 and 243 <= lime <= 250 and 230 <= blue <= 240:
                green += 1
        return green >= 22
    h.wait_screen(proc, refund_visible, "Bestätigung der Kartenerstattung fehlt im Verlauf")
    h.key("Escape")
    h.wait_screen(proc, lambda rgb: rgb.count(FOOD) > 20000, "Verlauf noch offen")


def close_shift(proc, home, screenshot_dir):
    counted = DAY["expected_drawer"]
    h.tap(420, 32, ready=True)
    h.hover_ready(proc, 755, 276)
    h.tap(755, 276)
    h.enter(proc, 665, 249, euro(counted))
    # „Kasse stimmt“ erscheint erst mit Ist = Soll.
    h.wait_screen(proc, lambda rgb: h.region(rgb, 600, 377).count(OK_GREEN) > 300,
                  "Soll-Ist-Abgleich zeigt keine Übereinstimmung")
    if screenshot_dir:
        image = screenshot_dir / f"imbuss-tagesabschluss-{os.getpid()}.png"
        h.quiet(proc)
        subprocess.run(["scrot", "-oz", str(image)], check=True, timeout=10)
        print("Bildschirmfoto Soll-Ist-Abgleich:", image)
    h.tap(561, 432)
    h.wait_screen(proc, lambda rgb: h.region(rgb, 869, 508).count(DANGER) > 200, "Abschluss bleibt gesperrt")
    h.tap(869, 508, ready=True)
    with closing(db(home)) as conn:
        h.expect_rows(proc, conn, "SELECT opening_cents,expected_cents,counted_cents,difference_cents,open_slot FROM shifts",
                      [(OPENING_CENTS, DAY["expected_drawer"], counted, 0, None)])


def daily_report(proc, home):
    h.tap(350, 108, ready=True)
    h.wait_screen(proc, lambda rgb: h.region(rgb, 895, 201).count(ACTIVE) > 200, "Tagesbericht lädt nicht")
    h.tap(895, 201, ready=True)
    exports = home / APP_ID / "Exporte"

    def exported():
        files = list(exports.glob("tagesbericht-*.csv"))
        return files and "Summe Bargeldbewegung" in files[0].read_text(encoding="utf-8-sig")
    h.wait_for(proc, exported, "CSV-Tagesbericht fehlt")
    text = next(exports.glob("tagesbericht-*.csv")).read_text(encoding="utf-8-sig")
    rows = list(csv.reader(io.StringIO(text), delimiter=";"))

    def row(*prefix):
        found = [r for r in rows if r[:len(prefix)] == list(prefix)]
        assert len(found) == 1, (prefix, found)
        return found[0]
    sales_total = sum(s["total"] for s in DAY["sales"])
    assert row("Verkäufe") == ["Verkäufe", str(len(SALES)), euro(sales_total)]
    assert row("Stornos") == ["Stornos", "1", euro(DAY["reversal"]["total"])]
    assert row("Umsatz") == ["Umsatz", "", euro(DAY["revenue"])]
    assert row("Kartenerstattungen bestätigt") == ["Kartenerstattungen bestätigt", "1", euro(-DAY["reversal"]["card"])]
    card_sales = sum(s["card"] for s in DAY["sales"])
    cash_sales = sum(s["cash"] for s in DAY["sales"])
    assert row("Karte/Bankomat") == ["Karte/Bankomat", euro(card_sales), euro(DAY["reversal"]["card"]), euro(DAY["card"])]
    assert row("Bar") == ["Bar", euro(cash_sales), euro(DAY["reversal"]["cash"]), euro(DAY["cash"])]
    for rate, (gross, vat) in DAY["vat"].items():
        line = row(str(rate // 10))
        assert line[-2:] == [euro(vat), euro(gross)], (rate, line)
        assert line[-3] == euro(gross - vat), (rate, line)
    # Belegtabelle: Referenz;Zeitpunkt;Art;Bezug;Betrag;Bar;Karte;Bartrinkgeld
    receipts = {r[0]: r for r in rows if len(r) == 8 and r[0][:2] in ("V-", "S-")}
    assert len(receipts) == DAY["receipts"], receipts
    for sale in DAY["sales"]:
        r = receipts[f"V-{sale['id']}"]
        assert r[2:] == ["Verkauf", "", euro(sale["total"]), euro(sale["cash"]), euro(sale["card"]), "0,00"], r
    reversal = DAY["reversal"]
    r = receipts[f"S-{reversal['id']}"]
    assert r[2:] == ["Storno", f"V-{REVERSED_SALE}", euro(reversal["total"]), euro(reversal["cash"]),
                     euro(reversal["card"]), "0,00"], r
    # Journal: Journal-Nr.;Zeitpunkt;Vorgang;Referenz;Schicht;Betrag;Bargeld;davon Trinkgeld
    journal = [(r[2], r[3], r[5], r[6]) for r in rows if len(r) == 8 and r[0].startswith("J-")]
    assert journal == [("Schicht eröffnet", "SCH-1", euro(OPENING_CENTS), "0,00")] + [
        ("Verkauf", f"V-{s['id']}", euro(s["total"]), euro(s["cash"])) for s in DAY["sales"]] + [
        ("Storno", f"S-{reversal['id']}", euro(reversal["total"]), euro(reversal["cash"])),
        ("Kartenerstattung bestätigt", f"S-{reversal['id']}", euro(reversal["card"]), "0,00"),
        ("Schicht abgeschlossen", "SCH-1", euro(DAY["expected_drawer"]), "0,00")], journal
    # Abschnitt der am Terminal bestätigten Erstattungen: Referenz;Zeitpunkt;Erstattet
    refunds = [r for r in rows if len(r) == 3 and r[0] == f"S-{reversal['id']}"]
    assert len(refunds) == 1 and refunds[0][2] == euro(-reversal["card"]), refunds
    shift = row("SCH-1")
    assert shift[3:7] == [euro(OPENING_CENTS), euro(DAY["expected_drawer"]), euro(DAY["expected_drawer"]), "0,00"], shift
    assert row("Summe Umsatz")[-2:] == [euro(DAY["revenue"]), euro(DAY["cash"])]
    assert row("Bargeldänderung") == ["Bargeldänderung", euro(DAY["cash"])]
    return text


def create_backup_button(proc):
    """Erst nach Passwortprüfung und Scrollende genau einen Tipp senden."""
    # Am linken Rand der Taste ist der Hintergrund nicht vom Text verdeckt.
    # Vor dem ersten Absenden ist die Taste auch bei ungleichen Passwörtern
    # blau. Daher zusätzlich die rote Feldmeldung und die ganze Höhe prüfen.
    x = 105

    def bounds(rgb):
        left = b"".join(rgb[3*(1024*y+50):3*(1024*y+490)] for y in range(360, 680))
        if DANGER in left:
            return None
        rows = [y for y in range(490, 682) if rgb[3*(1024*y+x):3*(1024*y+x+1)] == ACTIVE]
        if len(rows) < 50 or rows[-1] - rows[0] + 1 != len(rows):
            return None
        return rows[0], rows[-1]

    def ready():
        h.xdo("mousemove", 200, 15)
        first = bounds(h.quiet(proc))
        if not first or bounds(h.quiet(proc)) != first:
            return False
        top, bottom = first
        center = (top + bottom) // 2
        h.xdo("mousemove", x, center)
        rgb = h.quiet(proc)
        # Beim Überfahren wird das Blau abgedunkelt. Die Mitte muss immer
        # noch auf der Taste liegen, auch bei verspäteten Layoutänderungen.
        for y in (center - 15, center, center + 15):
            pixel = rgb[3*(1024*y+x):3*(1024*y+x+1)]
            if pixel == ACTIVE or any(abs(c - ref) > 15 for c, ref in zip(pixel, ACTIVE)):
                return False
        h.click(x, center)
        return True

    h.wait_for(proc, ready, "Sicherung erstellen: Passwortfehler oder keine stabile Taste")


def verified_backup(proc, target):
    h.tap(670, 108, ready=True)
    h.enter(proc, 268, 498, str(target))
    # Passwortfelder lassen sich nicht über die Zwischenablage zurücklesen.
    # Erst nach der vollständigen Eingabe darf die Feldmeldung verschwinden.
    for x in (156, 381):
        h.tap(x, 584, effect=False)
        h.xdo("type", "--delay", 60, BACKUP_PASSWORD)
    h.quiet(proc)
    h.xdo("mousemove", 500, 400, "click", "--repeat", 5, "--delay", 40, 5, "mousemove", 200, 15)
    create_backup_button(proc)
    h.wait_for(proc, lambda: target.exists() and target.stat().st_size > 1000, "Sicherungsdatei fehlt")
    assert target.stat().st_mode & 0o777 == 0o600, oct(target.stat().st_mode)
    h.wait_screen(proc, lambda rgb: rgb.count(OK_GREEN) > 8000, "Erfolgsmeldung der Sicherung fehlt")
    # „Diese Datei jetzt prüfen“ übernimmt den Pfad und setzt den Fokus ins
    # Passwortfeld. Der weiße Knopf liegt im grünen Kasten; seine Höhe hängt
    # vom Umbruch des Pfads ab.
    h.tap(205, h.button_y(proc, 205, 560, 679, bytes.fromhex("ffffff")), ready=True)
    h.xdo("type", "--delay", 60, BACKUP_PASSWORD)
    h.hover_ready(proc, 755, 452)
    h.tap(755, 452)
    # Nach erfolgreicher Prüfung zeigt die Kasse die Zusammenfassung mit „Wiederherstellen …“.
    h.wait_screen(proc, lambda rgb: h.region(rgb, 190, 188).count(OK_GREEN) > 300 and rgb.count(ERROR_RED) < 500,
                  "Sicherung wurde nicht als geprüft angezeigt")
    h.key("Escape")


def trading_day(screenshot_dir):
    home = h.tmp / "handelstag"
    out_dir = h.tmp / "druck"
    out_dir.mkdir(exist_ok=True)
    output = out_dir / "output.pdf"
    h.print_only_to_file()
    with h.launch(home, cwd=out_dir) as proc:
        h.main_window(proc)
        timed("Schicht eröffnen")
        h.open_shift(proc, home)

        timed("Bestellung 1: schnelle Artikelfolge, Menge, Barzahlung")
        rapid_order(proc, ["kaesekrainer", "pommes", "cola"])
        h.tap(137, 215, ready=True)  # Käsekrainer +1
        open_payment(proc)
        h.tap(325, 395)  # 20 € gegeben
        h.reserve(proc, home, "cash", SALES[0]["cash"])
        assert reserved_lines(home) == SALES[0]["lines"], reserved_lines(home)
        h.settle(proc)
        expect_sales(proc, home, 1)
        h.wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Verkauf 1 nicht bestätigt")
        check_sale(home, DAY["sales"][0])
        with closing(db(home)) as conn:
            assert conn.execute("SELECT change_cents FROM payments WHERE sale_id=1").fetchone() == (430,)

        timed("Belegausgabe mit Druckabbruch und Wiederholung")
        pdf = print_receipt_with_retry(proc, home, output)

        timed("Bestellung 2 parken")
        rapid_order(proc, ["bosna", "radler"])
        h.tap(711, 32, ready=True)
        h.enter(proc, 408, 345, "Tisch 2")
        h.tap(770, 345, ready=True)
        with closing(db(home)) as conn:
            h.expect_rows(proc, conn, "SELECT name FROM parked_orders", [("Tisch 2",)])
        h.wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000 and rgb[:1024*520*3].count(PLUS) < 300,
                      "Bestellung nach dem Parken nicht geleert")

        timed("Bestellung 3: externe Karte")
        rapid_order(proc, ["duerum", "ayran"])
        open_payment(proc)
        h.tap(217, 206)
        h.reserve(proc, home, "card", SALES[1]["card"])
        h.confirm_card(proc, home, 435)
        h.settle(proc)
        expect_sales(proc, home, 2)
        check_sale(home, DAY["sales"][1])

        timed("Wiederaufnahme und geteilte Zahlung")
        h.wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Verkauf 2 nicht bestätigt")
        h.tap(711, 32, ready=True)
        h.tap(622, h.button_y(proc, 622, 400, 520, RESUME), ready=True)
        h.wait_screen(proc, lines_visible(2), "Wiederaufgenommene Bestellung fehlt")
        open_payment(proc)
        h.tap(345, 206)  # Bar + Karte
        h.enter(proc, 220, 250, euro(SALES[2]["card"]))
        h.tap(85, 432)  # Passend
        h.reserve(proc, home, "card", SALES[2]["card"])
        assert reserved_lines(home) == SALES[2]["lines"], reserved_lines(home)
        h.confirm_card(proc, home, 376)
        h.settle(proc, twice=True)
        expect_sales(proc, home, 3)
        check_sale(home, DAY["sales"][2])
        with closing(db(home)) as conn:
            h.expect_rows(proc, conn, "SELECT COUNT(*) FROM parked_orders", [(0,)])

        timed("Korrektur vor dem Kassieren")
        h.wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Verkauf 3 nicht bestätigt")
        rapid_order(proc, ["leberkaes-semmel", "kornspitz"])
        h.tap(333, 319, ready=True)  # versehentlichen Kornspitz entfernen
        h.wait_screen(proc, lines_visible(1), "Korrektur nicht sichtbar")
        open_payment(proc)
        h.tap(85, 395)  # Passend
        h.reserve(proc, home, "cash", SALES[3]["cash"])
        assert reserved_lines(home) == SALES[3]["lines"], reserved_lines(home)
        h.settle(proc)
        expect_sales(proc, home, 4)
        check_sale(home, DAY["sales"][3])
        h.wait_screen(proc, lambda rgb: rgb.count(SUCCESS) > 3000, "Verkauf 4 nicht bestätigt")

        timed("Storno mit Kartenabgleich")
        storno_and_refund(proc, home)

        timed("Kassensturz")
        close_shift(proc, home, screenshot_dir)

        timed("Tagesbericht und CSV")
        daily_report(proc, home)

        timed("Geprüfte Sicherung")
        (h.tmp / "usb").mkdir()
        verified_backup(proc, h.tmp / "usb" / "handelstag.imbuss")
        before_restart = booked(home)

    timed("Neustart")
    with h.launch(home, cwd=out_dir) as proc:
        h.main_window(proc)
        # Nach dem Abschluss ist keine Schicht offen: der Kassierknopf bietet die Eröffnung an.
        h.hover_ready(proc, 186, 680)
        assert booked(home) == before_restart, "Buchungsdaten nach Neustart verändert"
        with closing(db(home)) as conn:
            assert not conn.execute("PRAGMA foreign_key_check").fetchall()
            assert conn.execute("PRAGMA integrity_check").fetchone() == ("ok",)
            assert conn.execute("SELECT kind FROM journal_entries ORDER BY id").fetchall() == [
                ("shift_open",), ("sale",), ("sale",), ("sale",), ("sale",), ("reversal",), ("card_refund",), ("shift_close",)]
    staff_trading_day()
    timed("Ende")
    return pdf



def staff_trading_day():
    """Eigener Bestand mit simulierter Leserbestätigung, ohne Gerätezugriff."""
    home = h.tmp / "personal"
    home.mkdir()
    target = home / APP_ID
    cfg = h.tmp / "config" / APP_ID
    cfg.mkdir(parents=True, exist_ok=True)
    config = {"printer": "Testdrucker", "drawerEnabled": True}
    (cfg / "geraete.json").write_text(json.dumps(config))
    (cfg / "geraete-test.json").write_text(json.dumps({"testedConfig": config}))
    subprocess.run(
        ["cargo", "test", "--locked", "prepare_trading_day_fixture", "--", "--ignored"],
        cwd=h.ROOT / "src-tauri", env=dict(os.environ, IMBUSS_TRADING_FIXTURE=str(target)), check=True,
    )
    assert (target / "checkout.sqlite3").is_file()
    timed("Bestätigte Terminalzahlung nach Neustart")
    with h.launch(home) as proc, closing(db(home)) as conn:
        h.main_window(proc)
        h.expect_rows(proc, conn, "SELECT employee_name,total_cents FROM sales", [("Berta", 490)])
        timed("Bediener auswählen und Kassenlade ohne Beleg öffnen")
        h.tap(92, 32, ready=True)
        h.tap(399, 370)  # Anton
        h.tap(758, 32, ready=True)
        # Die Linux-App hat keinen Windows-Transport. Auch der Fehler zählt genau einmal.
        h.expect_rows(proc, conn, "SELECT employee_name,reason,outcome FROM drawer_openings",
                      [("Anton", "manual", "failed")])
        timed("Manuelle Karte trotz angebundenem Leser")
        h.tap(690, 160, ready=True)
        h.tap(279, 619)  # Karte manuell oberhalb von Kassieren
        h.confirm_card(proc, home, 435)
        h.settle(proc)
        expect_sales(proc, home, 2)
        assert conn.execute("SELECT employee_name,total_cents FROM sales ORDER BY id").fetchall() == [
            ("Berta", 490), ("Anton", 490)]
        with closing(sqlite3.connect(f"file:{target}/checkout.sqlite3?mode=ro", uri=True)) as journal:
            assert journal.execute("SELECT request_id,json_extract(attempt,'$.state.status') FROM terminal_attempt").fetchall() == [
                ("reader", "succeeded")]
            assert journal.execute("SELECT request_id FROM manual_card_choices").fetchall() == conn.execute(
                "SELECT request_id FROM sales WHERE id=2").fetchall()
        timed("Schichtübergabe mit Münzliste")
        h.tap(420, 32, ready=True)
        h.tap(754, 276, ready=True)
        h.tap(914, 245)
        h.tap(218, 370)  # 100-Euro-Schein
        h.tap(735, 396)  # 1 Stück
        h.tap(887, 557)
        h.tap(561, 432)
        h.tap(869, 508, ready=True)
        h.expect_rows(proc, conn, "SELECT counted_cents,closed_by_name,difference_cents FROM shifts",
                      [(10000, "Anton", 0)])
        h.expect_rows(proc, conn, "SELECT denomination_cents,quantity FROM shift_cash_counts WHERE phase='close' AND quantity>0",
                      [(10000, 1)])
        h.tap(131, 298, ready=True)  # Schicht übergeben unter dem Abschluss
        h.tap(622, 371)  # Berta
        h.tap(730, 444, ready=True)  # Wechselgeld übernehmen und eröffnen
        h.expect_rows(proc, conn, "SELECT opened_by_name,opening_cents FROM shifts WHERE open_slot=1",
                      [("Berta", 10000)])
        timed("Wochenbericht mit Bedienern und Ladenversuch")
        h.tap(350, 108, ready=True)
        h.tap(116, 275, ready=True)
        h.tap(895, 201, ready=True)
        def weekly():
            files = list((target / "Exporte").glob("kassenbericht-*.csv"))
            return files and "Geprüfte Belege;2" in files[0].read_text(encoding="utf-8-sig")
        h.wait_for(proc, weekly, "Wochenbericht fehlt")
        content = next((target / "Exporte").glob("kassenbericht-*.csv")).read_text(encoding="utf-8-sig")
        for expected in ["Bediener;2", "Anton;1;4,90", "Berta;1;4,90", "Umsatz;;9,80",
                         "Kassenlade;Gesamt;1;Mit Beleg;0;Ohne Beleg;1", "Bosna;2;9,80",
                         "Münzliste;SCH-1;Abschluss", "100,00;1;100,00"]:
            assert expected in content, expected
        print("Zusatzlauf bestanden: zwei Kartenwege, Bedienerwechsel, Lade, Münzliste und Woche.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--screenshot-dir", type=Path, help="Bildschirmfoto des Soll-Ist-Abgleichs ablegen")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="imbuss-handelstag-") as workdir:
        h.tmp = Path(workdir)
        start = time.monotonic()
        try:
            pdf = trading_day(args.screenshot_dir)
        except Exception:
            print(f"Fehlgeschlagener Schritt: {h.STEP[0]}")
            log = h.tmp / "app.log"
            if log.exists():
                print(log.read_text(errors="replace")[-1400:])
            raise
        for name, begin, end in TIMES[:-1]:
            print(f"  {end - begin:6.1f} s  {name}")
        print(f"Handelstag bestanden in {time.monotonic() - start:.1f} s: {len(SALES)} Verkäufe, 1 Storno, "
              f"Umsatz {euro(DAY['revenue'])} €, Bar {euro(DAY['cash'])} €, Karte {euro(DAY['card'])} €, "
              f"USt " + ", ".join(f"{r // 10} % {euro(v)} €" for r, (_, v) in DAY["vat"].items())
              + f", Sollbestand {euro(DAY['expected_drawer'])} €, {DAY['receipts']} Belege, "
              f"Beleg-PDF {len(pdf)} Byte, Buchungen nach Nachdruck und Neustart unverändert.")
        sys.stdout.flush()
