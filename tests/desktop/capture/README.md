# Prüfprotokoll · 22.12.2026

Geprüft wurde die Oberfläche von `3c1b0e8` mit [lokalen Testdaten](../../../docs/bedienelemente.md#testdaten).
[Anleitung zur Wiederholung](../README.md#aufnahmen-der-bedienelemente). Die Bilder und beide Indizes bleiben außerhalb des Projekts.

| Prüfung | Ergebnis |
| --- | --- |
| `npm run desktop:build` | Nuxt generiert, Linux-Release-Binary gebaut |
| `npm run lint`, `npm run typecheck`, `npm test` | Bestanden, 30 Testdateien mit 601 bestandenen Tests |
| `cargo test --manifest-path src-tauri/Cargo.toml --locked` | 226 bestanden, 6 standardmäßig ausgenommen |
| `python3 tests/desktop/catalog-layout.py` | 10 Ansichten bestanden, einschließlich Aktionseditor, Symbolwahl und geteilte Zahlung |
| `python3 tests/desktop/recovery-layout.py` | 9 Ansichten bestanden, einschließlich Wiederanlauf mit und ohne Ausfall |
| `python3 tests/desktop/receipt-layout.py` | 5 Ansichten bestanden, 340 px Vorschau, zwei einseitige PDFs im Druckmedium |
| `npm run test:desktop -- --group catalog` | Doppeltipps, Speichergrenzen, Galerie und Archiv bestanden. Extra „Mais“ nach Neustart mit 1,10 € Aufpreis erhalten. |
| `npm run test:desktop -- --group payments` | Bar, Karte, Parken, geteilte Zahlung, Storno, Druckabbruch, Wiederaufnahme und CSV bestanden. Der Nachdruck nach Prozessabbruch ließ genau einen Verkauf über 7,80 € bestehen. |
| `bash tests/desktop/trading-day.sh` | Vier Verkäufe, ein Storno, 27,70 € Umsatz, 124,60 € Soll. Zusatzlauf mit Bedienerwechsel, Münzliste, Ladenversuch und Wochenbericht bestanden. |
| `npm run capture` | 118 Zustände, jeweils 940 × 640 und 1024 × 768. 12 zusätzliche Fensterbilder bei 1366 × 768. Alle 248 Hauptbilder und 195 Scrollbilder über die Galerielinks geladen und dekodiert. W06 nach zwei Starts pro Größe mit unveränderter, unbestätigter Reservierung. |

## Nachprüfung der Hauptbilder

- **F02** öffnet die gespeicherten Testdaten vor dem Startbeleg erneut. Bei beiden Größen prüft der Lauf, dass nur die Steuernummer einen Fehler zeigt und die Meldung, „Änderungen verwerfen“ und „Speichern und weiter“ gemeinsam sichtbar sind.
- **R14** zeigt „Mittagsmenü“ am Anfang der Bestellliste. Der Lauf prüft die Sichtbarkeit des Gruppennamens bei allen drei Größen. Bei 940 × 640 zeigt `R14-940x640-unten.png` zusätzlich die Bedienung der zweiten Position.

## Rahmen und Grenzen

- Linux, Node 26.13.1, Chromium 158.0.8127.18 und WebKitGTK unter Xvfb. Die Chromium-Sandbox war hier nicht verfügbar. Die Layoutprüfungen liefen lokal mit deaktivierter Sandbox.
- Die Galerie zeigt das vorhandene helle Design. Die Chromium-Aufnahmen verwenden simulierte Desktop-Antworten. Die Systemdruck-Rückkehr in Q02 ist nachgebildet. Der separate Linux-Test brach den echten GTK-Dialog ab und verwendete für Ausgaben ausschließlich das Datei-Backend.
- Keine Echtdaten, externen Zahlungen, Geräteaufträge oder produktiven Fiskalvorgänge. Windows, echte Hardware und die optische Freigabe bleiben ungeprüft.
- Für den Bildvergleich R03 bei 1366 × 768 beachten. In der vollen Kopfleiste wird der kurze Bedienername „Anton“ gekürzt.
