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
`src-tauri/target/release/imbuss-bude`. Ein neuer Build ist nur nach
Änderungen an App oder Rust nötig. Ein Lauf dauert auf einem freien Rechner
mit dem Katalogtest etwa zwei bis drei Minuten. Bei kürzeren Zeitlimits
lassen sich dieselben Prüfungen in zwei Gruppen starten.

```sh
npm run test:desktop -- --group catalog
npm run test:desktop -- --group payments
```

Der zusätzliche gerenderte Layouttest benötigt Chromium im Suchpfad oder
in der Umgebungsvariable `CHROMIUM`. `python3 tests/desktop/catalog-layout.py`
prüft mit den echten Vue-Komponenten die Breiten, Zeilenumbrüche und
Trefferflächen für lange Gruppen- und Extranamen bei 940 × 640 sowie das
Standardraster bei 1024 × 768.

Der gerenderte Beleg-Layouttest `python3 tests/desktop/receipt-layout.py`
rendert den echten Belegdialog mit zulässigen Höchstlängen ohne Leerzeichen
(Betriebsname 80, Anschrift 160, Kassennummer 30 Zeichen) sowie langen
Artikel-, Extra- und Hinweistexten. Er misst bei 1024 × 768 in der Vorschau
und mit den Druckregeln bei 80 mm Papierbreite jedes Element und jede
gerenderte Textzeile gegen den Druckbereich. Außerdem prüft er die Kennzeichnung
des Küchenbon-Nachdrucks und gibt Beleg und Küchenbon über Chromium mit echtem
Druckmedium in temporäre PDF-Dateien aus. Mit `--screenshot-dir /tmp/ordner`
legt er Bilder der Vorschau und die PDF-Dateien ab.

Der Test verwendet eigene temporäre XDG-Verzeichnisse und eine isolierte
D-Bus-Sitzung unter X11. Er prüft den Fensterfokus und liest Texteingaben
in der isolierten Zwischenablage zurück. Vor dem Fortfahren vergleicht er
erwartete Park- und Zahlungsvorgänge mit SQLite.

Die Gruppe `payments` eröffnet über die Oberfläche eine Schicht mit 100 €
Anfangsbestand. Nach einem Verkauf über 17,10 € öffnet sie Beleg und
Küchenbon und prüft den echten Druckpfad der WebKitGTK-Ansicht: Der
Druckknopf des Belegs öffnet den GTK-Systemdruckdialog, der Abbruch lässt den
Beleg ohne Fehlermeldung bedienbar. Der Küchenbon wird über „Print to File“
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
- Über „Sortiment“ legt der Test einen Grillteller mit Extra und eigener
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
- Bei gesperrtem Zahlungsjournal werden ein Barvorgang und eine bestätigte
  externe Kartenzahlung vor der Verkaufsbuchung unterbrochen. Der Neustart
  muss denselben Betrag und dieselbe ID zur Klärung anzeigen. Der Test wiederholt
  den Kartenfall mit einem Dateigrößenlimit von einem Byte nach der Bestätigung.
- Zwei benannte Bestellungen überstehen einen Neustart. Der Test prüft Extras,
  Notizen, 10 % Rabatt und beide USt-Gruppen in SQLite. Er versucht zuerst,
  ohne Kartenbestätigung zu buchen. Danach rechnet er die erste Bestellung
  geteilt ab und prüft das Storno samt Original- und Gegenbuchung. Die zweite
  Bestellung wird vollständig als externe Kartenzahlung verbucht.

Die Klickpositionen und Farbprüfungen beziehen sich auf das aktuelle Layout
bei 1024 × 768. Bei Änderungen am Layout auch den Test prüfen.

Zum Nachstellen langsamer Kassenhardware lässt sich der Test auf einen
ausgelasteten Kern beschränken, zum Beispiel mit
`taskset -c 0 npm run test:desktop`, während parallel eine Last auf Kern 0 läuft.

## Isolierter RKSV-Desktop-Test

```sh
npm run build
bash tests/desktop/fiscal-flow.sh
```

Der zweite Befehl startet unter Linux ein separates Rust-Testprogramm mit
eingebetteter Nuxt-Oberfläche, WebKitGTK und der simulierten Karte. Alle
Kassendaten liegen in einem neuen temporären XDG-Verzeichnis. Das Programm
bricht vor dem Öffnen einer abweichenden Kassendatenbank ab. Der Test ist
im normalen `cargo test` wegen der benötigten grafischen Sitzung ausgenommen.

Die WebView durchläuft die Einrichtung bei 940 × 640 einschließlich
synthetischer Registrierung und Startprüfung. Sie prüft die Sichtbarkeit
einer abgelehnten Abschlussaktion, die Vorschauen für Start, Training,
Nullbeleg und Schlussbeleg sowie den gesperrten Hintergrund. Abschließend
prüft das unabhängige Node-Werkzeug die exportierten Signaturen, QR-Inhalte
und den Zähler. Es erfolgt keine Kommunikation mit FinanzOnline und kein
physischer Druck. Der reguläre Release-Build enthält weder den Testablauf
noch einen auswählbaren Simulator.
