# Offline-Test der Linux-Desktop-App

Dieser Test startet die gebaute Tauri-App unter Xvfb mit 1024 × 768 Pixeln.
Er braucht weder einen Nuxt-Server noch Internetzugang. Das Skript verändert
die Netzwerkeinstellungen des Rechners nicht. Für die Offline-Prüfung lässt es
sich in einem isolierten Netzwerk-Namensraum ausführen.

Benötigt werden Python 3 mit SQLite sowie GTK 3 über PyGObject, Xvfb,
dbus-run-session, xvfb-run, xauth, xdotool, scrot, prlimit und pgrep. Die Prüfung erwartet
die Linux-WebKit-Prozesse in derselben Prozessgruppe wie die App.

Im Projektverzeichnis ausführen.

```sh
npm run desktop:build
npm run test:desktop
```

`npm run test:desktop` prüft das vorhandene Release-Binary
`src-tauri/target/release/imbuss`. Ein neuer Build ist nur nach
Änderungen an App oder Rust nötig. Ein Lauf dauert auf einem freien Rechner
mit dem Katalogtest etwa zwei bis drei Minuten. Bei kürzeren Zeitlimits
lassen sich dieselben Prüfungen in zwei Gruppen starten.

```sh
npm run test:desktop -- --group catalog
npm run test:desktop -- --group payments
```

Der [zusammenhängende Verkaufstag](trading-day.md) läuft mit
`bash tests/desktop/trading-day.sh`. Er umfasst auch den erneuten Druck
desselben Kundenbelegs nach Abbruch, die geprüfte Sicherung und den Neustart.

Der zusätzliche gerenderte Layouttest benötigt Chromium im Suchpfad oder
in der Umgebungsvariable `CHROMIUM`. `python3 tests/desktop/catalog-layout.py`
prüft mit den echten Vue-Komponenten die Breiten, Zeilenumbrüche und
Trefferflächen für lange Gruppen- und Extranamen bei 940 × 640 sowie das
Standardraster bei 1024 × 768. Für beide Fenstergrößen prüft der Test die
Vorschauen in Editor und Symbolgalerie mit dem Höchstpreis von 1.000.000,00 €
und dem Kaffee-Symbol. Er misst auch, wann die USt-Schaltflächen nach dem
Schließen der Galerie wieder erreichbar sind. Bei geteilter Zahlung tippt er
zweimal auf dieselbe Bildschirmposition und prüft, dass die Taste „2“ beim
Wechsel der Fehlermeldung stehen bleibt und 22 € als Kartenanteil erscheinen.

Mit `python3 tests/desktop/recovery-layout.py` prüft Chromium die Wiederaufnahme
bei 940 × 640, 1024 × 720 und 1366 × 768 mit und ohne Signaturausfall.
Der Test bedient „Erneut prüfen“, „Kopie“ und „Neue Bestellung“ über die
sichtbare Trefferfläche. Die Meldungen bei vollem Speicher liest er direkt
aus den Rust-Quellen. Mit `--screenshot-dir /tmp/ordner` legt er Testbilder ab.

Der ergänzende Linux-Test
`cargo test --manifest-path src-tauri/Cargo.toml --locked process_death_at_archive_and_import_boundaries`
beendet sechs isolierte Kindprozesse mit SIGKILL. Er prüft Archivveröffentlichung,
Probekopie, Import und den Neustart unmittelbar nach Umbenennen des Bestands.

Der gerenderte Beleg-Layouttest `python3 tests/desktop/receipt-layout.py`
rendert den echten Belegdialog mit zulässigen Höchstlängen ohne Leerzeichen
(Betriebsname 80, Anschrift 160, Kassennummer 30 Zeichen) sowie langen
Artikel-, Extra- und Hinweistexten. Er misst bei 1024 × 768 in der Vorschau
und mit den Druckregeln auf einer 80-mm-Rolle jedes Element und jede
gerenderte Textzeile. Der Druckbereich ist 72 mm breit und hat innen auf
beiden Seiten je 4 mm Sicherheitsabstand. Außerdem prüft er die Kennzeichnung
des Küchenbon-Nachdrucks und gibt Beleg und Küchenbon über Chromium mit echtem
Druckmedium in temporäre PDF-Dateien aus. Mit `--screenshot-dir /tmp/ordner`
legt er Bilder der Vorschau und die PDF-Dateien ab.

Der Test verwendet eigene temporäre XDG-Verzeichnisse und eine isolierte
D-Bus-Sitzung unter X11. Er prüft den Fensterfokus und liest Texteingaben
in der isolierten Zwischenablage zurück. Vor dem Fortfahren vergleicht er
erwartete Park- und Zahlungsvorgänge mit SQLite.

Die Gruppe `payments` startet die App mit drei temporären Phase-2-Beständen.
Für die geparkte Bestellung mit Ayran und Kornspitz prüft sie nach dem Upgrade
Bar- und Kartenzahlung, Rückgeld, Steuersätze und die ursprünglichen IDs.
Bei einer offenen Kartenzahlung ohne Parkreferenz prüft sie, dass die Dateien
vor der ausdrücklichen Bestätigung getrennt bleiben. Erst nach der Bestätigung
und dem separaten Fortsetzen darf genau ein weiterer Verkauf entstehen.
Sie beendet die App auch zwischen Kartenbestätigung und Buchung einer
geparkten Bosna. Nach dem Neustart muss ein Doppeltipp genau einen Verkauf
über 490 Cent erzeugen. Mit `--screenshot-dir /tmp/ordner` lassen sich die
Neustarts nach Kartenbestätigung und Druckabbruch im vorhandenen Ordner festhalten.

Für den regulären Betrieb eröffnet der Test über die Oberfläche eine Schicht mit 100 €
Anfangsbestand. Nach einem Verkauf über 17,10 € öffnet sie Beleg und
Küchenbon und prüft den echten Druckpfad der WebKitGTK-Ansicht: Der
Druckknopf des Belegs öffnet den GTK-Systemdruckdialog, nach dem Abbruch bestätigt der
Test „Nicht gedruckt“ und prüft den Hinweis zur Druckerprüfung. Der Küchenbon wird über „Print to File“
in `output.pdf` im temporären Arbeitsverzeichnis der App gedruckt; der Test
prüft eine PDF-Seite mit Text. Die isolierte GTK-Konfiguration
(`gtk-print-backends=file`) lässt nur das Datei-Backend zu, sodass nie ein
Druckauftrag an einen echten Drucker geht. Danach prüft die Gruppe die
unveränderte Buchung nach Neustart und schließt
mit 117 € Istbestand. Sie vergleicht die Differenz von −0,10 €, die
Journalzeilen in SQLite und den exportierten CSV-Tagesbericht.

## Synchronisation

Der Test wartet auf sichtbare oder gespeicherte Zustände. Die reguläre
Obergrenze pro Prüfung liegt bei 20 Sekunden.

- Vor jedem Tipp muss die Oberfläche ruhen: drei aufeinanderfolgende Bilder
  müssen gleich sein, die Uhr oben rechts ausgenommen. Die Bilder werden
  direkt über GDK aus dem X-Server gelesen.
- Nach einem Tipp muss eine bleibende sichtbare Änderung entstehen. Ein kurzes
  Aufleuchten beim Überfahren zählt nicht. Ein Tipp wird nie blind wiederholt.
- Kopf-, Kassier- und Verlaufsknöpfe werden vor dem Tipp per Überfahren
  geprüft: Nur ein aktiver, erreichbarer Knopf wird dabei leicht abgedunkelt.
  So erkennt der Test auch die unsichtbare Tippsperre, die nach jedem
  Verkauf kurz eingeblendet wird.
- Nach der Kartenbestätigung reicht der Journaleintrag nicht. Der Test wartet
  zusätzlich, bis der Buchungsknopf wieder aktiv ist. Erst dann nimmt der
  Dialog weitere Eingaben wie Escape an.
- Nach dem versetzten Doppeltipp auf „Bargeld erhalten & buchen“ wartet der
  Test, bis der Abschlussdialog verschwunden und die Oberfläche wieder in Ruhe
  ist, statt eine feste Pause einzulegen.
- Der Tipp auf den ohne Kartenbestätigung gesperrten Buchungsknopf muss das
  Bild unverändert lassen; zusätzlich bleiben Verkäufe und Kartenbestätigung
  in SQLite unverändert.
- Texteingaben werden so lange über die Zwischenablage zurückgelesen, bis
  der Feldinhalt vollständig ist. Kopieren verändert das Feld nicht. Neu
  getippt wird nur, wenn der Inhalt stabil und falsch ist.

## Fehlerdiagnose

Bei einem Fehler gibt der Test Folgendes aus:

- den fehlgeschlagenen Schritt,
- den Pfad zu einem Bildschirmfoto (`/tmp/desktop-error-*.png`, nur Testdaten),
- die Zeilenzahl je Tabelle in `demo.sqlite3` und `checkout.sqlite3`,
- das Ende des App-Protokolls.

## Abläufe

Der Test prüft folgende Abläufe.

- Bei 940 × 640 schließen zwei um 160 ms versetzte Kontakte den
  Positionseditor und die Rückfrage zum Verwerfen eines Katalogentwurfs.
  Der Test vergleicht den gerenderten Bestellbereich samt Menge und Summe
  vor und nach jedem Doppeltipp.
- Beim Speichern des Sortiments begrenzt der Test die Dateigröße zunächst
  auf ein Byte und in einem weiteren Lauf auf 4096 Byte. Er hebt das Limit
  nach der Fehlermeldung auf, prüft den Datenstand und speichert den
  erhaltenen Entwurf im selben Prozess erneut.
- Der Test wählt „Pommes“ als Symbol und benennt die Käsekrainer in „Bosna
  Spezial“ um. Nach dem Neustart prüft er das Pommes-Symbol auf der Kassentaste
  und nach dem Wechsel auf „Automatisch“ das Bosna-Symbol.
- Bei 1024 × 768 prüft der Test Doppeltipps im Abstand von 160 ms auf
  „Übernehmen“ und „Abbrechen“ sowie Escape nach einem Klick auf den Galeriekopf.
  Nach dem Speichern vergleicht er den gesamten Katalog mit dem Ausgangsstand.
  Nur das gewählte Symbol und die Katalogrevision dürfen sich ändern.
- Über „Sortiment“ legt der Test einen Grillteller mit Extra, Symbol und eigener
  Tastenbeschriftung an. Er ändert Tastenfarbe, Position und Sichtbarkeit,
  verkauft und parkt je eine Portion mit Mais. Nach einem Neustart ändert
  er den Preis und archiviert den Artikel. Nach einem weiteren Neustart
  vergleicht er beide Buchungen samt Extra, USt und Zahlungen in SQLite.
- Bei einem schreibgeschützten Datenpfad und bei einem Dateigrößenlimit von
  einem Byte erscheint der native Speicherfehlerdialog. Ein behebbarer
  Verzeichnisfehler lässt sich im selben Prozess erneut prüfen.
- Der Test wählt drei Artikel, erhöht eine Menge und tippt zweimal schnell
  nach „Zahlung vorbereiten“ versetzt auf „Bargeld erhalten & buchen“. Er prüft anhand der Anzeige die Bestellungsleerung,
  den deaktivierten Knopf und die Erfolgsnachricht. Er vergleicht den
  vollständigen Verkauf vor und nach dem Neustart mit dem Demokatalog.
- Während einer SQLite-Schreibsperre beendet er den Kassenprozess. Nach dem
  Neustart setzt er die offene Bestellung fort, hält den WebView vor der
  Bestätigung an und beendet die App direkt nach dem Commit. Beim nächsten
  Start müssen die Bestätigung und genau ein Verkauf mit der ursprünglichen
  Buchungs-ID vorliegen.
- Prozessabbruch beim Drucken: Nach einem bestätigten Barverkauf (Bosna und
  Cola) öffnet der Test den Beleg und den GTK-Systemdruckdialog und beendet
  die gesamte Prozessgruppe der App mit `SIGKILL`, solange der Dialog offen
  ist. Vorher hält er den vollständigen Verkauf fest: Verkaufszeile mit
  Buchungs-ID, Positionen, Zahlungsanteile, USt-Beträge, Kassenjournal sowie
  Vorgang und bestätigte Zuordnung im Zahlungsjournal. Nach dem Neustart
  müssen diese Daten unverändert sein, die Bestätigung sichtbar und der Knopf
  „Kopie“ bedienbar sein. Der Nachdruck geht über „Print to File“ in eine
  temporäre PDF-Datei und erzeugt keine weitere Buchung. Der abgebrochene
  Druck darf keine Ausgabe hinterlassen.
- Bei gesperrtem Zahlungsjournal werden ein Barvorgang und eine bestätigte
  externe Kartenzahlung vor der Verkaufsbuchung unterbrochen. Der Neustart
  muss denselben Betrag und dieselbe ID zur Klärung anzeigen. Der Test wiederholt
  Karten- und Barfall mit einem Dateigrößenlimit von einem Byte während der
  Finalisierung (Speichererschöpfung). Solange der Schreibfehler angezeigt
  wird, darf weder eine Erfolgsmeldung sichtbar noch ein Verkauf gespeichert
  sein. Nach dem Neustart wird der Vorgang genau einmal gebucht.
- Zwei benannte Bestellungen überstehen einen Neustart. Der Test prüft Extras,
  Notizen, 10 % Rabatt und beide USt-Gruppen in SQLite. Er versucht zuerst,
  ohne Kartenbestätigung zu buchen. Danach rechnet er die erste Bestellung
  geteilt ab und prüft das Storno samt Original- und Gegenbuchung. Die zweite
  Bestellung wird vollständig als externe Kartenzahlung verbucht.

Die Klickpositionen und Farbprüfungen beziehen sich auf das aktuelle Layout
bei 1024 × 768. Bei Änderungen am Layout auch den Test prüfen.

Zum Nachstellen langsamer Kassenhardware lässt sich der Test auf einen
ausgelasteten Kern beschränken, zum Beispiel mit
`taskset -c 0 npm run test:desktop`, während parallel eine Last auf Kern 0 läuft:

```sh
taskset -c 0 sh -c 'while :; do :; done' &
taskset -c 0 npm run test:desktop -- --group payments
kill %1
```

Mit `--screenshot-dir /tmp/ordner` legt die Gruppe `payments` ein
Bildschirmfoto der wiederaufgenommenen, bestätigten Buchung nach dem
Druckabbruch ab (nur Testdaten):

```sh
mkdir -p /tmp/imbuss-bilder
npm run test:desktop -- --group payments --screenshot-dir /tmp/imbuss-bilder
```

## Isolierter RKSV-Desktop-Test

```sh
npm run build
bash tests/desktop/fiscal-flow.sh
```

Zusätzlich zu den oben genannten Werkzeugen werden Rust mit Cargo und
Node.js benötigt. Das Skript bricht den Ablauf nach 180 Sekunden ab.

Der zweite Befehl startet unter Linux ein separates Rust-Testprogramm mit
eingebetteter Nuxt-Oberfläche, WebKitGTK und der simulierten Karte. Alle
Kassendaten liegen in einem neuen temporären XDG-Verzeichnis. Das Programm
bricht vor dem Öffnen einer abweichenden Kassendatenbank ab. Der Test ist
im normalen `cargo test` wegen der benötigten grafischen Sitzung ausgenommen.

Die WebView öffnet die Ersteinrichtung bei 940 × 640, prüft die Linux-Meldung
des Gerätebefehls, speichert den Belegkopf und durchläuft die synthetische
Registrierung und Startprüfung. Anschließend öffnet sie die Ersteinrichtung
im simulierten Produktivbetrieb. Beim Probelauf muss die Warnung sichtbar
sein und der Zugang zur Schicht fehlen. Danach folgt eine vollständige
lokale Schicht ohne Netz mit 100 € Anfangsbestand, 20 € Einlage, 7,50 € Entnahme,
einem signierten Barverkauf,
einem automatisch erkannten Ausfall nach Entnahme der simulierten Karte,
einem Verkauf mit dem Vermerk „Sicherheitseinrichtung ausgefallen“ auf Beleg und
Meldung, der Wiederkehr mit signiertem Sammelbeleg und einem weiteren signierten
Verkauf. Die WebView öffnet eine Belegkopie im Tagesbericht und exportiert
den Bericht. Der Test prüft 14,70 € Umsatz, 27,20 € Bargeldänderung und die
Journalreferenzen in der CSV. Die Schicht schließt ohne Differenz bei
127,20 €. Das Shellskript prüft danach
in SQLite die Belegfolge Start, drei Verkäufe mit Sammelbeleg, Training, Null-
und Schlussbeleg, die Signaturen, die Schicht und das Kassenjournal.

Das Testprogramm steuert die simulierte Karte prozessweit über einen
ausschließlich im Test eingebundenen Kanal. Die WebView prüft die Ablehnung
eines verfrühten Abschlusses sowie die Vorschauen für Start, Training,
Nullbeleg und Schlussbeleg. Das unabhängige Node-Werkzeug prüft die
exportierten Signaturen, QR-Inhalte und den Zähler.

Anschließend öffnet der Test eine zweite unbenutzte Installation. Über die
Oberfläche wird die geschützte Sicherung der ersten Kasse geprüft und
übernommen. Die Ersatzkasse muss einen falschen QR-Inhalt ablehnen, den
ursprünglichen letzten Beleg erkennen und den Tagesbericht zur Verfügung
stellen. Der Schlussbeleg bleibt wirksam. Das Skript vergleicht anschließend
Fiskaldaten, Schicht, Verkaufsdaten, Zahlungen und Journal beider Installationen.

Mit `RKSV_SCREENSHOT=1` legt der Test Bilder unter `/tmp` ab. Der reguläre
Release-Build enthält weder den Testablauf noch einen auswählbaren Simulator.
Der Ablauf verwendet Testdaten ohne Kommunikation mit FinanzOnline und
ohne physischen Druck.

## Aufnahmen der Bedienelemente

Die [Zielbilder](../../docs/bedienelemente.md) lassen sich mit der gebauten App und den
oben genannten Linux-Werkzeugen aufnehmen. Zusätzlich wird Chromium im Suchpfad
(oder `CHROMIUM` als absoluter Pfad) benötigt. Playwright Core kommt mit `npm ci`.
Im Projektverzeichnis ausführen.

```sh
npm run desktop:build
npm run capture
```

Der zweite Befehl nennt einen neuen Ordner unter `$TMPDIR`. Dort öffnet
`index.html` die lokale Galerie. Die Vorschau führt zum PNG in Originalgröße.
Die Links daneben zeigen weitere Positionen im Rollbereich. `index.json`
enthält je Datei ID, Ansicht, Zustand, Breite, Höhe, Design, Engine,
Rollposition und SHA-256. Die Kontrolle überprüft alle 118 IDs, die 248
erforderlichen Bilder, die PNG-Maße und doppelte Hauptbilder.

- [Chromium](capture/run.mjs) lädt die gebaute Nuxt-App aus `.output/public`.
  Playwright beantwortet die Anfragen aus diesem Ordner und sperrt externe
  Abrufe. [Lokale Testantworten](capture/fixture.js) ersetzen Desktop-Befehle,
  einschließlich Druck und Zahlung. Der Lauf verwendet de-AT, Wien,
  22.12.2026 um 12 Uhr, Faktor 1 und das vorhandene helle Design.
  [Die Abläufe](capture/scenarios.mjs) bedienen die Oberfläche und warten auf
  Schrift und Tippschutz. Die Dropdowns erscheinen geschlossen.
- W06 läuft in der Linux-Release-App mit Systemzeit. Pro Größe wird ein
  eigenes Testprofil zweimal gestartet. SQLite muss nach dem Neustart eine
  unbestätigte Karte über 2,80 € und 5,00 € bar ausweisen. Die Buchung bleibt
  offen. Für die kleinere Aufnahme wird das Fenster vor dem Foto verkleinert.
- Nur die kontrollierten Testdaten sind für die Bilder vorgesehen. Die
  Hardware, die Windows-Druckwarteschlange und die fiskalische Inbetriebnahme
  bleiben außerhalb dieser Prüfung. Die visuelle Beurteilung folgt separat.

Für einen einzelnen Vergleich lässt sich eine Gruppe in einem eigenen Ordner
ausführen, zum Beispiel die Katalogbearbeitung bei 940 × 640.

```sh
bilder=$(mktemp -d)
WIDTH=940 node tests/desktop/capture/run.mjs "$bilder" catalog offers
```
