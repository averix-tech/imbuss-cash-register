# Bedienelemente der Kasse · Zielbilder

Stand v0.4.0, Vergleich `7fd1410..2a3f7dd`. Diese Liste beschreibt den Sollzustand für Umsetzung und Bildvergleich. Die Nachprüfung in [Phase 5](bildpruefung.md#nachpruefung) ergänzt die sichtbaren Hinweise und Sperren. Berechtigungen, Buchungen und Drucklayout bleiben erhalten.

## Aufnahme

[Automatischer Durchlauf unter Linux](../tests/desktop/README.md#aufnahmen-der-bedienelemente) mit `npm run desktop:build` und `npm run capture`. Die lokale Galerie enthält die Fensterbilder und die zusätzlichen Rollpositionen. [Prüfprotokoll](../tests/desktop/capture/README.md) · [Bildprüfung mit Befunden und Einzelwertung](bildpruefung.md).

124 Zustände ergeben 261 Fensteraufnahmen vor den ergänzenden Scrollbildern. Für einen kurzen Vergleich mit dem Bestand zuerst R02, K01 und S01 öffnen, dann die neuen Aktionsfelder in K06 und K07.

- **Jede ID** jeweils bei **940×640** und **1024×768** aufnehmen. **★** zusätzlich bei **1366×768**. Maße sind die sichtbare App-Fläche in CSS-Pixeln, ohne Fensterrahmen. 100 % Zoom, Faktor 1, helles Systemdesign, de-AT, Europe/Vienna. 940×640 ist das Minimum aus [tauri.conf.json](../src-tauri/tauri.conf.json). Für Vorher und Nachher dieselbe Engine, Schrift, Uhrzeit und Daten verwenden.
- Pro Zeile vom angegebenen Datenstand ausgehen. Verweise auf IDs übernehmen deren gesamten Zustand. Nach dem letzten Schritt anhalten. Vollständiges Fenster als `ID-BREITExHÖHE.png` lokal außerhalb des Projekts ablegen. Nach Laden, Schriftaufbau und Ende des Tippschutzes aufnehmen. Zeiger auf freie Fläche, außer bei ausdrücklich genanntem Mauszustand.
- Bei langen Ansichten den genannten Abschnitt im inneren Rollbereich an den oberen Rand bringen. Wenn Teile fehlen, ein Folgebild `-unten` mit der letzten Aktion ergänzen. Keine verkleinerten Ganzseiten. Kopf, Fuß und Kontext im Bild lassen. Tabs dürfen intern scrollen, der aktive Tab muss sichtbar sein. Tabellen dürfen im eigenen Rahmen scrollen. Keine überlappenden Trefferflächen, verdeckten Werte oder horizontal verschobene Gesamtansicht.
- Fokus mit Tab erreichen. Auswahlfelder geschlossen mit ausgewähltem Wert und Pfeil aufnehmen. Bei Fokusaufnahmen den Ring sichtbar lassen. Zusätzlich in der jeweiligen Engine öffnen, per Pfeiltasten auswählen und mit Escape schließen. Systemmenüs und Druckdialoge hängen von der Plattform ab und gehören nicht zum Bildvergleich.

## Referenzen und Abweichungen

Maßgeblich sind [RegisterScreen](../app/components/RegisterScreen.vue), [CatalogManager](../app/components/catalog/CatalogManager.vue) und [Schichtdialog](../app/components/operations/operations.css). Die folgende Zuordnung trennt die Ergänzungen in `2a3f7dd` von ihren Vorbildern. Die übrigen Ansichten unten dienen auch der Regressionsprüfung.

| Neue oder erweiterte Elemente | Vergleich und Ziel |
| --- | --- |
| Register, OrderList, ProductGrid · Datum, Bediener, Lade, Extras, Aktionsgruppen, freier Preis, Kartenkürzel, Druckhinweis | Bediener und Lade folgen den dunklen Navigationstasten. Extras bleibt eine kompakte Zeilenaktion. Kartenkürzel folgen der hellen Nebenaktion „Notiz und Rabatt“. Der volle blaue Abschluss bleibt darunter. |
| CatalogManager, OffersEditor, OpenPrice · Aktionen, Freipreisumschalter, Komponenten, Text und Preis | Bei 940×640 in Chromium gemessen zeigt „Aktionen“ im Katalog 48 px Höhe, 12 px Radius und Gewicht 750. „Übernehmen“ im neuen Editor hat 52 px, 10 px und Gewicht 400. Beide Editoren an den Katalog angleichen. Freier Artikel folgt dem Positionsdialog, inklusive klarer Trennung von Abbruch und Übernahme. |
| PaymentDialog, SettlementDialog, SalesHistory, ReceiptDialog · Anbieterwahl, 100/200 €, Währung, Zeit- und Betragsfilter, Bediener, Aktionsname und Fremdbeträge | Neue Auswahllisten wie benachbarte Betragsfelder, Zeitgrenzen wie das Datum. Zahlungswege wie Auswahlgruppen, Zuschläge und Wechselgeld in der Summenspalte. Belegdaten übernehmen die bestehende Papiergestaltung. |
| ShiftPanel, CashCount, MovementPanel, ShiftTable · Zählliste, Übergabe, Devisen, Anfangsbestand, Bediener und Ladenstatistik | „Münzliste“ und „Schicht übergeben“ wie Schicht-Nebenaktionen. Der native Zähldialog verwendet eigene Systemschrift und 9-px-Ecken. Zählfelder an Betragsfelder angleichen, Tastengitter beibehalten. |
| DailyReportPanel, ReportTools · Perioden, Bediener, Druck, Gruppen und Gerätebilanz | Neue 9-px-Steuerelemente neben bestehender Datumsleiste angleichen. Perioden wie Katalogauswahl, Druck wie „Aktualisieren“, Zahlen wie Berichtstabellen. |
| OperationsDialog, CurrencySettings, PrintSettings · neue Tabs, Tastaturmodus, Kurszeilen, Druckregeln | Tab-Reiter wie „Schicht“. Die neuen lokal gestalteten Felder und Häkchen wie Belegkopf und Abschlussbestätigung ausrichten. Jede Karte behält ihre eigene Speicheraktion. |
| StaffPanel, OperatorSwitch, TimePanel · Personen, Rollen, PIN, Stempeln, Korrektur, Export | Listenwahl wie Katalogzeilen, Zeitfilter wie Tagesbericht. Dunkle Bedienertaste nur in der Kopfleiste. Im Dialog Anmeldung, Abbruch, Schließen und Übergabe nach Aufgabe unterscheiden. |
| TouchInputHost, TouchKeyboard, NumPad · angedockte und eingebettete Eingabe, auch im ContinuityGate | Gleiche Schrift und Zustandsfarben wie die Kasse, eigene Tastenmaße. Das an den Dokumentkörper angehängte Dock erbt die Registerstile nicht automatisch. |

### Maßstab im hellen Design

- **Flächen** · Hintergrund `#f3f6fa`, Dialoge und Karten weiß, Arbeitsbereich `#f5f8fc`, Trennlinien 1 px `#dde4ed`. Dialoge 16–20 px Radius, abgedunkelter marineblauer Hintergrund, 12–14 px Abstand zum Fensterrand. Karten 14 px Radius, 16 px innen. 10–12 px zwischen Feldern, 4–6 px zwischen Label und Feld, 8–10 px zwischen Aktionen.
- **Schrift** · DM Sans Variable, system-ui als Ersatz, tabellarische Ziffern. Text `#122840`, Hinweise `#53687f`. Dialogtitel ca. 1,3 rem fett, Kartenüberschriften 1,1 rem, Labels 0,86–0,9 rem bei 700–750, Eingaben 1 rem, Beträge 1,15 rem bei 700 rechtsbündig. Gesamtsumme 2–2,8 rem bei 800. Euro-Komma, USt und Währung lesbar halten.
- **Formulare** · Eingabe, Datum, Uhrzeit und Select mit 1 px `#cfdbea`, 11–12 px Radius, `#fbfcfe` oder weiß, 12–14 px horizontal. 52–54 px hoch, im dichten Katalog und Zahlungsformular 48 px. Mehrzeilig mindestens 72 px. Label oberhalb, benachbarte Unterkanten bündig, Platz für Pfeil, Kalender und Einheit. Checkbox 24–26 px im klickbaren Textbereich, lange Bestätigungen oben ausrichten. Bestehende native Semantik erhalten.
- **Aktionen** · Je Formular eine klare Hauptaktion, weiß auf `#175cd3`. Nebenaktionen weiß mit Feldrand, endgültiges Löschen oder Abschließen weiß auf `#b42318`, Entfernen als rote Nebenaktion. 1 rem bei 750, 12 px Radius, 16–18 px horizontal, 52 px Mindesthöhe, im Katalog 48 px. Symboltasten 46–48 px, kompakte Listenaktionen 40–44 px, Vorgaben 44–46 px. Einheitliche Abstände, bei Platzmangel ganze Gruppen umbrechen.
- **Zustände** · Aktivierbare Tasten beim Überfahren leicht abdunkeln (0,965), gedrückt 0,92 und Maßstab 0,97. Sichtbarer Tastaturfokus mit 3 px blauem Ring und 2 px Abstand, auf dunklem Grund hell kontrastierend. Auswahl bleibt nach Fokuswechsel sichtbar, z. B. blaue Fläche mit weißer Schrift, markierte Zeile oder Tab-Unterstrich. Gesperrt etwa halbe Deckkraft oder gedämpfte Fläche, ohne Druckeffekt. Ungültig mit rotem Rand, `#fff6f5` und vorhandener Fehlermeldung. Bestehende Sperren ohne Fehlertext beibehalten. Bestätigungen mit benannter Folge, klar getrennten Aktionen und vorhandener Freigabe. Erfolg grün, Warnung gelb, Fehler rot, Information hellblau, jeweils mit Text.
- **Eigene Formen** · Kopf `#122840`, Navigation `#203d5c` mit Rand `#47617e`, 52 px hoch, 10 px Radius. Links Bestellung, rechts dreispaltige farbige Artikeltasten mit Bild, Name und Preis, 13 px Radius. Eingabehilfen mit 5 px Zwischenraum, mindestens 52 px je Taste, 9–10 px Radius und hellblauer Druckfläche. Druckpapier, QR-Code und PDF-Maße unverändert.

## Testdaten

Für lokale Durchläufe den [isolierten Desktop-Test](../tests/desktop/README.md) als Vorlage nehmen. Mit `npm run desktop:build` bauen. Das folgende Beispiel startet unter Linux mit X11 eine frische Demokasse und entfernt beim Schließen deren Testdaten. Für **W06** direkt das zweite Beispiel verwenden.

```sh
(
  profil=$(mktemp -d) || exit 1
  trap 'rm -rf -- "$profil"' EXIT
  export XDG_DATA_HOME="$profil/data" XDG_CONFIG_HOME="$profil/config" XDG_CACHE_HOME="$profil/cache"
  dbus-run-session -- src-tauri/target/release/imbuss
)
```

### W06 mit zwei Starts im selben Profil

Den ganzen Block einmal pro Fenstergröße ausführen. Im ersten Fenster Z09 herstellen und das App-Fenster schließen, sobald „Zahlung abschließen“ erscheint. Die Kartenbestätigung leer lassen. Das zweite Fenster öffnet sich automatisch mit derselben Reservierung. „Zahlung abgleichen“ außerhalb des Testprofils aufnehmen und erst dann das zweite Fenster schließen. Der Block entfernt das Profil beim Verlassen der gemeinsamen Subshell.

```sh
(
  profil=$(mktemp -d) || exit 1
  trap 'rm -rf -- "$profil"' EXIT
  export XDG_DATA_HOME="$profil/data" XDG_CONFIG_HOME="$profil/config" XDG_CACHE_HOME="$profil/cache"
  dbus-run-session -- src-tauri/target/release/imbuss  # Z09 vorbereiten
  dbus-run-session -- src-tauri/target/release/imbuss  # W06 aufnehmen
)
```

### Ausgangszustände

[app.vue](../app/app.vue) bindet Speicher und Geräte nur unter Tauri ein. `npm run dev` im Browser genügt für Katalogentwürfe und Zahlungsansicht ohne Speicherung. Für die mit **Sim** bezeichneten Fälle die echten Vue-Komponenten mit lokalen Testantworten wie in [catalog-layout.py](../tests/desktop/catalog-layout.py) und [recovery-layout.py](../tests/desktop/recovery-layout.py) einhängen. Die Kürzel sind Rezepte für Testdaten. Es gibt keinen Schalter in der App dafür. Nur erfundene Daten, keine echten Geräteaufträge, Anmeldedaten oder Fiskalvorgänge verwenden.

| Stand | Vorbereitung ab leerem Profil |
| --- | --- |
| D | Ersteinrichtung schließen. Demomodus, [Standardartikel](../app/domain/products.json), keine Mitarbeiter, Schicht geschlossen, Karte manuell, Druckdialog, Tastatur automatisch mit Maus. |
| S | D → Schicht → 100 € → Schicht eröffnen → Schließen. Leere Bestellung. |
| B | S → Bosna (4,90 €, 10 %) und Cola (2,90 €, 20 %) je einmal antippen. Summe 7,80 €. |
| M | D → Schicht → Mitarbeiter → + Mitarbeiter. Anton als aktive Leitung ohne PIN speichern, über Bediener wählen anmelden. Berta als aktive Mitarbeiterin mit lokaler Test-PIN und Emil inaktiv anlegen. Anton bleibt angemeldet. Schichtdialog schließen. |
| T | M → Anton → Kommen → Schließen. Schicht mit 100 € eröffnen und Dialog schließen. |
| V | Wie B ab T, Kassieren → Bar → 10 € → Zahlung vorbereiten → Bargeld erhalten & buchen. Erster Verkauf V-1 heute in Wien, 2,20 € zurück, Soll 107,80 €. |
| A | S ohne offene Bestellung. K04 speichern, Sortiment erneut öffnen, K07 übernehmen und speichern. Zwei zusätzliche sichtbare Tasten „Tagespreis“ und „Menü“ (Mittagsmenü). |
| X | S → Schicht → Einstellungen → + Währung. USD, US-Dollar, 0,9200, Aktiv, Währungen speichern. Schließen und wie B bestellen. |
| Sim | Angegebenen Stand mit den je Zeile genannten Antworten ergänzen. Uhr für simulierte Zeit- und Berichtsansichten auf 22.12.2026, 12 Uhr Wien setzen. Bei realen Demobuchungen stattdessen den tatsächlichen Wiener Buchungstag verwenden. |

## Kasse und Zahlung

| ID und Zustand | Stand und Weg | Sichtbares Ziel |
| --- | --- | --- |
| R01 ★ Leer | S | Dunkler Kopf mit Modus, Schicht und Statuspunkt, Sortiment, Parken & öffnen, Verlauf, Wiener Datum und Uhr. „Noch keine Artikel“, Zähler 0, Leeren und Kassieren gesperrt, 0,00 €, keine Kartenkürzel. Standardraster mit drei Warengruppen. |
| R02 ★ Gefüllt | B | Zwei Zeilen mit USt, Einzelpreis, Minus bei Menge 1 gesperrt, Plus, Stift bzw. Extras, Entfernen. Leeren, Notiz und Rabatt, 7,80 €, eine helle breite „Karte“ über „Kassieren“. |
| R03 ★ Alle Kürzel | Sim T mit Bosna und Cola wie B, terminal.config liefert stripe, getDeviceConfig liefert Bondrucker „Test“ mit drawerEnabled, getDeviceTested liefert true | Anton und Lade öffnen im Kopf, Datum und Uhr frei. Kompakt entfallen Logo und Symbole wie bisher. „Stripe Terminal“ und „Karte manuell“ gleich breit über der durchgehenden Hauptaktion. |
| R04 ★ Lange Bestellung | R03 → nach Bosna und Cola je einmal in dieser Reihenfolge antippen → Käsekrainer → Dürüm → Falafel-Dürüm → Leberkäs-Semmel → Ayran → Mineralwasser → Apfelsaft gespritzt. Bestellliste ganz nach unten scrollen. | Zähler 9, letzte Zeile „Apfelsaft gespritzt“ vollständig sichtbar. Die Liste scrollt unabhängig. Gesamtsumme 36,70 €, beide Kürzel und Kassieren bleiben sichtbar. |
| R05 Position | B → Extras bei Bosna → Extra Käse und Scharf → Notiz „ohne Zwiebel“ fokussieren | Haken und Plus unterscheiden Auswahl, Aufpreis und kostenlos lesbar. Menge 1, Grundpreis 4,90 €, neue Position 5,90 €, Zeichenzähler, X, Abbrechen und Übernehmen. |
| R06 Rabatt | B → Notiz und Rabatt → „Tisch 2“ → Prozent → 10 % | Kein Rabatt, Prozent, Euro und Vorgaben 5/10/20 %. Vorschau 7,80 € minus 0,78 € ergibt 7,02 €. Hinweis, Abbrechen, Übernehmen. |
| R07 Rabattfehler | R06 → Euro → 9,00 | Eurofeld rechtsbündig und rot markiert, Fehlermeldung im Dialog, keine gültige neue Summe, Übernehmen gesperrt. |
| R08 Parken | B → Parken & öffnen → „Tisch 2“ eingeben | Namensfeld, Bestellung parken, leere Liste mit Anzahl, Schließen. |
| R09 Gespeichert | R08 → Bestellung parken → Parken & öffnen | Hinweis zur leeren Bestellung, Liste mit Tisch 2, Zeilen, Menge, Betrag, Wiederaufnehmen und Löschen. |
| R10 Löschen | R09 → Löschen | Bestätigung mit Name und Betrag, Abbrechen neben rotem Endgültig löschen. |
| R11 Aktualisieren | R09 → Wiederaufnehmen → Bosna + → Parken & öffnen | Bestehender Name, Aktualisieren, gespeicherte Fassung klar vom Entwurf getrennt. |
| R12 Freier Artikel | A → Tagespreis | Titel mit USt, leere Felder Text und Preis in Euro, eingebetteter Dezimalblock, Abbrechen, Übernehmen gesperrt. |
| R13 Preis gültig | R12 → „Suppe“ → Preisfeld antippen → per Block 3,50 | Preis fokussiert, Übernehmen aktiv, kein zweiter Zahlenblock. |
| R14 ★ Aktion | A → Menü → Bestellliste zum Gruppenanfang scrollen | Gruppenname „Mittagsmenü“ über Bosna und Cola mit verschiedenen Steuersätzen, Teilbeträgen und Summe 7,00 €. Keine Extras-Beschriftung an Komponenten. |
| R15 ★ Ohne Schicht | D | Gelber Schichtpunkt, „Schicht eröffnen“ als aktive Hauptaktion statt Kassieren. |
| R16 ★ Bedienerwahl | Wie R03 vor der Anmeldung und ersten Bestellung | „Bediener wählen“ vollständig, Lade und Uhr sichtbar. |
| Z01 ★ Bar | B → Kassieren | Bar aktiv neben Karte und Bar + Karte. Leeres Bargeldfeld, Passend, 10/20/50/100/200 €, mittiger Zahlenblock, rechts Gesamt, offen 7,80 €, USt-Tabelle. Abbrechen, Zahlung vorbereiten gesperrt. |
| Z02 Rückgeld | Z01 → 10 € | Rückgeld 2,20 € grün, „Stimmt so“ verfügbar, Vorbereitung aktiv. |
| Z03 Trinkgeld | Z02 → Stimmt so | Grüner Haken, Trinkgeld 2,20 €, Rückgeld 0,00 €. |
| Z04 Währung | X → Kassieren → USD → 10 eingeben | Auswahl mit Code und Name, Kurs 0,9200 und 9,20 € im Bereich der Eurovorgaben. Rückgeld 1,40 € in EUR. |
| Z05 ★ Geteilt | Z01 → Bar + Karte → Kartenanteil 2,80 → Passend → Bargeld fokussieren | Zwei Eingaben, Bar zu zahlen und Bargeld 5,00 €, Block „Bargeld“, Karte noch offen, USt, Hinweis und aktive Vorbereitung. |
| Z06 Ungültig | Z05 → Kartenanteil auf 7,80 setzen | Block „Kartenanteil“, Meldung zum Gesamtbetrag, Passend und Vorbereitung gesperrt. |
| Z07 Anbieter | R03 → Kassieren → Karte | Stripe Terminal ausgewählt, Karte manuell daneben. Gesamt und offener Betrag, Anbieterhinweis und Terminal starten, kein Zahlenblock. |
| Z08 Abschluss bar | Z02 → Zahlung vorbereiten | Dunkler Kopf „Zahlung abschließen“, gesicherter Vorgang, Artikel, Gesamt, Baranteil, Bargeld und grünes Rückgeld. Zahlung klären und Bargeld erhalten & buchen. |
| Z09 Karte offen | Z05 → Zahlung vorbereiten | Beträge wie Z05, externe Bestätigung leer, Buchen gesperrt, Zahlung klären erreichbar. |
| Z10 Karte bestätigt | Z09 → externe Zahlung im Demoablauf bestätigen | Grüne Bestätigung ersetzt Checkbox, Bargeld erhalten & buchen aktiv. |
| Z11 Aufhebung | Z09 → Zahlung klären | Warntext, Freigabe zur Erstattung leer, Zurück und gesperrtes Vorgang aufheben. |
| Z12 Abgleich | Sim R03 → Stripe Terminal, charge liefert unknown ohne Referenz → Mit Anbieter abgleichen | Gelber Warnhinweis vor erneuter Zahlung, Prüfnachweis und zwei Ergebnisoptionen, Übernahme gesperrt, Zurück. Siehe [Terminaltests](../tests/terminal.test.ts). |
| Z13 ★ Gebucht | V | Erfolg mit Nummer, Betrag und Rückgeld. Beleg und Küchenbon, leere neue Bestellung. |
| Z14 ★ Druckhinweis | Sim V mit geprüftem Gerät wie R03, receiptPrint direct, automatic always, printReceipt lehnt mit „Testdruck fehlgeschlagen“ ab | Schließbarer gelber Druckhinweis und separater Verkaufserfolg, Lade öffnen auch beim Beleg. |
| Z15 Manuelle Alternative | Z07 → Karte manuell | Aktive Auswahl wechselt auf Karte manuell. Externer Hinweis und Zahlung vorbereiten erscheinen. |
| H01 Gefiltert | V → Verlauf → V-1, heutiges Datum, Von 00:00, Bis 23:59, Betrag 7,80 → Suchen | Fünf beschriftete Felder (Beleg-Nr. auf 1 normalisiert), Suchen, Zurücksetzen, „Gefiltert“ mit Kriterien. Treffer zeigt Anton, Zeit, Artikel, Zahlung, Steuer, Kopie, Küchenbon und Stornieren. |
| H02 Suchfehler | H01 → Von 14:00, Bis 13:00 → Suchen | „Endzeit liegt vor der Anfangszeit.“ und „Bisherige Treffer“ mit 00:00–23:59, Schließen erreichbar. |
| H03 Storno | H01 → Stornieren → „Fehlbestellung“ | Rückzahlungsbetrag, Pflichtgrund, Abbrechen und rote Stornierung bestätigen. |
| H04 Erstattung | Z10 → buchen → Verlauf → Verkauf stornieren mit Grund „Test“ → Verlauf → Kartenerstattung bestätigen | Verknüpfte Gegenbuchung, Kartenbetrag 2,80 €, Prüfcheckbox, Abbrechen und gesperrtes Erstattung bestätigen. |

## Sortiment

| ID und Zustand | Stand und Weg | Sichtbares Ziel |
| --- | --- | --- |
| K01 Artikel | S → Sortiment → Speisen → Bosna → Artikelname fokussieren | Gruppen, Archiv und Artikel mit Auswahl, Anlegen, Verschieben und Sichtbarkeit. Vorschau, Symbol ändern, Archivieren, Name, Preis, Tastenbeschriftung, Gruppe, beide USt-Sätze. Aktionen, Schließen und Speichern im Kopf. |
| K02 Extras | K01 → zu Extras & Beilagen scrollen | Farbauswahl mit Haken, Extras mit Name, Aufpreis, Sortierung, Entfernen und + Extra. Bei vorhandenen Extras entfällt der Freipreisschalter. |
| K03 Symbol | K01 → Symbol ändern → Kaffee & Tee | Symbolraster, ausgewählte Illustration mit Haken und aktualisierte Vorschau, Abbrechen und Übernehmen. |
| K04 Freier Preis | S → Sortiment → Speisen → + Artikel → „Tagespreis“, 10 % → Freier Preis anhaken | „Bei Verkauf“ ersetzt das Festpreisfeld. Liste und Vorschau zeigen „Freier Preis“. Schalter neben Extras angehakt, Hinweis „Text und Preis werden beim Verkauf eingegeben.“ sichtbar, + Extra gesperrt, Speichern aktiv. |
| K05 Verwerfen | K04 → Schließen | Vorderster Bestätigungsdialog mit Weiter bearbeiten und rotem Verwerfen. |
| K06 Aktion leer | S → Sortiment → Aktionen → + Aktion | Neue Aktion links ausgewählt, Name und Preis rot markiert, Abbrechen aktiv, Preis aufteilen und Übernehmen sichtbar gesperrt. |
| K07 Aktion vollständig | K06 → Name „Mittagsmenü“, Taste „Menü“, Preis 7,00 → Bosna und Cola jeweils über + Komponente hinzufügen → Preis aufteilen → Farbe per Tab fokussieren | Gruppe, Farbe und Symbol als bündige Selects, Sichtbar an, Archiviert aus. Komponentenwahl, Aufteilen, 10 % zu 4,40 € und 20 % zu 2,60 €, je Betrag und Entfernen. Übernehmen aktiv. |
| K08 Gesperrter Artikel | B → Sortiment → Speisen → Bosna | Hinweis zur offenen Bestellung. Name, Preis, USt und Archivieren gedämpft, Beschriftung und Symbol weiter zugänglich. |
| K09 Preiswechsel | S → Sortiment → Getränke → Cola → Preis 2,9,0 → Freier Preis → zur Vorschau scrollen | Freier Preis ohne verdeckten Eingabefehler. Speichern und erneut öffnen. |
| K10 Mindestpreis | K07 vor dem Übernehmen → Preis 0,01 | Preis als ungültig markiert, mindestens 2 Cent für zwei Komponenten, Aufteilen und Übernehmen gesperrt. |
| K11 Beschriftung | K10 → Preis 7,00 → Taste mit 101 Ä füllen | Taste rot markiert, Hinweis auf 200 Byte, Übernehmen gesperrt. |

## Schicht, Bargeld und Berichte

Ab hier bedeutet **Betrieb** oben „Schicht“ öffnen. Gemeinsamer Rahmen mit Status, X, aktivem unterstrichenem Tab und Schließen. Mit Leitungsrechten bleiben Kartenterminal, Ersteinrichtung und Geräte in der Fußleiste. Einstellungen und Mitarbeiter sind eigene Tabs rechts von Datensicherung.

| ID und Zustand | Stand und Weg | Sichtbares Ziel |
| --- | --- | --- |
| S01 Geschlossen | D → Betrieb | Gelber Status, leeres Wechselgeldfeld, 100/150/200 €, Schicht eröffnen gesperrt, Münzliste und frühere Abschlüsse. |
| S02 Eröffnung | S01 → 100 € → Maus auf Schicht eröffnen | 100,00 rechtsbündig und aktive blaue Hauptaktion mit Überfahreffekt. |
| S03 Zählen | S01 → Münzliste → 100-€-Feld → 1 | Drei Spalten mit 15 Stückzahlen von 500 € bis 1 ct, Fokus beim Hunderter. Daneben Ganzzahlblock mit gesperrtem Komma, unten 100,00 €, Abbrechen und Übernehmen. |
| S04 Zählfehler | S03 → mit physischer Tastatur „x“ in ein Feld schreiben | „Stückzahlen prüfen“, Übernehmen gesperrt, Abbrechen erreichbar. |
| S05 Offen | V → Betrieb | Kassenstand und Kassensturz nebeneinander, Eröffnung 100 €, Barverkauf 7,80 €, Soll 107,80 €, Einlage oder Entnahme buchen, Schicht abschließen. |
| S06 Fehlbetrag | S05 → Schicht abschließen → Münzliste → einmal 100 € → Übernehmen | Ist 100 €, Fehlbetrag 7,80 € rot, Warnung, leere Prüfcheckbox, Abbrechen, Abschluss bestätigen gesperrt. |
| S07 Bestätigung | S06 → Ist auf 107,80 ändern → Checkbox anhaken | Ausgleich grün, Bestätigungstext lesbar, endgültige rote Aktion aktiv. |
| S08 Übergabe | S07 → Abschluss bestätigen | Ergebnis mit Soll, Ist und Differenz, Hinweis zum Ausstempeln, Schicht übergeben, neue Eröffnung und Historie mit Anton. |
| S09 Übernahme | S08 → Schicht übergeben → Berta → mit Test-PIN anmelden | Wieder im Schichtdialog, Wechselgeld 107,80 vorausgefüllt. Eröffnung bleibt eigener Schritt. |
| S10 Devisen zählen | Z04 → vorbereiten und bar buchen → Betrieb → Schicht abschließen | Eigene USD-Sollzeile und Eingabefeld für 10,00 USD neben EUR-Abgleich. Abschluss bis zur vollständigen Eingabe gesperrt. |
| S11 Entnahme ungültig | S → Betrieb → Kassenbewegung → 101 → Bankeinzahlung | Entnahme ausgewählt, Betrag über Soll rot erklärt, Grund, Vorgaben, Buchen gesperrt, rechts Anfangsbestand und Vorschau. |
| S12 Einlage | S → Betrieb → Kassenbewegung → Einlage → 5 → Münzrollen | Blaue Auswahl mit Symbol, Grund im Textfeld, Einlage buchen aktiv, daneben 100,00 → 105,00 €. |
| S13 Gebucht | S12 → Einlage buchen | Eröffnung und grüne Einlage mit Referenz in der Liste, aktuelles Soll 105,00 €, Formular zurückgesetzt. |
| S14 Ladenstatistik | Sim S, getShift liefert drawer mit total 2, withSale 1 und manual 1 → Betrieb | Unter der Öffnungszeit stehen beide Anteile der zwei Ladenöffnungen, die Beträge bleiben bündig. |
| B01 Tag | S08 → Tagesbericht | Datum Wien mit Pfeilen, Heute, Aktualisieren, CSV exportieren, Tag aktiv, Woche, Monat, Jahr, Zeitraum. Alle Bediener, Druck von Kassenbericht, Gruppenprüfung und SCH-1. |
| B02 Woche | B01 → Woche → Anton wählen → Aktualisieren | Woche ausgewählt, Bediener sichtbar, Auswertung für Anton, Bedienertabelle und Zusammenfassung ohne Einzelbuchungen. |
| B03 Eigener Zeitraum | B01 → Zeitraum → Von gestern, Bis heute → Anzeigen | Zwei gleich hohe Datumsfelder mit Anzeigen, umgebrochene Druckaktionen, Ergebnis mit beiden Grenzen. |
| B04 Datumsfehler | B03 → Von heute, Bis gestern | „Bitte das Enddatum prüfen.“ und geladener Zeitraum aus B03 sichtbar. Anzeigen, CSV und Druck gesperrt. |
| B05 Gruppen | A → Menü und Tagespreis „Suppe“ 3,50 → bar passend buchen → Betrieb → Tagesbericht → Warengruppen | Tabellen für Warengruppen, Artikel, Aktionen und freie Artikel. Rechtsbündige Mengen und Beträge, Menü 7,00 €, Suppe 3,50 €. |
| B06 Details | B01 → nach unten zu den Belegen | Kennzahlen und Prüfergebnis oberhalb, Belegzeile mit Kopie, Ladenstatistik, Eröffnung und Journal. |
| B07 Monatswahl | B01 → Zeitraum → Von 01.01.2027 → Monat | Monat hervorgehoben, Zeitraum vom ersten bis zum letzten Monatstag. |
| B08 Jahreswahl | B01 → Jahr | Jahr hervorgehoben, Zusammenfassung vom 1. Januar bis 31. Dezember. |
| B09 Leerer Start | B07 → Heute → Zeitraum → Von leeren → Woche | Ausgehend vom 22. Dezember wird die Woche vom 21. bis 27. Dezember geladen. Ausgabe freigegeben. |

## Einstellungen und Personal

**Optionen** steht für Betrieb → Einstellungen, **Team** für Betrieb → Mitarbeiter. Vor dem nächsten unabhängigen Fall die Testeinstellungen zurücksetzen, insbesondere Ausgabe und Tastatur.

| ID und Zustand | Stand und Weg | Sichtbares Ziel |
| --- | --- | --- |
| E01 Belegkopf | D → Betrieb → Belegkopf → „Stand West“, „Testweg 1“, „DEMO-1“ eintragen → Anschrift fokussieren | Zentrierte Karte mit Betriebsname, Anschrift, Kassennummer, Hinweis und Belegkopf speichern. |
| E02 Standard | D → Optionen | Automatisch ausgewählt neben Immer und Aus. Leere Fremdwährungskarte mit Kurshinweis, + Währung, Währungen speichern. |
| E03 Tastatur an | E02 → Immer | Immer gewählt, Speichernachricht im Dialogkopf, benachbarte Tasten neutral. |
| E04 Währung | X → Optionen → Kurs fokussieren | Code, Name, Kurs, Aktiv und Entfernen in fluchtender Zeile, 0,9200 vollständig sichtbar, Hinzufügen und Speichern getrennt. |
| E05 Ungültiger Kurs | E04 → Kurs 0 | Prüfhinweis, Währungen speichern gesperrt. |
| E06 Druckdialog | D → Optionen → Bondruck | Ausgabe „Druckdialog“ und Bondruck speichern, bedingte Felder ausgeblendet. |
| E07 Betrag | E06 → Direkt (Windows) → Kundenbeleg „Ab Betrag“ → 10,00 → Küchenbon „Bei jedem Verkauf“ | Drei Selects mit lesbaren Werten, Betragsfeld mit Euro-Label, Bondruck speichern aktiv. |
| E08 Zahlungsart leer | E06 → Direkt (Windows) → Nach Zahlungsart | Bar und Karte leer und rot markiert, keine Betragszeile, Küchenbon „Nie automatisch“, Speichern gesperrt. |
| E09 Zahlungsart gewählt | E08 → Bar anhaken → Küchenbon per Tab fokussieren | Bar markiert, Karte frei, Fokus am Select, Bondruck speichern aktiv. |
| E10 Belegkopf gesperrt | Sim F04 → Belegkopf | Hinweis zum Startbeleg, alle drei gespeicherten Werte und Speichern sichtbar gesperrt. |
| E11 Speichern läuft | Sim E02 → Immer, Antwort von settings.save bis nach der Aufnahme zurückhalten | Tastaturwahl und Schließen vorübergehend gesperrt, keine Erfolgsmeldung. |
| P01 Erster Eintrag | D → Team → + Mitarbeiter | Name leer, Rolle Leitung gesperrt, optionale PIN, Aktiv markiert, Speichern gesperrt und Abbrechen. |
| P02 Bearbeiten | M → Team → Berta → PIN entfernen anhaken | Personen mit Rollen und Inaktiv-Markierung, + Mitarbeiter, Rolle als Select, PIN deaktiviert, beide Häkchen, Abbrechen vor Speichern. |
| P03 Bedienerwahl | M → Anton in der Kopfleiste | Dialog mit Anton, Abwesend, Kommen, zwei aktiven Personen und Schließen. Emil fehlt. |
| P04 PIN | P03 → Berta → zwei Testziffern antippen | Maskierter Fokus, Zahlenblock ohne Kommafunktion, Anmelden gesperrt und Schließen erreichbar. |
| P05 Berechtigung | P04 → Anmeldung abschließen → Team | Leitungshinweis, gesperrte Personenliste, eigene Arbeitszeit, keine Verwaltungsaktionen. |
| P06 Dienst | T → Anton | Anwesend, Pause und Gehen getrennt von Personenwechsel und Schließen. |
| P07 Pause | P06 → Pause | In Pause und Pause Ende, Bedienerauswahl bleibt offen. |
| P08 Arbeitszeit | P07 → Pause Ende → Gehen → Schließen → Team → Arbeitszeit | Mitarbeiterwahl, Von/Bis, Aktualisieren, CSV exportieren, Arbeits- und Pausensumme, Einträge mit Korrigieren. |
| P09 Korrektur | P08 → Kommen-Zeile → Korrigieren | Datum, Wiener Zeit, leerer Grund und gesperrtes Korrektur speichern direkt am Eintrag. |
| P10 Doppelte Stunde | P09 → Datum 25.10.2026, Wiener Zeit 02:30, Grund „Test“ → Winterzeit wählen | Zusatzwahl Sommerzeit/Winterzeit mit Label „Zeitumstellung“ fügt sich in die Feldreihe, Speichern sichtbar. Entwurf offen lassen. |
| P11 Eindeutige Zeit | P10 → nur Datum auf 26.10.2026 ändern | 02:30 und Grund bleiben sichtbar. Die Wahl der Zeitumstellung entfällt und Korrektur speichern ist aktiv. |

## Einrichtung, Geräte, Fiskalbetrieb und Wiederherstellung

Testantworten für Sim nach [Geräteauswahl](../tests/devices-panel.test.ts), [Fiskalstatus](../tests/fiscal-panel.test.ts), [Sicherungsprüfung](../tests/recovery-panel.test.ts) und [Startprüfung](../tests/continuity-gate.test.ts) verwenden. Produktionsstatus nur simulieren. Keine Schlüssel anzeigen oder Freigabe, Stilllegung und Wiederherstellung ausführen.

| ID und Zustand | Stand und Weg | Sichtbares Ziel |
| --- | --- | --- |
| G01 Willkommen | Neues Desktop-Profil vor D, Ersteinrichtung geöffnet lassen | Fortschritt, fünf Schritte mit Status, Demo-Hinweis, Betriebsdaten ausgewählt, Belegkopf öffnen, Link zur Wiederherstellung, Schließen. |
| G02 Geräteschritt | D → Betrieb → Ersteinrichtung → Drucker und Kassenlade | Aktiver Schritt neben der Aufgabenkarte, Gerätetest öffnen, Fortschritt und Ausgang. |
| G03 Geräte leer | Sim D, listPrinters liefert leere Liste, kein Gerät gespeichert → Betrieb → Geräte | Vollflächige Ansicht, Liste aktualisieren, kein Drucker, Lade-Checkbox, Speichern und Tests gesperrt, Schließen. |
| G04 Geräteauswahl | Sim D, Liste „Test 1“, „Test 2“ → Betrieb → Geräte → Test 1 → Lade anhaken | Ausgewählte Druckertaste deutlich markiert, Verwerfen und Speichern, gestufte Tests darunter. |
| G05 Testbon | G04 → Speichern → Testbon drucken, Testantwort erfolgreich | Nicht gedruckt und Ausdruck vollständig zusammen, Ladentest wartet. |
| G06 Lade | G05 → Ausdruck vollständig → Lade öffnen, Testantwort erfolgreich | Bestätigter Bon grün, Nicht geöffnet und Lade ist offen zusammen. |
| G07 Terminal | D → Betrieb → Kartenterminal | Manuell aktiv, SumUp, Stripe Terminal, Worldline und hobex als Anbietergruppe, Anleitung, Schließen und Speichern. |
| G08 Cloud | G07 → Stripe Terminal → Neues Lesegerät koppeln ausklappen | Händlerkennung, Lesegerät-ID, Standort-ID und Kopplungscode leer, Testumgebung frei. Koppeln, Verbindung testen und Speichern gesperrt. |
| G09 Lokal | G07 → Worldline | Terminal-ID, ZVT-Adresse und Port, gelber Warntext über unbestätigter Checkbox, Test und Speichern gesperrt. |
| F01 Einrichtung | D → Betrieb → RKSV | Status mit Neu laden, sechs Schritte, Betriebsname, Steuernummer oder UID, Anschrift, Kassen-ID, Speichern und weiter. Folgeschritte gesperrt. |
| F02 Fehler | Sim F01 mit gespeicherten Betriebsdaten (Stand West, Testweg 1, 12-345/6789, DEMO-1) ohne Startbeleg → Betriebsdaten & Kassen-ID erneut öffnen → Steuernummer „x“ → Speichern und weiter | Inlinefehler am Feld, Änderungen verwerfen und Hauptaktion zugänglich. |
| F03 PIN fehlt | Sim S, fiscal.status wie production mit Startbeleg, signer.optionId atrust, cardPin.configured false, ohne Ausfall → Karten-PIN eingeben | Warnkarte, leeres maskiertes Feld, Längenhinweis und gesperrtes PIN speichern und prüfen. |
| F04 Laufender Betrieb | Sim S mit Produktionsstatus wie F03, konfigurierter PIN, registerId DEMO-1, findSpecial und ohne fällige Belege → Betrieb → RKSV | Status, Sonderbelegsuche, Öffnen und Startbeleg, Übersicht, Sonderbelegaktionen und DEP-Export. |
| F05 Ausfall | Sim F04 ab Kassenansicht mit outage seit 19.12.2026 10 Uhr Wien, Ursache „Leser offline“, drei unsignierte Belege → Ausfall & Wiederherstellung | Ausfallbeginn und Dauer, Ursache, Warnung, Wiederherstellen & Sammelbeleg erstellen. |
| W01 Sicherung | B → Betrieb → Datensicherung → zu den Formularen scrollen | Zielpfad und zwei Passwortfelder, Warnung zur offenen Bestellung mit Checkbox, Sicherung erstellen. Daneben Sicherungsdatei, Passwort und gesperrtes Sicherung prüfen. |
| W02 Wiederherstellung | Sim D → Betrieb → Datensicherung → Testdateipfad und maskiertes Testpasswort → Sicherung prüfen mit gültiger BackupSummary für DEMO-1 → Prüfhinweis anhaken → Wiederherstellen … | Geprüfte Daten mit Zeitpunkt und Belegstand, Zurück, Warnung und letzte Rückfrage mit Abbrechen und rotem Jetzt wiederherstellen. |
| W03 Start gesperrt | Sim ContinuityGate beim Start mit continuity-Antwort mode hold, hold transfer, evidence lastReceipt, fiscalReceipts 3 | Kontinuität prüfen, QR-Textfeld leer, unabhängige Bestätigung frei, Freigabe gesperrt. |
| W04 ★ Abgleich nötig | Sim wie blocked-full aus recovery-layout.py, Buchung mit Speicherfehler abschließen | „Buchungsstatus ungeklärt“, Positionen, Summe, Zahlungsart und Schritte im Rollbereich. Erneut prüfen bleibt fest erreichbar. |
| W05 ★ Wiederanlauf | Sim wie recovered-plain aus recovery-layout.py, recoverCheckout liefert bestätigten Verkauf 128 | Gesperrte Kasse, Status und Hilfe, Kopie, Küchenbon, Neue Bestellung. Hauptaktion auch nach Scrollen erreichbar. |
| W06 Reservierung | [Zwei Starts im selben Profil](#w06-mit-zwei-starts-im-selben-profil) → im ersten Fenster Z09 unbestätigt schließen → im zweiten Fenster vor jeder Eingabe aufnehmen | „Zahlung abgleichen“, Warnung vor Doppelzahlung, 2,80 € Karte und 5,00 € bar, externe Bestätigung leer, Zahlung klären aktiv, Buchung gesperrt. |

## Belege und Eingabehilfen

| ID und Zustand | Stand und Weg | Sichtbares Ziel |
| --- | --- | --- |
| Q01 Original | V → Beleg | Helles Dialogfenster mit weißem Papier (340 px), Demo-Markierung, Betrieb, Bediener Anton, Positionen, Summe, Barzahlung, Rückgeld und USt. Schließen und Beleg drucken außerhalb der Rollfläche. |
| Q02 Druckprüfung | Q01 → Beleg drucken → Systemdialog abbrechen | Rückfrage mit Nicht gedruckt und Ausdruck vollständig, X gesperrt. |
| Q03 Kopie | H01 → Kopie | KOPIE auf dem Papier, Schließen und Kopie drucken. |
| Q04 Küche | H01 → Küchenbon | Küchenbon als Nachdruck, Warnung vor Doppelbestellung, Positionen ohne Preise, Schließen und Nachdruck drucken. |
| Q05 Fremdwährung | Z04 → vorbereiten → bar buchen → Beleg → Zahlung | 10,00 USD, gespeicherter Kurs und EUR-Rückgeld innerhalb der Papierbreite. |
| Q06 Aktionsbeleg | A → Menü → bar passend buchen → Beleg | Mittagsmenü über den Komponenten, Preise und beide Steuerzeilen lesbar. |
| I01 Text | E03 → Belegkopf → Betriebsname anklicken → Umschalt | Fokus und Text oberhalb des Docks. QWERTZ mit Umlauten, Umschalt markiert, 123 ?!, Leertaste, Rücktaste, Enter und Fertig. |
| I02 Zeichen | I01 → 123 ?! | Ziffern, Euro und Sonderzeichen, ABC und Fertig, aktives Feld bleibt sichtbar. |
| I03 Dezimal | E03 → Tab Schicht → Wechselgeld fokussieren → 5,00 tippen | Ein angedockter Zahlenblock in vier Spalten, Komma, C, Rücktaste, breite 0 und 00, Fertig. |
| I04 Datum ungültig | E03 → Dialog schließen → Verlauf → Datum fokussieren → 31022026 → Fertig | TTMMJJJJ, Ziffern und „Eingabe prüfen“ bleiben sichtbar, Komma gesperrt. |
| I05 Zeit | Wie I04, stattdessen Von fokussieren → 0930 | HHMM, vier Ziffern, Ganzzahlblock und Fertig vor der Übernahme. |
| I06 Eingebettet | B → Optionen → Immer → Schließen → Kassieren → Bargeld fokussieren → Taste 1 gedrückt halten | Nur der eingebaute Block neben dem Feld, Druckfläche hervorgehoben. Beim Loslassen genau eine Eingabe. |
| I07 Aus | E02 → Aus → Belegkopf → Betriebsname per Touch antippen | Feld fokussiert, kein Dock, Dialog in Normalposition. |

### Hinweise zur Abnahme

Für den direkten Vergleich mit den Referenzen auch E04/E07/E09, P02/P09 und S03 prüfen. Vorhandene Layoutprüfungen für [Katalog](../tests/desktop/catalog-layout.py) und [Beleg](../tests/desktop/receipt-layout.py) ergänzen die Bildprüfung.

Bei W05 prüft [recovery-layout.py](../tests/desktop/recovery-layout.py) die Taste „Neue Bestellung“ in der Aktionsgruppe vor und nach dem Scrollen. Die dortige Zwischengröße 1024×720 ersetzt die Aufnahme bei 1024×768 nicht.
