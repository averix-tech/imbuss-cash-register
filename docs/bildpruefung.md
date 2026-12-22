# Bildprüfung der Bedienelemente

<a id="nachpruefung"></a>

## Nachprüfung · Phase 5

### Zweite Prüfung nach dem Bedienrundgang

Die sieben Rückmeldungen ergänzen die Bildprüfung um Übergänge zwischen Zuständen. [Reproduktionswege](bedienelemente.md) und [Aufnahmeskript](../tests/desktop/capture/scenarios.mjs) enthalten die Gegenproben. Bei den Berichten gilt das zuletzt geladene Berichtsdatum als Bezug für eine feste Zeitspanne, wenn im Entwurf kein gültiger Start steht.

| Rückmeldung | Gegenprobe im neuen Bilderstand |
| --- | --- |
| f-mxyoza8eknqc | B07 und B09 · Mit Startdatum in der Zukunft lädt „Monat“ den Dezember. Nach Leeren von „Von“ lädt „Woche“ den 21.–27.12. Die Ausgabe des alten Berichts bleibt während des Ladens gesperrt. |
| f-mxyoza8esgqk | B02 · „Aktualisieren“ verwendet wieder die gewählte Woche und Anton. Die Auswahl und die Überschrift bleiben erhalten. |
| f-mxyoza8edanh | K09 · Cola mit der Eingabe „2,9,0“ auf freien Preis umgestellt, gespeichert und erneut geöffnet. Der ungültige Text wurde verworfen. |
| f-mxyoza8eccsk | P10/P11 · Nach Auswahl der Winterzeit am 25.10.2026 nur den Tag auf den 26.10. geändert. Die Uhrzeit 02:30 und der Grund bleiben erhalten, die Korrektur ist freigegeben. |
| f-mxyoza8e17l7 | R16 · „Bediener wählen“ ist mit aktiver Ladenfunktion in allen drei Fenstergrößen vollständig lesbar. R03 zeigt die Kopfleiste nach der Auswahl. |
| f-mxyoza8evuou | K10/K07 · Bei 1 Cent für zwei Komponenten sind Aufteilen und Übernehmen gesperrt. Die Meldung nennt 2 Cent als Minimum. Bei 7,00 € ergeben sich wieder 4,40 € und 2,60 €. |
| f-mxyoza8e57w3 | K11 · Bei 101 Ä ist das Feld „Taste“ rot markiert. Die Meldung nennt die Grenze von 200 Byte. Bei 100 Ä ist die Beschriftung zulässig. |

### Erste Prüfung der Korrekturen

22.12.2026 · Die 7 großen und 16 kleinen Befunde wurden korrigiert und erneut aufgenommen. Die [Einzelwertung](#einzelwertung) unten dokumentiert den **Ausgangsstand**. Die Kennungen in der folgenden Tabelle führen über den [lokalen Galerieindex](../tests/desktop/README.md#aufnahmen-der-bedienelemente) zu den neuen Aufnahmen, etwa `index.html#H02`.

| Befund | Nachprüfung und Ergebnis |
| --- | --- |
| M1 | K04/K05 · Artikelliste und Vorschau zeigen „Freier Preis“. Das gilt auch in der Symbolwahl. Der interne Centwert bleibt unverändert. |
| M2 | R03/R04/Z14 · Bei 1366×768 ist Anton vollständig lesbar. Die Kopfleiste hat kleinere Zwischenräume. Lade und Uhr bleiben sichtbar. |
| M3 | F01/F02/F04/F05 · Die helle Taste zum Neuladen misst 48×48 px. |
| M4 | Q01/Q02 · Bei der Druckprüfung ist das gesperrte X gedämpft. Beide Antworten bleiben verfügbar. |
| M5 | Z12 · Die gelbe Warnung vor erneuter Zahlung steht einmal über der Prüfanleitung. Nachweis und Auswahl bleiben erforderlich. |
| M6 | H01/H02 · Neben dem Zeitfehler nennt „Bisherige Treffer“ die angewandten Kriterien einschließlich 00:00–23:59. Die Aktionen gelten weiter für genau diese Treffer. |
| M7 | B03/B04 · Der geladene Zeitraum bleibt sichtbar. Bei vertauschten Grenzen sind Anzeigen, Druck und CSV gesperrt. Ein geänderter gültiger Zeitraum erfordert zuerst „Anzeigen“. |
| N1, N14 | K06/K07 · Name und Preis sind bei Fehlern rot markiert. „Preis aufteilen“ erfordert einen gültigen Preis und mindestens zwei Komponenten. Hinzufügen bleibt möglich. |
| N2, N10 | R05–R11 · Reguläre Felder und Aktionen sind mindestens 52 px hoch. Der Rabatt steht rechts, bei 9,00 € auf 7,80 € mit Fehlerfarbe und getrenntem Fokusring. |
| N3 | G05/G06 · Beim Testdruck verschwindet die vorherige Druckaufforderung. |
| N4 | B01–B08 · Mengen, Beträge und ihre Spaltenköpfe sind rechtsbündig, Namen linksbündig. |
| N5, N6 | H01/H02/I04/I05 · Name und Zeit stehen mit Abstand auf gleicher Höhe. Die Filter haben 0,86 rem große Labels und 4 px Abstand. |
| N7 | B02/P10 · „Bediener“ und „Zeitumstellung“ bleiben über der Auswahl sichtbar. |
| N8 | P01/P02 · Abbrechen steht vor Speichern, auch in der Tab-Reihenfolge. |
| N9 | K01/K04/K08 · Bei 940×640 passen Käsekrainer und Tagespreis in eine Zeile der Liste. Die Zeilenaktionen behalten ihre Größe. |
| N11 | S08/S09/S13/E03 · Die Ergebnisanzeige ersetzt die doppelte Abschlussmeldung. Differenzfarben bleiben erhalten. Erfolge erscheinen grün, Informationen wie ein abgebrochener Export blau. |
| N12 | S07/S10/S12/E01/E10/I07/W01 · Weniger Leerraum bei geringer Fensterhöhe. Die Aufnahme prüft die vollständige Sichtbarkeit der Abschluss-, Buchungs- und Speicheraktionen. |
| N13, N16 | G08/G09 · 12 px Abstand zwischen den Kopplungsfeldern. Die gelbe Warnung zu Port 20007 steht über der unbestätigten Checkbox. |
| N15 | E08/E09 · Leere Zahlungsartenauswahl rot markiert, gewählte Zahlungsart blau, Fokus separat sichtbar. |

**Grenzen.** Lange Listen und Dialoge behalten innere Rollbereiche, darunter „Zurück“ bei Z12 am kleinsten Fenster. Sehr lange Bedienernamen dürfen weiterhin gekürzt werden. Das [Prüfprotokoll](../tests/desktop/capture/README.md) beschreibt Umgebung und Gegenproben. Windows, echte Zahlungsterminals und Drucker wurden nicht geprüft.

## Ausgangsstand · Phase 4

22.12.2026 · Phase 4 · Oberfläche `3c1b0e8`, Aufnahmestand `e5fce7a` einschließlich der korrigierten Hauptbilder F02 und R14.

[Zielbilder und Bedienwege](bedienelemente.md) · [Aufnahmen wiederholen](../tests/desktop/README.md#aufnahmen-der-bedienelemente) · [Einzelwertung](#einzelwertung)

**0 blocking** · **7 major** · **16 minor**

Alle benötigten Aktionen blieben erreichbar. Für Phase 5 haben die Warnung vor Doppelzahlung und die weiterhin aktiven Aktionen für frühere Such- und Berichtsergebnisse Vorrang. Die Reihenfolge der Tabellenzeilen gibt die empfohlene Prüfreihenfolge an. Die Nummern bleiben für die Nachprüfung stabil. Die Oberfläche bleibt in dieser Phase unverändert.

## Priorität 1 · major

| Nr. | Ansicht, Zustand und Bauteil | Beobachtung | Erwartung und Vergleich | Beispielbild |
| --- | --- | --- | --- | --- |
| M5 | Zahlung Z12, Abgleich bei unbekanntem Status · TerminalCharge | „Status unklar. Keine weitere Zahlung anfordern.“ und die Wiederholung „Status unbekannt“ stehen als gewöhnlicher dunkler Text direkt vor der Prüfanleitung. Die Vorsichtsmaßnahme gegen eine Doppelzahlung geht darin unter. | Wie W06 die Warnung vor einer weiteren Zahlung einmal auf gelbem Grund vor der Anleitung hervorheben. Nachweis, Ergebniswahl und gesperrte Übernahme beibehalten. | `Z12-940x640.png`, `Z12-940x640-unten.png`, `Z12-1024x768.png` |
| M6 | Verlauf H02, fehlgeschlagene Suche · SalesHistory | Bei 14:00–13:00 ersetzt der Zeitfehler die Zeile „Gefiltert“ aus H01. Verkauf Nr. 1 um 11:50 bleibt mit aktiven Tasten „Kopie“, „Küchenbon“ und „Stornieren“ stehen. Die Zugehörigkeit zur vorigen Suche ist unklar. | Neben dem Fehler die zuletzt angewandten Filter wie in H01 ausdrücklich den Treffern zuordnen oder die Trefferaktionen bis zu einer gültigen Suche sperren. Schließen und Korrektur bleiben möglich. | `H02-940x640-unten.png`, `H02-1024x768.png` |
| M7 | Berichte B04, ungültiger Zeitraum · ReportTools und DailyReportPanel | Von 22.12. bis 21.12.2026 ist ungültig. Trotz rotem Enddatum bleibt „Anzeigen“ blau und ohne Wirkung. CSV-Export und beide Druckaktionen bleiben aktiv. Erst weiter unten nennt der Bericht den zuvor geladenen Zeitraum 21.–22.12.2026 aus B03. | „Anzeigen“ bei ungültigen Grenzen sichtbar sperren. Entwurf und geladenen Bericht klar trennen. Den gültigen Zeitraum direkt bei Ergebnissen und Ausgabeaktionen ausweisen oder die Ausgabe bis zum gültigen Neuladen sperren. | `B04-940x640.png`, `B04-1024x768.png`, `B04-1024x768-unten1.png` |
| M1 | Sortiment K04, freier Preis · CatalogManager | „Tagespreis“ steht mit **€ 0,01** in der Liste und oben in der Vorschau, obwohl das Formular „Bei Verkauf“ zeigt. Der interne Ersatzwert ist auch hinter K05 erkennbar. | Liste und Vorschau sollen wie die Artikeltaste in R14 den freien Preis kennzeichnen. Keine Änderung der Preisberechnung. | `K04-940x640-oben.png`, `K04-1024x768.png` |
| M2 | Kasse R03/R04 und Z14, vollständige Kopfleiste · OperatorSwitch | Bei **1366×768** steht „Ant…“ im 74 px breiten Bedienerknopf. Der Name ist kürzer als viele reale Namen und besonders beim Bedienerwechsel wichtig. | „Anton“ wie in R03 bei 940 und 1024 vollständig zeigen. Datum, Uhr und Lade erreichbar halten. | `R03-1366x768.png`, `R04-1366x768-oben.png`, `Z14-1366x768.png` |
| M3 | RKSV F01–F05, Statuszeile · FiscalPanel | „Status neu laden“ wirkt wie ein grauer Systemknopf mit eckigem Rand. Die Trefferfläche misst **36×31 px**, kleiner als selbst eine kompakte Listenaktion. | Wie das X im selben Dialog eine 46–48 px große Symboltaste mit hellem Grund, feinem Rand und 12 px Radius. | `F01-940x640.png`, `F04-1024x768.png` |
| M4 | Belege Q02, Druckprüfung · ReceiptDialog | Das X ist gesperrt, sieht aber genauso aus wie das bedienbare X in Q01. Beide haben volle Deckkraft und dieselbe Fläche und Kontur. | Sperre wie am X in E11 durch Dämpfung kenntlich machen. Beide Antworttasten bleiben aktiv, Papier unverändert. | `Q02-940x640.png`, `Q02-1024x768-unten.png` |

## Priorität 2 · minor

| Nr. | Ansicht, Zustand und Bauteil | Beobachtung | Erwartung und Vergleich | Beispielbild |
| --- | --- | --- | --- | --- |
| N13 | Kartenterminal G09, Worldline · TerminalSettings | Der Warnsatz zur unverschlüsselten Passwortübertragung über Port 20007 ist Teil der gewöhnlichen Beschriftung der Checkbox. Der blaue Einrichtungshinweis darüber fällt stärker auf. | Wie bei W01 die Warnung gelb und getrennt von der Bestätigung hervorheben. Die Checkbox bleibt leer, Test und Speichern bleiben gesperrt. | `G09-940x640.png`, `G09-1024x768.png` |
| N14 | Sortiment K06, leere Aktion · OffersEditor | Bei 0,00 € und ohne Komponenten sieht „Preis aufteilen“ ebenso aktiv aus wie „+ Komponente“. Antippen lässt das Formular unverändert. | „Preis aufteilen“ gedämpft und gesperrt darstellen, bis Preis und Komponenten eine Aufteilung wie in K07 erlauben. Hinzufügen bleibt aktiv. | `K06-940x640.png`, `K06-1024x768.png` |
| N15 | Bondruck E08, „Nach Zahlungsart“ ohne Auswahl · PrintSettings | Der Fehlertext ist rot und Speichern gedämpft. Bar und Karte behalten neutrale Ränder auf Weiß. Der ungültigen Gruppe fehlt die Markierung. | Die Gruppe wie das ungültige Feld in E05 mit rotem Rand und hellroter Fläche (`#fff6f5`) markieren. Nach gültiger Wahl die blaue Auswahl und den separaten Fokus wie in E09 zeigen. | `E08-940x640.png`, `E08-1024x768.png` |
| N1 | Sortiment K06, neue Aktion · OffersEditor | „Aktion darf nicht leer sein“ bezieht sich auf den Namen. Nur der ebenfalls ungültige Preis ist rot, das Namensfeld bleibt neutral. | Wie F02 die gemeldete Eingabe durch roten Rand und hellrote Fläche zuordnen. Übernehmen bleibt gesperrt. | `K06-940x640.png`, `K06-1024x768.png` |
| N2 | Kasse R07, Euro-Rabatt · OrderOptions | „9,00“ steht links, weit vom € entfernt. Trotz Fehlertext bleibt der Feldhintergrund neutral. | Betrag wie R13 rechts ausrichten, Fehler wie Z06 auch bei blauem Fokus am Feld markieren. | `R07-940x640.png`, `R07-1024x768.png` |
| N3 | Geräte G05/G06, Testbon und Lade · DevicesPanel | Links fordert „Jetzt den Testbon drucken“ weiterhin zum Druck auf. Rechts wartet bereits die Rückfrage oder der Bon ist bestätigt und die Lade wird geprüft. | Nach dem Druck nur den aktuellen Prüfschritt hervorheben. Die grüne Speicherbestätigung darf bestehen bleiben. | `G05-940x640.png`, `G06-1024x768.png` |
| N4 | Berichte B01–B08 · ReportTools | Mengen, Umsatz und Stornowerte samt Kopf stehen in Bediener-, Gruppen-, Artikel-, Aktions- und Freipreistabellen links. Besonders deutlich bei „Mittagsmenü“ und „Suppe“. | Numerische Spalten wie im Journal B06 und der USt-Tabelle rechtsbündig setzen. Namen links lassen. | `B05-940x640.png`, `B01-1024x768.png` |
| N5 | Verlauf H01/H02, Treffer · SalesHistory | Zwischen „Anton“ und Uhrsymbol liegen 0 px. Die Zeitzeile beginnt 3 px höher als der Bedienername. | Gemeinsame Grundlinie und sichtbarer Abstand wie zwischen Uhr und Zeit. Zusammengehörige Angaben bei Bedarf als Gruppe umbrechen. | `H01-940x640.png`, `H02-1024x768.png` |
| N6 | Verlauf H01/H02 und Dock I04/I05 · SalesHistory | Die fünf Filterlabels messen 12,8 px bei 3 px Abstand zum Feld. Sie sind kleiner und stehen enger als die Datumslabels im Bericht. | Wie B01 und P08 etwa 13,8–14,4 px mit 4–6 px Abstand. Die 52 px hohen Felder und deren gemeinsame Unterkante beibehalten. | `H01-1024x768.png`, `I04-940x640.png` |
| N7 | Berichte B01–B04 und B06–B08, Bedienerfilter · ReportTools sowie Personal P10, doppelte Stunde · TimePanel | Die Selects haben nur zugängliche Namen. Nach der Wahl zeigt B02 allein „Anton“ und P10 allein „Winterzeit“. Auch „Alle Bediener“ ist ein wechselnder Wert. | Wie über der Mitarbeiterwahl in P08 die Beschriftung „Bediener“ bzw. „Zeitumstellung“ dauerhaft über dem Feld zeigen. Fokus und bündige Unterkanten erhalten. Der Umbruch der Speicheraktion in P10 bei 940 ist in Ordnung. | `B02-940x640.png`, `B02-1024x768.png`, `P10-940x640.png`, `P10-1024x768.png` |
| N8 | Personal P01/P02, Anlegen und Bearbeiten · StaffPanel | „Speichern“ links, „Abbrechen“ rechts. Damit liegt der Abbruch an der gewohnten Stelle der Bestätigung. | In der Aktionsgruppe wie K07 und S03 die Nebenaktion links, die primäre rechts anordnen. Die blaue Auswahl der Person bleibt eigenständig. | `P01-940x640.png`, `P02-1024x768.png` |
| N9 | Sortiment K01/K02/K04/K05/K08, Artikelliste · CatalogManager | Bei 940×640 bleiben etwa 73 px Textbreite. „Käsekrai“ und „ner“ sowie „Tagespre“ und „is“ stehen auf getrennten Zeilen. | Für die kurzen Standardnamen Platz wie bei 1024 schaffen, bei langen Namen zuerst Wortgrenzen nutzen. Die 40×42 px großen Zeilenaktionen erhalten. | `K01-940x640.png`, `K04-940x640.png` |
| N10 | Kasse R05–R11, Dialogaktionen · LineEditor, OrderOptions, ParkedOrders | Die Aktionen in der Fußzeile messen 50 px, ebenso das Namensfeld und „Bestellung parken“. Die Rabattfelder messen 48 px. | Wie im Freipreisdialog R12 mindestens 52 px für reguläre Aktionen und einzeilige Formularfelder. Den kompakten Katalog und Zahlungsdialog getrennt behandeln. | `R05-940x640.png`, `R08-1024x768.png` |
| N11 | Betrieb S08/S09/S13 und E03, Rückmeldung · OperationsDialog | Erfolgreicher Schichtabschluss, Einlage und gespeicherte Einstellungen erscheinen im hellblauen Infobanner. In S08 steht dieselbe Erfolgsaussage direkt darunter grün. | Erfolg wie in Z13 grün markieren, Information hellblau lassen. Bei der Übernahme S09 sollte die alte Abschlussmeldung die nächste Eröffnung nicht dominieren. | `S08-940x640.png`, `E03-1024x768.png` |
| N12 | Betrieb S07/S10/S12, E01/E10/I07 und W01 · Schicht, Bewegung, Belegkopf und Datensicherung (RecoveryPanel) | Bei 940×640 schneidet die feste Fußleiste die bereits sichtbare Aktionsreihe an. Von „Belegkopf speichern“ sind nur 28 der 52 px über der Leiste sichtbar. Von „Sicherung erstellen“ sieht man nur den oberen blauen Rand. Auch „Abschluss bestätigen“ und „Einlage buchen“ sind teilweise verdeckt. | Wenn die Aktion erscheint, die ganze Reihe über der Leiste sichtbar machen. Jeweils im Bild `-unten` vollständig erreichbar. Kein dauerhafter Verlust der Bedienung. | `S07-940x640.png`, `S12-940x640.png`, `E01-940x640.png`, `W01-940x640.png` |
| N16 | Kartenterminal G08, geöffnete Stripe-Kopplung · TerminalSettings | „Kopplungscode vom Lesegerät“ steht nur 2 px unter dem Feld „Standort-ID“. Die Beschriftung wirkt dem vorigen Feld zugeordnet. | Wie in E01 Feldgruppen klar trennen. Zwischen den Feldern 10–12 px lassen, zwischen Beschriftung und zugehöriger Eingabe 4–6 px. | `G08-940x640-unten.png`, `G08-1024x768.png`, `G08-1024x768-unten.png` |

## Abgleich und bewusste Ausnahmen

- **Referenzen.** R02 für die Reihenfolge der Kassenaktionen, K01 für den kompakten Editor, S01 für reguläre Formulare. K07 trifft die Katalogmaße mit 48 px Höhe, 12 px Radius und Gewicht 750 auf „Übernehmen“. Die Selects in E07 und E09 schließen wie E04, P02 und P09 bündig mit den 52-px-Feldern ab. DM Sans, 24–26 px große Häkchen und rechtsbündige Beträge bleiben erhalten, soweit oben nicht anders vermerkt.
- **Zustände.** K07, E04, E09 und S03 zeigen den 3-px-Fokusring. Auswahl wie in Z07/Z15 und P02 bleibt von Fokus unterscheidbar. S02 zeigt den Mauszustand, I06 die gedrückte Taste. Die Wiederholung prüfte nach dem Loslassen genau eine „1“. R10, H03, S07 und W02 trennen die rote endgültige Aktion von Abbruch. E08 meldet die fehlende Gruppenauswahl nur im Text (N15). I04 zeigt den ungültigen Entwurf im Dock.
- **Eigene Formen.** Dreispaltige farbige Produktkacheln, dunkle Navigation mit kompaktem Kopf, unterstrichene Tabs und 40–44 px hohe Zeilenaktionen sind beabsichtigt. Große Summen, grüne Rückgeldwerte und tabellarische Zahlen sind keine Formularlabels. Eingebettete und angedockte Tasten haben eigene Radien, 5 px Zwischenraum und mindestens 52 px Grundhöhe. Der Tastendruck in I06 verkleinert die Taste kurzzeitig.
- **Scrollen und Papier.** Einzelne angeschnittene Listenzeilen an Rollgrenzen sind zulässig, wenn Folgeaufnahmen alle Werte und Bedienelemente zeigen. Das gilt etwa für R04 und R14. In Z12 ist „Zurück“ nach dem Scrollen erreichbar. Die schwache Warnung bleibt in beiden Rollpositionen bestehen (M5). Kein horizontaler Versatz der gesamten Ansicht festgestellt. Die Belege Q01–Q06 behalten 340 px Papierbreite und eigene Drucktypografie. Bewertet wurden auch die Bedienelemente außerhalb des Papiers.
- **Umfang.** Alle 443 Fensterbilder in Vergleichsübersichten gesichtet, auffällige Stellen zusätzlich in Originalgröße geprüft. 440 Chromium-Ansichten mit den lokalen Szenarien erneut durchlaufen und sichtbare Elemente vermessen. W06 anhand der drei WebKitGTK-Bilder beurteilt. Helles Linux-Design bei 100 %. Keine Aussage zu Windows, realer Hardware, nativen Menüs oder Systemdruckdialogen. Die Rückkehr in Q02 ist simuliert.

### Nachprüfung der Fehlerzustände

Die lokalen Chromium-Szenarien bei 940×640 und 1024×768 zeigten dieselben Abweichungen. In H02 fehlte die Filterzeile bei weiterhin bedienbaren Trefferaktionen. In B04 blieb der Bericht aus B03 geladen. Bei K06 änderte ein Tipp auf „Preis aufteilen“ den angezeigten Text nicht. Der Test verwendete simulierte Verkäufe und Geräte. Es gab keine echten Zahlungen, Stornierungen oder Druckaufträge.

### Gegenproben

Der Linux-Build mit `npm run desktop:build`, Lint und Typprüfung liefen erfolgreich. `npm test` meldete 601 bestandene Tests in 30 Dateien. `cargo test --manifest-path src-tauri/Cargo.toml --locked` meldete 226 bestandene und 6 ignorierte Tests. Die Layoutprüfungen in `tests/desktop` bestanden mit 10 Katalog-, 9 Wiederanlauf- und 5 Belegansichten sowie zwei einseitigen Druck-PDFs. Die lokalen Chromium-Prüfseiten liefen ohne Sandbox.

## Einzelwertung

118 Zustände · 443 Bilder · 248 Hauptbilder · 195 Scrollbilder. **275 OK**, **45 mit major**, **123 nur mit minor**. Jedes Bild zählt einmal nach dem höchsten Schweregrad.

Die Dateinamen entsprechen dem lokalen Galerieindex `index.json`. **OK** bedeutet im sichtbaren Ausschnitt keine Abweichung vom jeweiligen Ziel. **M** verweist auf major, **N** auf minor. Mehrere Nummern bezeichnen mehrere Befunde im selben Bild. Bei B04 umfasst M7 auch die Scrollbilder mit den weiterhin angezeigten alten Ergebnissen. Den Zusammenhang zeigen die Datumsfelder oben und die Berichtsüberschrift weiter unten. Die erste Spalte beschreibt den Vergleich über alle Rollpositionen des Zustands. In der Galerie führt etwa `index.html#K04` direkt zum Ablauf mit aufklappbarem Prüfziel.

### Kasse

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **R01 Leer**<br>Drei Gruppen, leere Liste, Leeren und Kassieren gedämpft | `R01-940x640.png` **OK** | `R01-1024x768.png` **OK** | `R01-1366x768.png` **OK** |
| **R02 Gefüllt**<br>7,80 €, Minus gesperrt, Karte über Kassieren | `R02-940x640.png` **OK** | `R02-1024x768.png` **OK** | `R02-1366x768.png` **OK** |
| **R03 Alle Kürzel**<br>Zwei gleich breite Kürzel und eigene Ladentaste | `R03-940x640.png` **OK** | `R03-1024x768.png` **OK** | `R03-1366x768.png` **M2** |
| **R04 Lange Bestellung**<br>Neun Positionen, letzte Zeile lesbar, 36,70 € fest | `R04-940x640.png` **OK**<br>`R04-940x640-oben.png` **OK**<br>`R04-940x640-oben1.png` **OK**<br>`R04-940x640-oben2.png` **OK**<br>`R04-940x640-oben3.png` **OK** | `R04-1024x768.png` **OK**<br>`R04-1024x768-oben.png` **OK**<br>`R04-1024x768-oben1.png` **OK**<br>`R04-1024x768-oben2.png` **OK** | `R04-1366x768.png` **M2**<br>`R04-1366x768-oben.png` **M2**<br>`R04-1366x768-oben1.png` **M2**<br>`R04-1366x768-oben2.png` **M2** |
| **R05 Position**<br>Zwei Haken, Notizfokus und Vorschau 5,90 € | `R05-940x640.png` **N10**<br>`R05-940x640-unten.png` **N10** | `R05-1024x768.png` **N10** | – |
| **R06 Rabatt**<br>Prozentwahl, Vorgaben und Vorschau 7,02 € | `R06-940x640.png` **N10**<br>`R06-940x640-oben.png` **N10**<br>`R06-940x640-unten.png` **N10** | `R06-1024x768.png` **N10** | – |
| **R07 Rabattfehler**<br>Meldung, Striche für ungültige Werte, Übernehmen gesperrt | `R07-940x640.png` **N2 N10**<br>`R07-940x640-oben.png` **N2 N10** | `R07-1024x768.png` **N2 N10** | – |
| **R08 Parken**<br>Tisch 2 und leere Parkliste | `R08-940x640.png` **N10** | `R08-1024x768.png` **N10** | – |
| **R09 Gespeichert**<br>Wiederaufnahme und rotes Löschen getrennt | `R09-940x640.png` **N10** | `R09-1024x768.png` **N10** | – |
| **R10 Löschen**<br>Tisch 2 und 7,80 € vor roter Bestätigung | `R10-940x640.png` **N10** | `R10-1024x768.png` **N10** | – |
| **R11 Aktualisieren**<br>Aktualisieren und gespeicherter Stand getrennt | `R11-940x640.png` **N10** | `R11-1024x768.png` **N10** | – |
| **R12 Freier Artikel**<br>Leere Felder, ein Block, Übernahme gedämpft | `R12-940x640.png` **OK** | `R12-1024x768.png` **OK** | – |
| **R13 Preis gültig**<br>3,50 rechtsbündig, Fokus und aktive Übernahme | `R13-940x640.png` **OK** | `R13-1024x768.png` **OK** | – |
| **R14 Aktion**<br>Menü über zwei Steuersätzen, zweite Position bei 940 nach Scrollen | `R14-940x640.png` **OK**<br>`R14-940x640-unten.png` **OK** | `R14-1024x768.png` **OK** | `R14-1366x768.png` **OK** |
| **R15 Ohne Schicht**<br>Gelber Punkt und blaue Schichteröffnung | `R15-940x640.png` **OK** | `R15-1024x768.png` **OK** | `R15-1366x768.png` **OK** |

### Zahlung

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **Z01 Bar**<br>Bar gewählt, sechs Vorgaben, 7,80 € offen | `Z01-940x640.png` **OK** | `Z01-1024x768.png` **OK** | `Z01-1366x768.png` **OK** |
| **Z02 Rückgeld**<br>2,20 € grün und Vorbereitung aktiv | `Z02-940x640.png` **OK** | `Z02-1024x768.png` **OK** | – |
| **Z03 Trinkgeld**<br>Grüner Haken, Trinkgeld und 0,00 € zurück | `Z03-940x640.png` **OK** | `Z03-1024x768.png` **OK** | – |
| **Z04 Währung**<br>USD, Kurs 0,9200 und Rückgeld 1,40 € | `Z04-940x640.png` **OK** | `Z04-1024x768.png` **OK** | – |
| **Z05 Geteilt**<br>Fokus auf 5,00 €, 2,80 € Karte offen | `Z05-940x640.png` **OK** | `Z05-1024x768.png` **OK** | `Z05-1366x768.png` **OK** |
| **Z06 Ungültig**<br>Rotes Feld mit Fokusring, Meldung und Sperren | `Z06-940x640.png` **OK** | `Z06-1024x768.png` **OK** | – |
| **Z07 Anbieter**<br>Stripe gewählt, Terminalstart ohne Block | `Z07-940x640.png` **OK** | `Z07-1024x768.png` **OK** | – |
| **Z08 Abschluss bar**<br>Dunkler Kopf, grünes Rückgeld und Buchung | `Z08-940x640.png` **OK** | `Z08-1024x768.png` **OK** | – |
| **Z09 Karte offen**<br>Bestätigung leer, Klären aktiv, Buchen gesperrt | `Z09-940x640.png` **OK** | `Z09-1024x768.png` **OK** | – |
| **Z10 Karte bestätigt**<br>Bestätigung grün und Buchung aktiv | `Z10-940x640.png` **OK** | `Z10-1024x768.png` **OK** | – |
| **Z11 Aufhebung**<br>Warnung, leere Freigabe und gedämpfte Aufhebung | `Z11-940x640.png` **OK** | `Z11-1024x768.png` **OK** | – |
| **Z12 Abgleich**<br>Doppelzahlungswarnung im Fließtext, Zurück bei 940 unten | `Z12-940x640.png` **M5**<br>`Z12-940x640-unten.png` **M5** | `Z12-1024x768.png` **M5** | – |
| **Z13 Gebucht**<br>Grüner Erfolg und zwei Belegaktionen | `Z13-940x640.png` **OK** | `Z13-1024x768.png` **OK** | `Z13-1366x768.png` **OK** |
| **Z14 Druckhinweis**<br>Druckwarnung getrennt vom Erfolg, Lade sichtbar | `Z14-940x640.png` **OK** | `Z14-1024x768.png` **OK** | `Z14-1366x768.png` **M2** |
| **Z15 Manuelle Alternative**<br>Manuell gewählt, Hinweis und Vorbereitung gewechselt | `Z15-940x640.png` **OK** | `Z15-1024x768.png` **OK** | – |

### Verlauf

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **H01 Gefiltert**<br>Fünf Filter, Kriterien, Steuern und Belegaktionen | `H01-940x640.png` **N5 N6**<br>`H01-940x640-unten.png` **N6** | `H01-1024x768.png` **N5 N6**<br>`H01-1024x768-unten.png` **N5 N6** | – |
| **H02 Suchfehler**<br>Zeitfehler ersetzt Filterübersicht, frühere Treffer bleiben bedienbar | `H02-940x640.png` **M6 N6**<br>`H02-940x640-oben.png` **M6 N5 N6**<br>`H02-940x640-unten.png` **M6 N6** | `H02-1024x768.png` **M6 N5 N6**<br>`H02-1024x768-unten.png` **M6 N5 N6** | – |
| **H03 Storno**<br>Grund fokussiert, Storno rot | `H03-940x640.png` **OK** | `H03-1024x768.png` **OK** | – |
| **H04 Erstattung**<br>2,80 €, Freigabe leer, Bestätigung gesperrt | `H04-940x640.png` **OK** | `H04-1024x768.png` **OK** | – |

### Sortiment

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **K01 Artikel**<br>Namensfokus, markierte Gruppe und beide USt-Wahlen | `K01-940x640.png` **N9**<br>`K01-940x640-unten.png` **N9**<br>`K01-940x640-unten1.png` **N9** | `K01-1024x768.png` **OK**<br>`K01-1024x768-unten.png` **OK** | – |
| **K02 Extras**<br>Farbmarke, drei Extras, Aufpreise und Sortierung | `K02-940x640.png` **N9**<br>`K02-940x640-oben.png` **N9**<br>`K02-940x640-oben1.png` **N9**<br>`K02-940x640-unten.png` **N9** | `K02-1024x768.png` **OK**<br>`K02-1024x768-oben.png` **OK** | – |
| **K03 Symbol**<br>Kaffee mit Haken und passender Vorschau | `K03-940x640.png` **OK** | `K03-1024x768.png` **OK** | – |
| **K04 Freier Preis**<br>Freier Preis angehakt, Extra gesperrt, Hinweis sichtbar | `K04-940x640.png` **M1 N9**<br>`K04-940x640-oben.png` **M1 N9**<br>`K04-940x640-unten.png` **M1 N9** | `K04-1024x768.png` **M1**<br>`K04-1024x768-oben.png` **M1** | – |
| **K05 Verwerfen**<br>Vordergrund mit Weiterbearbeiten und rotem Verwerfen | `K05-940x640.png` **M1 N9** | `K05-1024x768.png` **M1** | – |
| **K06 Aktion leer**<br>Name neutral, Aufteilen aktiv, Übernehmen gedämpft | `K06-940x640.png` **N1 N14** | `K06-1024x768.png` **N1 N14** | – |
| **K07 Aktion vollständig**<br>Farbfokus, Auswahlfelder bündig, 4,40 € und 2,60 € | `K07-940x640.png` **OK** | `K07-1024x768.png` **OK** | – |
| **K08 Gesperrter Artikel**<br>Gesperrte Werte gedämpft, Symbol weiter verfügbar | `K08-940x640.png` **N9**<br>`K08-940x640-unten.png` **N9**<br>`K08-940x640-unten1.png` **N9** | `K08-1024x768.png` **OK**<br>`K08-1024x768-unten.png` **OK**<br>`K08-1024x768-unten1.png` **OK** | – |

### Schicht

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **S01 Geschlossen**<br>Schichtstatus, drei Vorgaben und Münzliste | `S01-940x640.png` **OK** | `S01-1024x768.png` **OK** | – |
| **S02 Eröffnung**<br>100,00 rechts und aktive Schichteröffnung unter Maus | `S02-940x640.png` **OK** | `S02-1024x768.png` **OK** | – |
| **S03 Zählen**<br>15 Stückzahlen, Fokus am Hunderter, Komma gedämpft | `S03-940x640.png` **OK** | `S03-1024x768.png` **OK** | – |
| **S04 Zählfehler**<br>Rotes Zählfeld mit Fokus und gesperrter Übernahme | `S04-940x640.png` **OK** | `S04-1024x768.png` **OK** | – |
| **S05 Offen**<br>Soll 107,80 € neben Kassensturz | `S05-940x640.png` **OK**<br>`S05-940x640-unten.png` **OK** | `S05-1024x768.png` **OK** | – |
| **S06 Fehlbetrag**<br>Roter Fehlbetrag, Warnung und leere Freigabe | `S06-940x640.png` **OK**<br>`S06-940x640-unten.png` **OK** | `S06-1024x768.png` **OK**<br>`S06-1024x768-unten.png` **OK** | – |
| **S07 Bestätigung**<br>Grüner Ausgleich, Haken und rote Bestätigung | `S07-940x640.png` **N12**<br>`S07-940x640-unten.png` **OK** | `S07-1024x768.png` **OK**<br>`S07-1024x768-unten.png` **OK** | – |
| **S08 Übergabe**<br>Abschlusswerte, Übergabe und Historie mit Anton | `S08-940x640.png` **N11**<br>`S08-940x640-oben.png` **N11**<br>`S08-940x640-unten.png` **N11** | `S08-1024x768.png` **N11**<br>`S08-1024x768-unten.png` **N11** | – |
| **S09 Übernahme**<br>107,80 vorausgefüllt, Eröffnung separat | `S09-940x640.png` **N11**<br>`S09-940x640-oben.png` **N11**<br>`S09-940x640-unten.png` **N11** | `S09-1024x768.png` **N11**<br>`S09-1024x768-unten.png` **N11** | – |
| **S10 Devisen zählen**<br>USD-Zeile, Zählfeld und gesperrter Abschluss | `S10-940x640.png` **N12**<br>`S10-940x640-unten.png` **OK** | `S10-1024x768.png` **OK**<br>`S10-1024x768-unten.png` **OK** | – |
| **S11 Entnahme ungültig**<br>101 rot mit Begründung und gesperrter Buchung | `S11-940x640.png` **OK**<br>`S11-940x640-unten.png` **OK** | `S11-1024x768.png` **OK** | – |
| **S12 Einlage**<br>Einlage blau, Münzrollen und Vorschau 105,00 € | `S12-940x640.png` **N12**<br>`S12-940x640-unten.png` **OK** | `S12-1024x768.png` **OK** | – |
| **S13 Gebucht**<br>Grüne Bewegung mit Referenz und leere Betragsmaske | `S13-940x640.png` **N11**<br>`S13-940x640-oben.png` **N11**<br>`S13-940x640-unten.png` **N11** | `S13-1024x768.png` **N11** | – |
| **S14 Ladenstatistik**<br>Zwei Öffnungen, beide Anteile und bündige Werte | `S14-940x640.png` **OK**<br>`S14-940x640-unten.png` **OK** | `S14-1024x768.png` **OK** | – |

### Berichte

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **B01 Tag**<br>Tag, Bediener und drei Druckaktionen | `B01-940x640.png` **N4 N7**<br>`B01-940x640-unten.png` **OK**<br>`B01-940x640-unten1.png` **N4**<br>`B01-940x640-unten2.png` **OK**<br>`B01-940x640-unten3.png` **OK**<br>`B01-940x640-unten4.png` **OK** | `B01-1024x768.png` **N4 N7**<br>`B01-1024x768-unten.png` **OK**<br>`B01-1024x768-unten1.png` **N4**<br>`B01-1024x768-unten2.png` **OK** | – |
| **B02 Woche**<br>Anton ohne Feldbeschriftung, Wochenbericht ohne Einzelbuchungen | `B02-940x640.png` **N4 N7**<br>`B02-940x640-oben.png` **N4 N7**<br>`B02-940x640-unten.png` **OK**<br>`B02-940x640-unten1.png` **N4**<br>`B02-940x640-unten2.png` **OK** | `B02-1024x768.png` **N4 N7**<br>`B02-1024x768-oben.png` **N4 N7**<br>`B02-1024x768-unten.png` **OK**<br>`B02-1024x768-unten1.png` **N4** | – |
| **B03 Eigener Zeitraum**<br>Gleiche Datumshöhen, Grenzen und Druckzeile | `B03-940x640.png` **N4 N7**<br>`B03-940x640-oben.png` **N4 N7**<br>`B03-940x640-unten.png` **OK**<br>`B03-940x640-unten1.png` **N4**<br>`B03-940x640-unten2.png` **OK** | `B03-1024x768.png` **N4 N7**<br>`B03-1024x768-oben.png` **N4 N7**<br>`B03-1024x768-unten.png` **OK**<br>`B03-1024x768-unten1.png` **N4** | – |
| **B04 Datumsfehler**<br>Enddatum rot, Ausgabe für vorigen Zeitraum weiter aktiv | `B04-940x640.png` **M7 N4 N7**<br>`B04-940x640-oben.png` **M7 N4 N7**<br>`B04-940x640-unten.png` **M7**<br>`B04-940x640-unten1.png` **M7 N4**<br>`B04-940x640-unten2.png` **M7** | `B04-1024x768.png` **M7 N4 N7**<br>`B04-1024x768-oben.png` **M7 N4 N7**<br>`B04-1024x768-unten.png` **M7**<br>`B04-1024x768-unten1.png` **M7 N4** | – |
| **B05 Gruppen**<br>Vier Tabellen, Menü 7,00 € und Suppe 3,50 € | `B05-940x640.png` **N4**<br>`B05-940x640-oben.png` **N4**<br>`B05-940x640-unten.png` **OK**<br>`B05-940x640-unten1.png` **OK**<br>`B05-940x640-unten2.png` **OK**<br>`B05-940x640-unten3.png` **OK** | `B05-1024x768.png` **N4**<br>`B05-1024x768-oben.png` **N4**<br>`B05-1024x768-unten.png` **OK**<br>`B05-1024x768-unten1.png` **OK**<br>`B05-1024x768-unten2.png` **OK** | – |
| **B06 Details**<br>Kopie, Ladenstatistik und Journal erreichbar | `B06-940x640.png` **OK**<br>`B06-940x640-oben.png` **N4 N7**<br>`B06-940x640-oben1.png` **OK**<br>`B06-940x640-oben2.png` **OK**<br>`B06-940x640-oben3.png` **N4**<br>`B06-940x640-unten.png` **OK** | `B06-1024x768.png` **OK**<br>`B06-1024x768-oben.png` **N4 N7**<br>`B06-1024x768-oben1.png` **OK**<br>`B06-1024x768-oben2.png` **N4**<br>`B06-1024x768-unten.png` **OK** | – |
| **B07 Monatswahl**<br>Monatswahl und 01.–31.12.2026 | `B07-940x640.png` **N4 N7**<br>`B07-940x640-oben.png` **N4 N7**<br>`B07-940x640-unten.png` **OK**<br>`B07-940x640-unten1.png` **N4**<br>`B07-940x640-unten2.png` **OK** | `B07-1024x768.png` **N4 N7**<br>`B07-1024x768-oben.png` **N4 N7**<br>`B07-1024x768-unten.png` **OK**<br>`B07-1024x768-unten1.png` **N4** | – |
| **B08 Jahreswahl**<br>Jahreswahl und 01.01.–31.12.2026 | `B08-940x640.png` **N4 N7**<br>`B08-940x640-oben.png` **N4 N7**<br>`B08-940x640-unten.png` **OK**<br>`B08-940x640-unten1.png` **N4**<br>`B08-940x640-unten2.png` **OK** | `B08-1024x768.png` **N4 N7**<br>`B08-1024x768-oben.png` **N4 N7**<br>`B08-1024x768-unten.png` **OK**<br>`B08-1024x768-unten1.png` **N4** | – |

### Einstellungen

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **E01 Belegkopf**<br>Anschrift fokussiert, drei Felder in mittiger Karte | `E01-940x640.png` **N12**<br>`E01-940x640-unten.png` **OK** | `E01-1024x768.png` **OK** | – |
| **E02 Standard**<br>Automatisch markiert und eigene Währungsaktionen | `E02-940x640.png` **OK**<br>`E02-940x640-unten.png` **OK** | `E02-1024x768.png` **OK**<br>`E02-1024x768-unten.png` **OK** | – |
| **E03 Tastatur an**<br>Immer gewählt, Speichern bestätigt | `E03-940x640.png` **N11**<br>`E03-940x640-unten.png` **N11** | `E03-1024x768.png` **N11**<br>`E03-1024x768-unten.png` **N11** | – |
| **E04 Währung**<br>Kursfokus, 0,9200 und bündige Zeile | `E04-940x640.png` **OK**<br>`E04-940x640-unten.png` **OK** | `E04-1024x768.png` **OK**<br>`E04-1024x768-unten.png` **OK** | – |
| **E05 Ungültiger Kurs**<br>Kurs rot mit Hinweis, Speichern gedämpft | `E05-940x640.png` **OK**<br>`E05-940x640-unten.png` **OK** | `E05-1024x768.png` **OK**<br>`E05-1024x768-unten.png` **OK** | – |
| **E06 Druckdialog**<br>Druckdialog ohne bedingte Felder | `E06-940x640.png` **OK**<br>`E06-940x640-oben.png` **OK** | `E06-1024x768.png` **OK**<br>`E06-1024x768-oben.png` **OK** | – |
| **E07 Betrag**<br>Drei lesbare Selects und 10,00 rechts | `E07-940x640.png` **OK**<br>`E07-940x640-oben.png` **OK** | `E07-1024x768.png` **OK**<br>`E07-1024x768-oben.png` **OK** | – |
| **E08 Zahlungsart leer**<br>Bar und Karte neutral trotz Fehlertext und Speichersperre | `E08-940x640.png` **N15**<br>`E08-940x640-oben.png` **OK** | `E08-1024x768.png` **N15**<br>`E08-1024x768-oben.png` **N15** | – |
| **E09 Zahlungsart gewählt**<br>Bar markiert, Küchenbon fokussiert und Speichern aktiv | `E09-940x640.png` **OK**<br>`E09-940x640-oben.png` **OK** | `E09-1024x768.png` **OK**<br>`E09-1024x768-oben.png` **OK** | – |
| **E10 Belegkopf gesperrt**<br>Hinweis zum Startbeleg und gedämpfte Werte | `E10-940x640.png` **N12**<br>`E10-940x640-unten.png` **OK** | `E10-1024x768.png` **OK** | – |
| **E11 Speichern läuft**<br>Wahl und Schließen gesperrt, keine Erfolgsmeldung | `E11-940x640.png` **OK**<br>`E11-940x640-unten.png` **OK** | `E11-1024x768.png` **OK**<br>`E11-1024x768-unten.png` **OK** | – |

### Personal

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **P01 Erster Eintrag**<br>Leitung gesperrt, Aktiv markiert, Speichern gedämpft | `P01-940x640.png` **N8** | `P01-1024x768.png` **N8** | – |
| **P02 Bearbeiten**<br>Berta gewählt, PIN gedämpft und zwei Haken | `P02-940x640.png` **N8**<br>`P02-940x640-unten.png` **N8** | `P02-1024x768.png` **N8**<br>`P02-1024x768-unten.png` **N8** | – |
| **P03 Bedienerwahl**<br>Abwesend, Kommen und zwei aktive Personen | `P03-940x640.png` **OK** | `P03-1024x768.png` **OK** | – |
| **P04 PIN**<br>Maskierter Fokus mit zwei Zeichen, Anmelden gesperrt | `P04-940x640.png` **OK** | `P04-1024x768.png` **OK** | – |
| **P05 Berechtigung**<br>Leitungshinweis und eigene Arbeitszeit | `P05-940x640.png` **OK**<br>`P05-940x640-unten.png` **OK** | `P05-1024x768.png` **OK** | – |
| **P06 Dienst**<br>Pause und Gehen getrennt vom Wechsel | `P06-940x640.png` **OK** | `P06-1024x768.png` **OK** | – |
| **P07 Pause**<br>Pausenstatus und Pause Ende bei offener Auswahl | `P07-940x640.png` **OK** | `P07-1024x768.png` **OK** | – |
| **P08 Arbeitszeit**<br>Datum, Export, Arbeits- und Pausensumme | `P08-940x640.png` **OK**<br>`P08-940x640-oben.png` **OK**<br>`P08-940x640-unten.png` **OK** | `P08-1024x768.png` **OK**<br>`P08-1024x768-oben.png` **OK** | – |
| **P09 Korrektur**<br>Zeit und Datum bündig, ohne Grund keine Freigabe | `P09-940x640.png` **OK**<br>`P09-940x640-oben.png` **OK**<br>`P09-940x640-oben1.png` **OK**<br>`P09-940x640-unten.png` **OK** | `P09-1024x768.png` **OK**<br>`P09-1024x768-oben.png` **OK** | – |
| **P10 Doppelte Stunde**<br>Winterzeit im Fokus, Speichern bei 940 in Folgezeile | `P10-940x640.png` **N7**<br>`P10-940x640-oben.png` **OK**<br>`P10-940x640-oben1.png` **OK**<br>`P10-940x640-unten.png` **N7** | `P10-1024x768.png` **N7**<br>`P10-1024x768-oben.png` **N7** | – |

### Einrichtung und Geräte

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **G01 Willkommen**<br>Fünf Schritte, Demo-Hinweis und Wiederherstellung | `G01-940x640.png` **OK**<br>`G01-940x640-unten.png` **OK** | `G01-1024x768.png` **OK** | – |
| **G02 Geräteschritt**<br>Geräteschritt und zugehörige Aktion hervorgehoben | `G02-940x640.png` **OK**<br>`G02-940x640-unten.png` **OK** | `G02-1024x768.png` **OK** | – |
| **G03 Geräte leer**<br>Leere Liste, Speichern und Test gedämpft | `G03-940x640.png` **OK** | `G03-1024x768.png` **OK** | – |
| **G04 Geräteauswahl**<br>Test 1 markiert, Lade angehakt, Verwerfen vor Speichern | `G04-940x640.png` **OK** | `G04-1024x768.png` **OK** | – |
| **G05 Testbon**<br>Beide Antworten zum Testbon, Ladentest wartet | `G05-940x640.png` **N3**<br>`G05-940x640-unten.png` **N3** | `G05-1024x768.png` **N3** | – |
| **G06 Lade**<br>Bestätigung grün und beide Antworten zur Lade | `G06-940x640.png` **N3**<br>`G06-940x640-unten.png` **N3** | `G06-1024x768.png` **N3** | – |
| **G07 Terminal**<br>Manuell unter fünf Anbietern ausgewählt | `G07-940x640.png` **OK** | `G07-1024x768.png` **OK** | – |
| **G08 Cloud**<br>Standort-ID und Kopplungscode zu eng, Folgeaktionen gesperrt | `G08-940x640.png` **OK**<br>`G08-940x640-unten.png` **N16** | `G08-1024x768.png` **N16**<br>`G08-1024x768-unten.png` **N16** | – |
| **G09 Lokal**<br>Warnung im normalen Bestätigungstext, Checkbox leer | `G09-940x640.png` **N13** | `G09-1024x768.png` **N13** | – |

### RKSV

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **F01 Einrichtung**<br>Sechs Schritte und vier Felder, Speichern bei 940 unten | `F01-940x640.png` **M3**<br>`F01-940x640-unten.png` **OK** | `F01-1024x768.png` **M3** | – |
| **F02 Fehler**<br>Steuernummer rot, Verwerfen und Speichern sichtbar | `F02-940x640.png` **OK**<br>`F02-940x640-oben.png` **M3**<br>`F02-940x640-unten.png` **OK** | `F02-1024x768.png` **M3**<br>`F02-1024x768-oben.png` **M3**<br>`F02-1024x768-unten.png` **OK** | – |
| **F03 PIN fehlt**<br>PIN-Warnung, Längenhinweis und Sperre | `F03-940x640.png` **M3**<br>`F03-940x640-unten.png` **OK**<br>`F03-940x640-unten1.png` **OK**<br>`F03-940x640-unten2.png` **OK** | `F03-1024x768.png` **M3**<br>`F03-1024x768-unten.png` **OK**<br>`F03-1024x768-unten1.png` **OK** | – |
| **F04 Laufender Betrieb**<br>Belegsuche, Sonderbelege und Export | `F04-940x640.png` **M3**<br>`F04-940x640-unten.png` **OK**<br>`F04-940x640-unten1.png` **OK** | `F04-1024x768.png` **M3**<br>`F04-1024x768-unten.png` **OK**<br>`F04-1024x768-unten1.png` **OK** | – |
| **F05 Ausfall**<br>Beginn, Dauer, Ursache und Sammelbelegaktion | `F05-940x640.png` **M3**<br>`F05-940x640-unten.png` **OK**<br>`F05-940x640-unten1.png` **OK**<br>`F05-940x640-unten2.png` **OK**<br>`F05-940x640-unten3.png` **OK** | `F05-1024x768.png` **M3**<br>`F05-1024x768-unten.png` **OK**<br>`F05-1024x768-unten1.png` **OK**<br>`F05-1024x768-unten2.png` **OK** | – |

### Wiederherstellung

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **W01 Sicherung**<br>Warnung und Freigabe, Erstellen bei 940 erst unten lesbar | `W01-940x640.png` **N12**<br>`W01-940x640-oben.png` **OK**<br>`W01-940x640-unten.png` **OK** | `W01-1024x768.png` **OK**<br>`W01-1024x768-oben.png` **OK** | – |
| **W02 Wiederherstellung**<br>Prüfstand, Haken und rote letzte Rückfrage | `W02-940x640.png` **OK**<br>`W02-940x640-oben.png` **OK**<br>`W02-940x640-unten.png` **OK** | `W02-1024x768.png` **OK** | – |
| **W03 Start gesperrt**<br>Leeres QR-Feld und gesperrte Freigabe | `W03-940x640.png` **OK** | `W03-1024x768.png` **OK** | – |
| **W04 Abgleich nötig**<br>40,50 € mit Schritten, Erneut prüfen fest | `W04-940x640.png` **OK**<br>`W04-940x640-unten.png` **OK** | `W04-1024x768.png` **OK** | `W04-1366x768.png` **OK**<br>`W04-1366x768-unten.png` **OK** |
| **W05 Wiederanlauf**<br>Gesperrte Kasse, Belegaktionen und Neue Bestellung | `W05-940x640.png` **OK** | `W05-1024x768.png` **OK** | `W05-1366x768.png` **OK** |
| **W06 Reservierung**<br>Warnungen, 2,80 € Karte, 5,00 € bar, Buchen gesperrt | `W06-940x640.png` **OK**<br>`W06-940x640-unten.png` **OK** | `W06-1024x768.png` **OK** | – |

### Belege

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **Q01 Original**<br>Demo, Anton, Rückgeld und beide Steuerzeilen | `Q01-940x640.png` **OK**<br>`Q01-940x640-unten.png` **OK** | `Q01-1024x768.png` **OK**<br>`Q01-1024x768-unten.png` **OK** | – |
| **Q02 Druckprüfung**<br>Frage und beide Antworten außerhalb der Papierrolle | `Q02-940x640.png` **M4**<br>`Q02-940x640-unten.png` **M4** | `Q02-1024x768.png` **M4**<br>`Q02-1024x768-unten.png` **M4** | – |
| **Q03 Kopie**<br>Kopiemarkierung und Kopie drucken | `Q03-940x640.png` **OK**<br>`Q03-940x640-unten.png` **OK** | `Q03-1024x768.png` **OK**<br>`Q03-1024x768-unten.png` **OK** | – |
| **Q04 Küche**<br>Nachdruckwarnung und Positionen ohne Preise | `Q04-940x640.png` **OK** | `Q04-1024x768.png` **OK** | – |
| **Q05 Fremdwährung**<br>USD und Kurs innerhalb der Papierbreite | `Q05-940x640.png` **OK**<br>`Q05-940x640-unten.png` **OK** | `Q05-1024x768.png` **OK**<br>`Q05-1024x768-unten.png` **OK** | – |
| **Q06 Aktionsbeleg**<br>Mittagsmenü über Komponenten und beiden Steuersätzen | `Q06-940x640.png` **OK**<br>`Q06-940x640-unten.png` **OK** | `Q06-1024x768.png` **OK**<br>`Q06-1024x768-unten.png` **OK** | – |

### Eingabehilfen

| Zustand und Vergleich | 940×640 | 1024×768 | 1366×768 |
| --- | --- | --- | --- |
| **I01 Text**<br>Umschalt markiert, Text und Fokus über dem Dock | `I01-940x640.png` **OK**<br>`I01-940x640-unten.png` **OK** | `I01-1024x768.png` **OK** | – |
| **I02 Zeichen**<br>Sonderzeichen, Euro und Rückweg zu ABC | `I02-940x640.png` **OK** | `I02-1024x768.png` **OK** | – |
| **I03 Dezimal**<br>Ein Block, 5,00 und breite Null | `I03-940x640.png` **OK** | `I03-1024x768.png` **OK** | – |
| **I04 Datum ungültig**<br>TTMMJJJJ, 31022026 und roter Hinweis im Dock | `I04-940x640.png` **N6** | `I04-1024x768.png` **N6** | – |
| **I05 Zeit**<br>HHMM und 0930 vor Übernahme | `I05-940x640.png` **N6** | `I05-1024x768.png` **N6** | – |
| **I06 Eingebettet**<br>Gedrückte 1 im einzigen eingebauten Block | `I06-940x640.png` **OK** | `I06-1024x768.png` **OK** | – |
| **I07 Aus**<br>Fokus am Betriebsnamen ohne Dock | `I07-940x640.png` **N12**<br>`I07-940x640-unten.png` **OK** | `I07-1024x768.png` **OK** | – |
