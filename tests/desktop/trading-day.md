# Simulierter Verkaufstag (Desktop)

Der Test spielt einen vollständigen Verkaufstag an der gebauten
Linux-Release-App unter Xvfb mit 1024 × 768 Pixeln durch. Er nutzt dieselben
Werkzeuge und Bedienhilfen wie `offline-sale.py` (siehe `README.md`):
Ruhe vor jedem Tipp, bleibende sichtbare Wirkung danach, Rücklesen von
Texteingaben über die isolierte Zwischenablage und Abgleich mit SQLite.
Kein Tipp wird blind wiederholt.

## Aufruf

Im Projektverzeichnis:

```sh
npm run desktop:build
bash tests/desktop/trading-day.sh
```

Optional:

- `--screenshot-dir /tmp/ordner` legt ein Bildschirmfoto des
  Soll-Ist-Abgleichs beim Kassensturz ab (nur Testdaten).
- `IMBUSS_BINARY=/pfad/imbuss` prüft einen Release-Build aus einem
  anderen Zielverzeichnis, zum Beispiel nach
  `CARGO_TARGET_DIR=/tmp/imbuss-target npx tauri build --no-bundle`.
  Dieselbe Variable gilt auch für `offline-sale.sh`.

Benötigt werden dieselben Werkzeuge wie für `npm run test:desktop`:
Python 3 mit SQLite und GTK 3 über PyGObject, Xvfb, xvfb-run, xauth,
dbus-run-session, xdotool, scrot, prlimit und pgrep.

## Isolation

- Alle Kassendaten liegen in einem neuen temporären Verzeichnis
  (`XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`), das am Ende gelöscht wird.
- GTK darf nur das Datei-Backend verwenden (`gtk-print-backends=file`).
  Gedruckt wird ausschließlich über „Print to File“ in eine temporäre PDF.
- Kartenzahlungen sind externe Terminalzahlungen. Der Test bestätigt sie nur
  in der Oberfläche; es gibt keine Verbindung zu einem Terminal.
- Die Sicherung wird mit einem Testpasswort in ein temporäres Verzeichnis geschrieben.
- Netz wird nicht benötigt. Der Test ändert keine Netzwerkeinstellungen.

## Ablauf und Sollwerte

Die Sollwerte rechnet der Test selbst aus dem Demokatalog
(`app/domain/products.json`) und dem Ablauf. Die USt wird je Beleg und Satz
kaufmännisch gerundet aus dem Bruttobetrag berechnet.

| Schritt | Vorgang | Erwartung |
|---|---|---|
| 1 | Schicht mit 100 € Wechselgeld eröffnen | Journal `shift_open` 100,00 |
| 2 | Käsekrainer, Pommes, Cola schnell hintereinander, Käsekrainer +1, Bar 20 € | V-1 15,70 €, Rückgeld 4,30 € |
| 3 | Beleg drucken, Druckdialog abbrechen, „Nicht gedruckt“, erneut in PDF drucken, „Ausdruck vollständig“ | 1 PDF-Seite mit Text, keine Ausgabe beim Abbruch, Buchungen unverändert |
| 4 | Bosna, Radler als „Tisch 2“ parken | Parkbestellung gespeichert, Bestellung leer |
| 5 | Dürüm, Ayran mit externer Karte | V-2 9,00 € Karte, bestätigt |
| 6 | „Tisch 2“ wiederaufnehmen, 3,10 € Karte und 5,00 € bar | V-3 8,10 €, Parkliste leer |
| 7 | Leberkäs-Semmel und versehentlich Kornspitz, Kornspitz entfernen, bar passend | V-4 3,90 €, nur Leberkäs-Semmel gebucht |
| 8 | V-2 im Verlauf stornieren, Kartenerstattung am Terminal bestätigen | S-5 −9,00 €, Erstattung `confirmed`, Journal `card_refund` |
| 9 | Kassensturz mit 124,60 € | Soll 124,60 €, Ist 124,60 €, Differenz 0,00 € |
| 10 | Tagesbericht, CSV-Export | siehe unten |
| 11 | Geschützte Sicherung erstellen und über „Sicherung prüfen“ prüfen | Datei mit Rechten 0600, „Sicherung geprüft und lesbar“ |
| 12 | Neustart | alle Buchungen, Schicht und Journal unverändert, Integritätsprüfung `ok` |

Der CSV-Tagesbericht muss enthalten:

- Verkäufe 4 · 36,70 €, Stornos 1 · −9,00 €, Umsatz 27,70 €,
- Karte/Bankomat 12,10 / −9,00 / 3,10 €, Bar 24,60 / 0,00 / 24,60 €,
- USt 10 %: Netto 19,64 €, USt 1,96 €, Brutto 21,60 €,
- USt 20 %: Netto 5,09 €, USt 1,01 €, Brutto 6,10 €,
- fünf Belege V-1 bis V-4 und S-5 mit Bar- und Kartenanteilen,
- Schicht SCH-1 mit 100,00 / 124,60 / 124,60 / 0,00 €,
- Bargeldänderung 24,60 € und eine bestätigte Kartenerstattung über 9,00 €.

In SQLite prüft der Test zusätzlich je Verkauf Positionen, Preise, Mengen,
Zahlungsanteile, Bestätigung, USt-Zeilen und das Rückgeld sowie die
Journalfolge `shift_open`, vier `sale`, `reversal`, `card_refund`, `shift_close`.

## Synchronisation

Ergänzend zu den Regeln in `README.md`:

- Schicht eröffnen: Der Dialog lädt den Schichtstand erst nach dem Öffnen.
  Der Test wartet, bis die Schnellauswahl „€ 100,00“ als aktiver Knopf auf
  Überfahren reagiert, tippt dann und wartet, bis „Schicht eröffnen“ mit
  gültigem Betrag aktiv wird. Vorher konnte das Nachladen als Wirkung des
  Tipps gelten und der Betrag fehlte (beobachtet im Lauf
  „Journalfehler card“ von `offline-sale.py`, behoben in `open_shift`).
- Schnelle Artikelfolge: Die Artikel werden im Abstand von 120 ms ohne
  Zwischenprüfung getippt. Danach muss genau die erwartete Anzahl Positionen
  sichtbar sein, und die gespeicherte Reservierung muss Artikel und Mengen
  exakt enthalten.
- Parken und Wiederaufnahme: Erst die gespeicherte Parkbestellung in SQLite
  und die geleerte Bestellung gelten als Erfolg. Der Knopf
  „Wiederaufnehmen“ wird über seine Farbe gesucht, die Wiederaufnahme über
  die sichtbaren Positionen bestätigt.
- Vor dem Storno muss die Filteranzeige unter der Belegnummer erscheinen.
  Erst wenn dieselbe Taste in zwei Messungen sichtbar ist, wird sie angetippt.
  Nach dem Terminalabgleich wartet der Test auf die grüne Bestätigung im Verlauf
  und auf dessen Schließen, bevor er den Kassensturz öffnet.
- Passwortfelder lassen sich nicht über die Zwischenablage zurücklesen.
  Vor „Sicherung erstellen“ prüft der Test, dass keine rote Feldmeldung
  sichtbar ist und die gesamte Taste in zwei ruhigen Messungen gleich liegt.
  Erst wenn die Trefferfläche beim Überfahren reagiert, tippt er einmal.
  Die anschließende Sicherungsprüfung bestätigt die Eingabe.

## Laufzeiten

Am Ende gibt der Test die Dauer jedes Abschnitts und die Gesamtdauer aus.
Gemessene Werte stehen im Bericht der jeweiligen Phase.

## Nicht abgedeckt

- Echter Bondrucker, echte Kassenlade und echtes Kartenterminal.
- Fiskalbetrieb mit Signatur (siehe `fiscal-flow.sh`); der Handelstag läuft im Demomodus.
- Windows; der Test läuft unter Linux mit WebKitGTK.

## Zusatzlauf mit Bedienerwechsel

Der zweite, getrennte Datenbestand wird durch den Rust-Test
`prepare_trading_day_fixture` erzeugt. Dazu werden Cargo und die lokal
installierten Testabhängigkeiten benötigt. Nur das Testprogramm simuliert
die Bestätigung des Lesers. Der Release-Build nimmt den Vorgang nach dem
Neustart für Berta wieder auf. Die zweite Karte erfasst Anton manuell.
Beide Verkäufe über 4,90 € müssen je einmal vorliegen. Die manuelle
Zahlung darf keinen Terminalversuch anlegen.

Der Test legt eine simulierte Geräteauswahl im isolierten Linux-Profil ab.
Der Öffnungsversuch ohne Beleg muss im Protokoll als fehlgeschlagen stehen,
da kein Windows-Transport vorhanden ist. Die Schicht schließt mit einem
gezählten 100-Euro-Schein und ohne Differenz. Berta übernimmt 100,00 €.
Der Wochenexport muss beide Bediener, die Münzliste, einen freien
Ladenversuch, zwei Bosna und 9,80 € Umsatz enthalten.
