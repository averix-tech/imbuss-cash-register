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
mit dem Katalogtest rund zwei Minuten.

Der Test verwendet eigene temporäre XDG-Verzeichnisse und eine isolierte
D-Bus-Sitzung unter X11. Er prüft den Fensterfokus und liest Texteingaben
in der isolierten Zwischenablage zurück. Vor dem Fortfahren vergleicht er
erwartete Park- und Zahlungsvorgänge mit SQLite.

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
