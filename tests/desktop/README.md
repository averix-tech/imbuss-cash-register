# Offline-Test der Linux-Desktop-App

Dieser Test startet die gebaute Tauri-App unter Xvfb mit 1024 × 768 Pixeln.
Er braucht weder einen Nuxt-Server noch Internetzugang. Das Skript verändert
die Netzwerkeinstellungen des Rechners nicht. Für die Offline-Prüfung lässt es
sich in einem isolierten Netzwerk-Namensraum ausführen.

Benötigt werden Python 3 mit SQLite sowie GTK 3 und GdkPixbuf über PyGObject, Xvfb,
dbus-run-session, xvfb-run, xauth, xdotool, scrot, prlimit und pgrep. Die Prüfung erwartet
die Linux-WebKit-Prozesse in derselben Prozessgruppe wie die App.

Im Projektverzeichnis ausführen.

```sh
npm run desktop:build
npm run test:desktop
```

Der Test verwendet eigene temporäre XDG-Verzeichnisse und eine isolierte
D-Bus-Sitzung unter X11. Er prüft den Fensterfokus und liest Texteingaben
in der isolierten Zwischenablage zurück. Vor dem Fortfahren vergleicht er
erwartete Park- und Zahlungsvorgänge mit SQLite. Bei einem Fehler gibt er
den Pfad zu einem temporären Bildschirmfoto mit Testdaten aus. Er prüft folgende Abläufe.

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

Die Klickpositionen und Farbprüfungen beziehen sich auf das aktuelle
Kassenlayout. Bei Änderungen am Layout auch den Test prüfen.
