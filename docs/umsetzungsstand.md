# Imbuss · Umsetzungsstand zur 22-Punkte-Liste

Ausgangsstand v0.3.0 (`7fd1410`, Schema 10). Die lokalen Zweige bauen
aufeinander auf. Der Gesamtstand liegt auf `phase-11-currency` mit Schema 18.
Versionsnummer und veröffentlichter Stand bleiben unverändert.

## Funktionsumfang und Vorgaben

| Phase und Zweig | Änderungen | Entscheidungsgrundlage |
| --- | --- | --- |
| 1 · `phase-01-register` | Wiener Datum, Extras, 100/200 €, Anfangsbestand und Suche nach Betrag und Uhrzeit. Beide Wiener Zeitumstellungen sind abgedeckt. | Der Betrag gilt für den Originalverkauf. Die Endminute zählt mit. |
| 2 · `phase-02-touch` | Bildschirmtastatur, Ziffernblock, feste Zahlungstastatur und allgemeine Einstellungen. | Anfangs Automatik für Finger und Stift. Geräteauswahl bleibt getrennt. |
| 3 · `phase-03-staff` | Mitarbeiter, Sperre nach fünf PIN-Fehlern, Bedienerzuordnung, Schichtübergabe und Belegzeile. Reservierte Verkäufe behalten die ursprüngliche Zuordnung. | D4 · Leitung und Mitarbeiter, optionale PIN. D8 · Bedienername auf dem Kundenbeleg. |
| 4 · `phase-04-time` | Status, Arbeitszeit und Pausen über Mitternacht und Zeitumstellungen, begründete Korrekturen durch die Leitung und CSV. | D5 · Kommen, Pause, Pause Ende, Gehen. |
| 5 · `phase-05-drawer` | Freie Ladenöffnung sowie Öffnung mit Barbeleg. Protokoll vor dem Impuls, einmalige Rückmeldung und Auswertung. | Fehlversuche zählen mit. Ein fehlendes Ergebnis bleibt ungeklärt. |
| 6 · `phase-06-cards` | Kartentasten und Auswahl bei geteilter Zahlung. Der gespeicherte Zahlungsweg gilt auch nach Neustart und für Erstattungen. | Ohne Auswahl bleibt das bisherige Anbieterverhalten erhalten. |
| 7 · `phase-07-print` | Direkter ESC/POS-Druck unter Windows, QR-Code aus dem Bestand, Druckregeln und manuelle Kopien. | D6 · Nach Aktivierung des Direktdrucks bei jedem Verkauf. Betrags- und Methodenfilter sowie Küchenautomatik anfangs aus. |
| 8 · `phase-08-reports` | Tag bis Jahr, freie Zeiträume, Bedienerfilter nach vollständiger Prüfung, Artikel, Warengruppen, CSV und getrennte Druckausgaben. | Der Katalog zum Upgrade liefert historische Gruppen, bei fehlender Zuordnung „Ohne Warengruppe“. |
| 9 · `phase-09-counts` | Stückzahlen von 500 € bis 1 Cent, Summenprüfung, Speicherung mit der Schicht, Druck und CSV. | D7 · Optional. Direkte Betragseingabe bleibt möglich. |
| 10 · `phase-10-offers` | Aktionspreise mit veränderbarer proportionaler Aufteilung, gekoppelte Komponenten mit eigenem Steuersatz, freie Artikel und Berichtsauswertung. | D1 · „Diverses“ mit Preis und Text beim Verkauf, Steuersatz vom Artikel. |
| 11 · `phase-11-currency` | Kurspflege, Fremdbargeld, Euro-Rückgeld und Euro-Storno, getrennte Schichtzählung und Auswertung. Enthält auch die abschließenden Prüfungen der früheren Phasen. | D3 · Manuelle Kurse mit vier Nachkommastellen, Abrundung auf Eurocent. Beträge in Hundertsteln der Fremdwährung. |

**Upgrade.** Beim ersten Start beide Datenbanken zusammen lassen. Die
Migrationen 0011 bis 0018 erweitern den lokalen Bestand in einer Transaktion.
Vorversionen einer Sicherung werden zur Prüfung in den Arbeitsspeicher
kopiert. Der Test mit v10 prüft die unveränderte Sicherungsdatei und bucht
die offene Reservierung danach einmal. Eine Rückkehr zur alten Anwendung
mit bereits aktualisiertem Bestand ist nicht vorgesehen.

## Prüfungen

In den Phasen 1 bis 11 wurden ESLint, Nuxt-Typprüfung, Vitest, Rustfmt,
Clippy mit Warnungen als Fehler und die gesperrte Rust-Testsuite ausgeführt.
Nach Korrekturen liefen die betroffenen Prüfungen erneut. Im Gesamtstand
bestanden 597 Frontendtests und 226 reguläre Rust-Tests. Sechs gesonderte
Tests sind im regulären Rust-Lauf deaktiviert. Drei davon benötigen einen
entsperrten Systemschlüsselbund. Die anderen drei betreffen den Jahresbericht,
den Testdatenbestand und die simulierte RKSV-Oberfläche. Diese drei liefen
gesondert erfolgreich. Der RKSV-Lauf prüfte acht Belege einschließlich
eines Ausfallbelegs, den Export, den PIN-Schutz und die Wiederherstellung
auf einer Ersatzkasse. Die drei Schlüsselbundtests blieben ausgenommen.

- **Phasen 1 und 2.** Touch-Eingabe und Zahlungsdialog wurden im Browser bei
  940 × 640 und 1024 × 768 geprüft. In WebKit wurde der Zeilenumbruch der
  Extras-Taste korrigiert. Der Linux-Test für das Sortiment und der für
  Zahlungen wurden nach den Anpassungen auch getrennt ausgeführt.
- **Phasen 3 bis 7.** Die Release-App wurde unter Linux mit Xvfb getestet.
  Die Tests decken unter anderem Bestätigung nach Neustart, Storno,
  Druckabbruch, Nachdruck und Datensicherung ab. Der 72-mm-Layouttest mit
  langem Bedienernamen bestand. Die Tests für den Direktdruck verwenden
  eine nachgebildete Druckwarteschlange.
- **Phasen 8 bis 11.** Schichtabschluss, Berichtsprüfung, CSV und
  Wiederanlauf wurden in der Linux-Release-App geprüft. Bei den Änderungen
  an Münzliste und Artikelverwaltung wurden verschobene Bedienelemente
  korrigiert und die betroffenen Desktop-Abläufe wiederholt. Im Browser
  wurden zusätzlich ein gemischtes Menü, ein freier Preis und eine geteilte
  Fremdwährungszahlung mit simuliertem Speicher bei beiden Zielgrößen geprüft. Der erweiterte
  [Handelstag](../tests/desktop/trading-day.md) erfasst im ursprünglichen
  Durchlauf vier Verkäufe, ein Storno, 27,70 € Umsatz und 124,60 € Sollbestand.
  Im getrennten Zusatzlauf ergeben zwei Kartenzahlungen 9,80 € Umsatz. Ein
  fehlgeschlagener freier Ladenversuch lässt den Übergabebestand bei 100 €. Die Leserbestätigung ist simuliert.
- **Zeitmessung.** Das Erstellen des Jahresberichts mit 50 000 Barverkäufen
  zu je zwei Positionen dauerte in Phase 8 im Release-Build 7,33 Sekunden,
  mit dem Gesamtstand 9,40 Sekunden. Einmalmessungen auf diesem Linux-System,
  teilweise parallel zu anderen Prüfungen. Gemessen wurde die Rust-Abfrage
  mit Einzelprüfung aller Belege und ohne Rückgabe der Beleg- und Journalzeilen.
  Aufbau der Demodaten, IPC und Anzeige liegen außerhalb der Messung.

Die Messung lässt sich mit folgendem Befehl wiederholen.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --release --locked annual_report_50000 -- --ignored --nocapture
```

**Noch am Stand zu prüfen.** Finger- und Stifteingabe, realer Kartenleser
und Zahlungsanbieter, Windows-Druckwarteschlange, Kassenlade, Druckbreite,
Papierschnitt und Scan eines signierten Papierbelegs mit der
BMF-Belegcheck-App. Siehe [Geräteabnahme](geraeteabnahme.md). Diese
Softwareprüfungen sind keine Freigabe für echte Umsätze.

## Phase 12 · Entscheidung D2 ausständig

Eigenverbrauch und Lieferscheine sind zurückgestellt. Vor Beginn die
Behandlung mit der Steuerberatung festlegen.

| Variante | Auswirkung |
| --- | --- |
| A · Eigene Dokumente | Eigene Tabelle außerhalb von `sales`, eigener Nummernkreis, ohne Signatur. Ausgabe als „EIGENVERBRAUCH – KEIN KASSENBELEG“ oder „LIEFERSCHEIN“. Eigener Berichtsblock. |
| B · Zusätzlich in der RKSV-Kette | Zusätzlich Eintrag in der RKSV-Kette. Dazu müsste der Signaturweg in `store/fiscal.rs` geändert und gesondert geprüft werden. |

In beiden Varianten stammen die Positionen aus dem Katalog. Die Dokumente
verändern weder Umsatz noch Bargeld- oder Zahlungssummen. Bei späterer
Barzahlung eines Lieferscheins wird ein regulärer Verkauf gebucht.
