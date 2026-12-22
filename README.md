# Imbuss

Deutschsprachige Offline-Kasse für einen österreichischen Imbissstand.

[Umsetzungsstand, Prüfungen und offene Abnahmen](docs/umsetzungsstand.md)

![Imbuss im Demomodus mit einer Beispielbestellung auf dem Touchscreen einer Registrierkasse](docs/kassenansicht.png)

Die Kasse startet im Demomodus. Die [RKSV-Inbetriebnahme](#rksv-inbetriebnahme)
verbindet eine lokale Signaturkarte und schaltet den Echtbetrieb erst nach
dokumentierter Registrierung und positiver Startbelegprüfung frei.
**Freigabe für echte Umsätze steht aus.** Der Kartensimulator prüft die Software.
Die Abnahme mit der konkreten Karte, dem Lesegerät, dem Drucker und FinanzOnline
ist separat nach dem [Abnahmeplan](#abnahme-am-stand) zu dokumentieren.
Sortiment, Kassentasten, Parkbestellungen und Verkäufe liegen lokal in SQLite. Noch nicht geparkte
Entwürfe bleiben bis zum Kassieren im Arbeitsspeicher. Die Steuersätze
des Demokatalogs sind Beispielwerte.

## Kartenzahlungen

Unter **Schicht → Kartenterminal** stehen Manuell, SumUp, Stripe Terminal, Worldline und hobex zur Wahl. [Einrichtung, Kompatibilität und Wiederanlauf](docs/kartenterminals.md) beschreiben die Voraussetzungen. Der [Zahlungsdienst](docs/gateway.md) für Cloud-Leser wird separat betrieben. Die Abnahme mit realen Zahlungsgeräten steht aus.

## Windows-Terminal am Stand

Für Windows x64 erzeugt `npm run desktop:build:windows` einen deutschen
NSIS-Installer mit eingebettetem WebView2 und separater SHA-256-Prüfsumme.
Der Installer ist unsigniert. Die [Offline-Installation und Windows-Abnahme](docs/windows-installation.md)
sowie die [Geräteabnahme](docs/geraeteabnahme.md) am realen Terminal stehen aus.

Die **Ersteinrichtung** startet auf einer neuen Desktop-Kasse automatisch.
Unter **Schicht → Ersteinrichtung** fortsetzen oder unter **Schicht → Geräte**
den Testbon und die Kassenlade prüfen. Die Belege laufen standardmäßig über den Druckdialog.
Nach bestätigtem Gerätetest lässt sich die Lade oben ohne Verkauf oder nach einer Barbuchung mit
**Lade öffnen** einmal auslösen. Im Treiber jede automatische Öffnung deaktivieren.

[Standhandbuch mit Störungs- und Wiederanlaufhilfe](docs/standhandbuch.md) ·
[Kurzanleitung zum Ausdrucken](docs/kurzanleitung.md) ·
[Simulierter Verkaufstag](tests/desktop/trading-day.md)

## Installation und Start

Benötigt werden Node.js 22.12+ mit npm, eine aktuelle stabile Rust-Toolchain und die
Systembibliotheken für Tauri 2. Unter Linux gehören dazu ein C/C++-Compiler,
pkg-config, GTK 3 und die Entwicklungspakete für WebKitGTK 4.1, D-Bus (libdbus-1-dev) und PC/SC (libpcsclite-dev).
SQLite wird mitkompiliert.

Einmal mit Netz im Projektverzeichnis ausführen, um Abhängigkeiten für die aktuelle Plattform zu laden.

```sh
npm ci
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
```

Danach startet `npm run desktop` die Entwicklungsfassung mit lokalem Nuxt-Server.
`npm run dev` allein zeigt eine Browservorschau ohne Zugriff auf die Datenbank.

## Offline-Build

```sh
CARGO_NET_OFFLINE=true npm_config_offline=true npm run desktop:build
./src-tauri/target/release/imbuss
```

Die Befehle gelten für Linux. Der Build bettet die statische Oberfläche samt
Schrift und Illustrationen ein. Die fertige App benötigt weder Node.js noch einen
laufenden Server. Sie verwendet die WebView des Systems. Unter Linux entsteht eine ausführbare Datei ohne Installer.

## RKSV-Inbetriebnahme

Die Einrichtung erfolgt je Kasse einmal. Vor dem Einsatz die Artikel, Steuersätze
und Trinkgeldregelung prüfen. Die Kasse behandelt Bartrinkgeld als getrennt
vereinnahmtes Trinkgeld für das Personal. Nur der Warenwert nach Rabatt geht
in den Umsatzzähler ein. Die Demo bleibt bis zum Startbeleg verfügbar.
Den Probelauf daher vorher abschließen. Alte Demobelege bleiben als solche
gekennzeichnet und fehlen bewusst im DEP. Am Umstellungstag beginnt der
Produktivbericht mit dem Startbeleg. Den Demobericht bei Bedarf vorher sichern.

1. Aktivierte **A-Trust a.sign RK CHIP** in einen PC/SC-Leser stecken.
   Unter Linux werden pcscd, ein passender Lesertreiber und libpcsclite benötigt.
   Den [Gerätetest](src-tauri/rksv-signer/README.md) einschließlich Kartenwechsel
   und Wiederverbindung vor der Inbetriebnahme durchführen.
   Die App unterstützt eine registrierte Karte pro Kasse.
2. Unter **Schicht → RKSV** den Betrieb mit Anschrift, Steuernummer oder UID
   und eindeutiger Kassen-ID anlegen. In **Schritt 2 → Signaturgerät & Zertifikat**
   die **Karten-PIN** (4 oder 6 Ziffern) eingeben und **PIN speichern und prüfen**
   wählen. Die Kasse prüft die PIN direkt auf der Karte und übernimmt sie bei
   Erfolg sofort. Dann **Signaturgerät prüfen** wählen, AES-Schlüssel
   erzeugen und die Demoschicht abschließen. Die Kassendatenbank und ihre
   Sicherungen enthalten den AES-Schlüssel. Zugriff einschränken und Datenträger
   verschlüsseln. Die Karte hält den privaten Signaturschlüssel.
3. **Startbeleg erstellen und drucken**. Dieser erste signierte Nullbeleg legt
   die Kassen-ID, den Belegkopf und den Schlüssel fest. Bei einem Fehler
   die Ursache beheben und denselben Schritt wiederholen. Bis zur Freigabe
   können keine Umsätze gebucht werden.
4. Binnen einer Woche in [FinanzOnline](https://finanzonline.bmf.gv.at/)
   unter Registrierkassen die Signaturerstellungseinheit mit Anbieter A-Trust
   und Zertifikatsseriennummer (hexadezimal) sowie die Kasse mit ihrer ID
   und dem AES-Schlüssel registrieren. Die Anzeige des Schlüssels im Assistenten
   endet nach 60 Sekunden. Den Schlüssel gesondert sicher verwahren und den
   Prüfwert vergleichen. Beide Meldungen bestätigen, Datum und ggf. Referenz
   festhalten. Die Kasse übermittelt keine Meldung selbst.
5. In FinanzOnline einen Authentifizierungscode zur Belegprüfung anfordern.
   Unmittelbar nach der Registrierung mit der BMF-Belegcheck-App den QR-Code
   des Startbelegs prüfen. Ergebnis, Datum und prüfende Person in der Kasse
   protokollieren und das Prüfprotokoll mit dem Beleg aufbewahren. Bei einem
   Fehler bleibt der Verkauf gesperrt. Ursache beheben und erneut prüfen.
   Nur ein tatsächlich positives Ergebnis als erfolgreich bestätigen.
6. Bei **RKSV aktiv** eine neue Schicht eröffnen. Die Kasse signiert lokal
   auch ohne Internet. Jeder Verkauf und jedes Storno schreibt Beleg,
   Zähler und Verkettung in derselben SQLite-Transaktion wie die Buchung.
   Im Verlauf sucht eine Zahl die gedruckte fiskalische Belegnummer. Eine
   Stornonummer führt zum Original. Die getrennte Vorgangsnummer mit
   `V-` für Verkauf oder `S-` für Storno eingeben. Sonderbelege unter
   **Schicht → RKSV** suchen. Frühere Demoverkäufe bleiben als Demo
   gekennzeichnet und können im Echtbetrieb nicht storniert werden.

### Karten-PIN und Leser

Die Kasse nutzt die Windows-Anmeldeinformationsverwaltung bzw. unter Linux
den Secret Service des Kassenkontos (z. B. GNOME-Schlüsselbund). Bei **nur
für diese Sitzung** nach jedem Neustart unter **Schicht → RKSV** die PIN
erneut eingeben. Sie fehlt auch in Sicherungen. Auf einem Ersatzgerät vor dem
ersten Verkauf wieder einrichten. Die Eingabe ändert die PIN der Karte nicht.

Die App benötigt keine Umgebungsvariable. Optional wählt `RKSV_READER` einen
PC/SC-Leser per Name oder eindeutigem Namensteil. Eine gespeicherte PIN hat
Vorrang vor dem optionalen Ersatzwert `RKSV_CARD_PIN`. Keine PIN in
Startskripte, Shell-Verlauf oder Protokolle schreiben.

### Abnahme am Stand

Vor dem ersten echten Umsatz das Datum, die Softwareversion, den Lesertyp,
die Kartengeneration, das Druckermodell und die prüfende Person festhalten.
PIN, AES-Schlüssel und Authentifizierungscode gehören nicht in das Protokoll.

1. Mit der vorgesehenen A-Trust-Karte den [Hardwaretest](src-tauri/rksv-signer/README.md)
   einschließlich Wiederverbindung offline durchführen. Kartendaten und
   Signaturprüfung müssen erfolgreich sein. Bei Fehlern vor der Anmeldung
   anhalten und Karte, Treiber und PIN klären.
2. Startbeleg auf dem vorgesehenen Drucker ausgeben. Die tatsächliche
   Registrierung und die positive Prüfung in der Belegcheck-App nach den
   Schritten 4 und 5 oben dokumentieren. Eine simulierte Bestätigung ist
   keine Abnahme. Prüfprotokoll und Startbeleg vor Ort sicher aufbewahren.
3. Ohne Internet einen Trainingsbeleg und einen signierten Nullbeleg
   erstellen. Beide auf Papier scannen und die gespeicherten QR-Inhalte
   vergleichen. Das DEP exportieren, unabhängig prüfen und extern sichern.
   Ergebnis und Abweichungen protokollieren. Den Schlussbeleg nur bei
   tatsächlicher Stilllegung der Kasse erstellen.

### Sonderbelege, Datensicherung und Ausfall

- Unter **Schicht → RKSV** erstellt „Training“ einen Übungsbeleg über
  1,00 € mit 10 % USt ohne Umsatz oder Geldbewegung. „Nullbeleg“ dient der
  Kontrolle. Sonderbelege lassen sich über die Fiskalnummer wieder öffnen.
- Nach dem letzten Umsatz des Monats den Monatsbeleg erzeugen. Der Dezemberabschluss
  ist der Jahresbeleg. Diesen ausdrucken, mit der BMF-Belegcheck-App prüfen,
  das Ergebnis erfassen und beides aufbewahren. Offene Abschlüsse in zeitlicher
  Reihenfolge vor der nächsten neuen Zahlung nachholen.
- Eine negative Jahresprüfung mit Fehlermeldung protokollieren. Ursache
  klären und den Ausfall durch Wiederherstellung mit Sammelbeleg beenden.
  Wenn das Original dauerhaft ungültig bleibt, unter **Schicht → RKSV**
  den verknüpften Ersatzbeleg erstellen. Er trägt den aktuellen Zeitpunkt
  und Zählerstand. Die ursprüngliche Buchung zum Jahresende bleibt erhalten.
  Bei zwischenzeitlichen Umsätzen oder abweichendem Stand die Behandlung
  mit der Steuerberatung bzw. dem Finanzamt klären. Den Ersatzbeleg separat
  prüfen und das Ergebnis eintragen. Beide Prüfungen sind unter
  „Prüfprotokolle der Jahresbelege“ abrufbar.
- Zur planmäßigen Außerbetriebnahme die Schicht abschließen und offene
  Prüfungen und Abschlüsse erledigen. Unter **Schicht → RKSV → Kasse
  endgültig außer Betrieb nehmen** die Kassen-ID bestätigen und den
  Schlussbeleg erstellen. Dieser signierte Nullbeleg beendet die Kette
  endgültig. Ausdrucken, aufbewahren, DEP extern sichern und die
  Außerbetriebnahme in FinanzOnline melden. Nachdruck und Export bleiben
  verfügbar.
- **DEP exportieren & prüfen** prüft Buchungsjournal, gespeicherte QR-Daten,
  Signaturen, Reihenfolge und Umsatzzähler. Das vollständige JSON liegt in
  `Exporte/DEP-*.json` beim lokalen Datenbankpaar. Mindestens vierteljährlich
  auf ein separates externes Medium sichern. Die automatische lokale
  Datensicherung und der Tagesbericht ersetzen diesen Schritt nicht.
- **Signaturausfall**. Wenn möglich auf eine andere funktionierende Kasse
  wechseln. Andernfalls weitergeführte Buchungen tragen den Hinweis
  „Sicherheitseinrichtung ausgefallen“ im Druck und im Code. Bei Signaturfehler
  einer Verkaufsbuchung wechselt die Kasse automatisch in diesen Zustand.
  Einen bereits bekannten Defekt unter RKSV erfassen. Nach Behebung dort
  **Wiederherstellen & Sammelbeleg erstellen** wählen. Erst die erfolgreiche
  Signatur dieses Nullbelegs beendet den Ausfall. Alle ursprünglichen Belege
  bleiben unverändert. Bei einem nicht nur vorübergehenden Ausfall (über
  48 Stunden) Beginn und Ende ohne unnötigen Aufschub in FinanzOnline melden.
- Bei Ausfall der gesamten Kasse eine Ersatzkasse nutzen. Falls keine zur
  Verfügung steht, händische Belege mit Durchschrift ausstellen, Zweitschriften
  aufbewahren und die Umsätze nacherfassen. Bei dauerhaftem Kartendefekt oder
  fehlenden DEP-Einträgen den letzten Stand fachlich klären. Der Wechsel auf
  ein anderes Zertifikat im laufenden DEP ist in dieser Version nicht unterstützt.
  Keinesfalls einen älteren Sicherungsstand parallel weiterbetreiben.

Grundlagen sind die [BMF-Detailspezifikation und Referenzdaten](https://www.bmf.gv.at/public/informationen/registrierkassen-beispiele-detailspezifikation.html),
die [RKSV §§ 6–10, 16–17 samt Anlage](https://ris.bka.gv.at/GeltendeFassung.wxe?Abfrage=Bundesnormen&Gesetzesnummer=20009390),
das [FinanzOnline-Handbuch](https://finanzonline.bmf.gv.at/eLearning/BMF_Handbuch_Registrierkassen.pdf)
und der [BMF-Erlass zu vorübergehenden Ausfällen](https://findok.bmf.gv.at/findok/iwg/84/84065/84065.1.pdf#page=34).

### RKSV-Integration prüfen

Der Test verwendet eine nur im Testprogramm eingebundene simulierte Karte,
eine temporäre Kasse und den [unabhängigen Node-Prüfer](tests/rksv/README.md).
Er simuliert auch einen Schreibfehler nach Signatur, Kartenausfall und Neustart.
Für den Produktivbetrieb ist keine Testkarte auswählbar.

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml fiscal -- --nocapture
# Linux mit Xvfb und D-Bus
npm run build && bash tests/desktop/fiscal-flow.sh
cargo test --locked --manifest-path src-tauri/rksv-core/Cargo.toml
cargo test --locked --manifest-path src-tauri/rksv-signer/Cargo.toml --features pcsc
node --test tests/rksv/rksv-pruefung.test.mjs
```

## Sortiment und Kassentasten

1. In der Desktop-App „Sortiment“ öffnen. Nach einem Neustart mit bestätigtem
   Verkauf zuerst „Neue Bestellung“ wählen.
2. Links eine Warengruppe wählen oder mit „+ Warengruppe“ anlegen. Den Namen
   darunter eingeben und die Reihenfolge mit den Pfeilen ändern.
3. In der Mitte „+ Artikel“ antippen und rechts Namen, Bruttopreis und USt
   prüfen. Der Vorschlag entspricht dem einheitlichen Satz der Gruppe,
   sonst 20 %. „USt-Satz mit Extras“ gilt für die ganze Position, sobald
   mindestens ein Extra gewählt ist, auch bei kostenlosem Extra.
4. Zum Beispiel „Grillteller“ mit 8,90 € anlegen, die Taste „Grillmix“ nennen,
   Violett wählen und unter „+ Extra“ Mais mit 1,10 € Aufpreis hinzufügen.
   Die Pfeile neben dem Artikel verschieben die Taste innerhalb der Gruppe.
   Das Augensymbol blendet die Taste aus oder wieder ein.
5. „Speichern“ übernimmt alle Änderungen zusammen. Die neue Taste lässt
   sich sofort antippen. Über „Extras“ an der Bestellposition Mais wählen und
   übernehmen. Die Summe beträgt 10,00 €.
6. „Archivieren“ nimmt einen Artikel aus dem Verkauf. Unter „Archiv“ kann
   er wiederhergestellt werden. Auch archivierte Artikel belegen ihre Gruppe.
   Nur leere Gruppen lassen sich löschen.

Eigenständige Beilagen als normale Artikel in der Warengruppe „Beilagen“ anlegen.
Bei Artikeln ohne Extras öffnet der Stift die Positionsnotiz.

Für ein eigenes Tastensymbol einen bestehenden oder neuen Artikel auswählen
und neben der Vorschau „Symbol ändern“ antippen. Die 16 Illustrationen sind
offline verfügbar. Die Vorschau reagiert sofort. „Übernehmen“ und danach
„Speichern“ antippen. Die Wahl bleibt beim Umbenennen und nach einem Neustart erhalten.
„Automatisch“ stellt die bisherige Zuordnung anhand des Artikelnamens wieder her.

Für Änderungen an Name, Preis, Steuersätzen oder Extras einer offenen Bestellung
diese zuerst parken oder kassieren. Bei abweichenden Konditionen bleiben in einer Parkbestellung
Name, Preis, gewählte Extras und USt erhalten. Die Menge kann sinken. Für
weitere Stücke die aktuelle Kassentaste verwenden. Gebuchte Verkäufe und
Zahlungen bleiben unverändert.

Der erste Start übernimmt das Demosortiment aus `app/domain/products.json`.
Ab dann lädt die Desktop-App den gespeicherten Stand aus `demo.sqlite3`.
Die Kasse prüft beim Speichern die Versionsnummer des Sortiments. Änderungen
während einer offenen Zahlung sind gesperrt. Die Browservorschau hat keinen
Zugriff auf den lokalen Kassenspeicher.

## Schicht und Belege

1. In der Desktop-App „Schicht“ öffnen. Unter „Belegkopf“ den Namen des
   Betriebs, die Anschrift und die Kassennummer speichern. Zum Ausprobieren
   sind fiktive Betriebsdaten hinterlegt. Änderungen gelten ab der nächsten
   Belegnummer. Altverkäufe aus früheren Versionen erhalten den Demokopf.
2. Unter „Schicht“ das Wechselgeld zählen und den Anfangsbestand eintragen.
   Mit „Schicht eröffnen“ bestätigen und den Dialog schließen. Eine offene
   Schicht bleibt beim Neustart erhalten. Neue Zahlungen und Stornos
   erfordern eine offene Schicht.
3. Bei Ausgabe per Druckdialog nach dem Kassieren „Beleg“ oder „Küchenbon“ wählen. „Drucken“ öffnet den
   Systemdialog. Dort das passende Papier wählen (Layout für 80 mm) oder
   in eine PDF-Datei drucken. Der Küchenbon enthält Mengen, Extras und
   Hinweise, aber keine Preise. Erst den Ausdruck prüfen und „Ausdruck vollständig“
   bestätigen. Bei Abbruch oder Papiermangel „Nicht gedruckt“ wählen und den
   Drucker prüfen. Der Druck ändert keine Buchung. Nach einem Neustart lässt
   sich der Beleg als Kopie ausgeben.
4. Über „Verlauf“ nach Belegnummer, Stornonummer oder Wiener Datum suchen.
   Betrag filtert auf die genaue Verkaufssumme. Von und Bis schließen beide
   Minuten ein. Ohne Datumsangabe ergänzt die Kasse bei Uhrzeiten den heutigen Wiener Tag.
   Auch Referenzen wie „V-12“ oder „S-13“ aus der CSV sind möglich.
   Küchenbons aus dem Verlauf sind als „NACHDRUCK“ gekennzeichnet.
   Eine Stornonummer findet den verknüpften Originalverkauf. „Kopie“ und
   „Stornobeleg“ öffnen den jeweiligen Nachdruck ohne weitere Buchung.
5. „Schicht“ → „Kassenbewegung“ erfasst Einlagen und Entnahmen mit Grund.
   Beim Kassensturz gilt Anfangsbestand plus Einlagen minus Entnahmen
   plus Baranteile der Verkäufe minus Barerstattungen plus Bartrinkgeldsaldo.
   Für den Eurobestand zusätzlich den vollen Gegenwert der erhaltenen
   Fremdwährung abziehen.
   Die Differenz ist
   der gezählte Betrag abzüglich Sollbestand. Nach Bestätigung bleibt
   der Abschluss unter „Frühere Abschlüsse“ abrufbar.
6. Unter „Tagesbericht“ einen Wiener Kalendertag wählen. Die Umsätze
   umfassen alle Schichten dieses Tages. Ein späteres Storno zählt am
   Stornotag. Offene Kartenerstattungen bleiben in der Schichthistorie
   sichtbar. Bestätigungen erscheinen am Tag der Bestätigung, auch
   wenn das Storno früher stattfand. Sie ändern den Umsatz nicht erneut.
   „Bargeld im Berichtszeitraum“ zeigt die Veränderung der Lade ohne Anfangsbestand.
   Die Tabelle darunter zeigt alle an diesem Tag eröffneten oder abgeschlossenen
   Schichten. Bei einer Schicht über Mitternacht gelten Soll und Ist für die
   gesamte Schicht. Im Dialogmodus öffnet „Kopie“ unter „Belege“ den gespeicherten
   Verkaufs- oder Stornobeleg mit dem damals gültigen Belegkopf. Nach dem
   Schließen der Vorschau bleibt der ausgewählte Bericht geöffnet.
7. „CSV exportieren“ speichert den angezeigten Bericht im Unterordner
   `Exporte` der lokalen Kassendaten und zeigt den Pfad an. Bestehende Dateien
   bleiben erhalten. Die CSV verwendet UTF-8, Semikolon und Dezimalkomma.
   Bei Abweichungen zwischen Belegen, Zahlungsarten, USt, Kassenbewegungen
   und Journal bleiben Export und Nachdruck aus dem Bericht gesperrt.
   Die Kasse vergleicht auch die einzelnen Buchungen, damit gegenläufige
   Abweichungen bei gleicher Tagessumme sichtbar werden. Den Bericht
   aktualisieren und bei erneutem Fehler den Bestand prüfen lassen.

SQLite speichert Verkäufe, Stornos, Bestätigungen von Kartenerstattungen,
Schichtbeginn, Kassenbewegungen und Abschluss jeweils zusammen mit einem
Eintrag in `journal_entries`. Nur Verkauf und Storno verändern den Umsatz.
Das technische Zahlungsjournal in `checkout.sqlite3` bleibt für die
Wiederaufnahme zuständig. Beim Upgrade werden bisherige Buchungen einmalig
ohne Schicht übernommen. Eine bereits vorbereitete Zahlung lässt sich auch
vor der ersten Schichteröffnung abschließen.

### Bartrinkgeld und ungeklärte Kassenbewegungen

Bei Barzahlung und „Bar + Karte“ bleibt der überschüssige Barbetrag zunächst
Rückgeld. „Stimmt so“ übernimmt ihn auf Wunsch vollständig als Bartrinkgeld.
Beispielsweise bleiben bei 9,50 € Warenwert und 10 € gegeben dann 10 € in der
Lade. Der Demobericht führt 9,50 € Umsatz und 0,50 € Trinkgeld getrennt.
Die USt-Berechnung verwendet ausschließlich den Warenwert. Ein Vollstorno
kehrt auch das Trinkgeld um. Die Demo unterstützt kein Kartentrinkgeld.

Vor jeder Einlage oder Entnahme speichert die Desktop-App die Buchungs-ID
und den Auftrag in SQLite. Nach einer unterbrochenen Bestätigung „Schicht“
erneut öffnen und die Vormerkung prüfen. Bereits gebuchte Beträge nur
bestätigen. Ist die Bewegung noch nicht gebucht, kann sie mit derselben ID
erneut ausgeführt oder verworfen werden. Die Schicht lässt sich erst nach
diesem Abgleich schließen.

## Probelauf im Demomodus

Zuerst eine Schicht eröffnen, beispielsweise mit 100 € Wechselgeld.

1. Käsekrainer antippen und über den Stift „Extra Käse“ und eine Notiz ergänzen.
   Mit einer Cola ergibt das 8,40 €. Unter „Notiz und Rabatt“ 10 % auswählen.
   Der Rabatt wird als fester Betrag von 0,84 € übernommen. Die Summe ist 7,56 €.
2. Unter „Parken & öffnen“ einen Namen eingeben und die Bestellung parken.
   Eine zweite Bestellung unter einem anderen Namen parken und die App neu starten.
   Beide Bestellungen sind dort wieder abrufbar. Beim Öffnen bleibt die gespeicherte
   Fassung erhalten. „Aktualisieren“ oder „Kassieren“ sichert Änderungen.
   Der erfolgreiche Verkauf entfernt den Eintrag. Abgesagte Aufträge unter
   „Parken & öffnen“ mit „Löschen“ verwerfen und die Rückfrage bestätigen.
3. Erste Bestellung öffnen. „Kassieren“ zeigt die enthaltene USt je Satz.
   Bei „Bar + Karte“ 2,56 € als Kartenanteil und 10 € vorgesehenes Bargeld
   eintragen. „Zahlung vorbereiten“ sichert den Vorgang. Erst jetzt im
   Demomodus die Terminalzahlung simulieren und bestätigen. Bei 5 € Baranteil
   sind 5 € Rückgeld fällig. Mit „Bargeld erhalten & buchen“ abschließen.
4. Bei der zweiten Bestellung „Bar“ und „Passend“ oder „Karte“ wählen.
   Im manuellen Modus werden Kartenumsätze und Erstattungen extern abgewickelt. Die App speichert
   die bestätigten Beträge und führt keine Terminalaktionen durch.
5. Über „Verlauf“ einen Verkauf stornieren und den Grund angeben.
   Die Gegenbuchung erhält eine eigene Nummer und verweist auf das Original.
   Zahlungsanteile, Umsatz und Steuer werden mit umgekehrtem Vorzeichen erfasst.
   Die Kartenerstattung bleibt offen. Terminalstatus prüfen und die Erstattung
   nach erfolgreicher Rückzahlung im Verlauf gesondert bestätigen.

## Steuerbeispiele

Für den Demo-Kornspitz nehmen wir eine nach KN 1905 90 30 begünstigte Rezeptur
und eine Lieferung zum Mitnehmen ab 1. Juli 2026 an. Die konkrete Einstufung
ist vor einem echten Einsatz anhand der Produktdaten zu prüfen. Das Beispiel
verwendet 4,9 % für das unbelegte Gebäck und 10 % bei „Service vor Ort“
(Restaurationsleistung) oder der Variante mit Butter. Die Auswahl erfolgt am
Stift der Position. Siehe [BMF zur Lebensmittellieferung](https://www.bmf.gv.at/rechtsnews/steuern-rechtsnews/aktuelle-infos-und-erlaesse/fachinformationen---umsatzsteuer/umsatzsteuersenkung-auf-ausgewaehlte-nahrungsmittel.html).
Für einfachen Ayran als Joghurtgetränk sind 10 % hinterlegt
([UStR Rz 1173d](https://findok.bmf.gv.at/findok/resources/pdf/e13778e5-c8ce-460d-87cb-fbf73d461300/19969.22.1.pdf#page=381)).
SQLite speichert Steuersätze in Promille. Das Kennzeichen `is_demo_bar_sale`
umfasst auch Kartenumsätze nach [§ 131b BAO](https://www.ris.bka.gv.at/NormDokument.wxe?Abfrage=Bundesnormen&Gesetzesnummer=10003940&Paragraf=131b).
Die Bargeldbewegung ergibt sich aus den verbuchten Anteilen mit `method='cash'`.

Die lokale Datenbank liegt unter Linux standardmäßig in
`~/.local/share/at.imbuss-bude.kasse/demo.sqlite3`. Die erste Öffnung
übernimmt frühere Demo-Barverkäufe mit Barzahlung und ergänzt die USt
anhand des Demokatalogs. Rabattcent werden proportional zum Positionsbrutto
verteilt. Restcent gehen zuerst an die größten Divisionsreste, bei Gleichstand
entscheidet die Positionsreihenfolge. Die Kasse berechnet die enthaltene USt
je Satz aus dem rabattierten Brutto und rundet kaufmännisch auf Cent.

Die folgenden Abfragen zeigen Verkäufe und Positionen in einem SQLite-Client.

```sql
SELECT id, created_at, total_cents, reversal_of_sale_id, reversal_reason FROM sales ORDER BY id DESC;
SELECT sale_id, method, amount_cents, tendered_cents, change_cents FROM payments;
SELECT sale_id, vat_permille, gross_cents, net_cents, vat_cents FROM sale_vat;
SELECT sale_id, name, quantity, unit_price_cents, line_total_cents
FROM sale_lines ORDER BY sale_id DESC, line_index;
```

## Automatische lokale Sicherung

Beim Start, nach einer Sortimentsänderung und alle fünf Minuten bei laufender
Desktop-App prüft die Kasse die Sicherung. Sie erstellt bei geändertem Stand
oder spätestens nach 24 Stunden eine neue Kopie in
`sicherungen/stand-<Zeitstempel>` neben den lokalen Datenbanken. Die Zahl
im Ordnernamen ist der Startzeitpunkt der Sicherung in Nanosekunden seit
1970 UTC. Für die Kopie beider Dateien hält die Kasse die Schreibsperre.
Beim ersten Start und bei großen Beständen kann das Speichern kurz warten.

Die Kasse prüft beide SQLite-Dateien, die gemeinsame Kennung, den Zähler
und die letzte bestätigte Buchung. Auf einer weiteren temporären Kopie
probt sie den Neustart und liest das Sortiment, alle Parkbestellungen und
alle Seiten des Verkaufsverlaufs. Erst danach erhält der Satz die Datei
`geprueft` und seinen endgültigen Ordnernamen.

Auch wenn seit der letzten Sicherung keine Daten geändert wurden, prüft die
Kasse die Kassenkennung und den Prüfvermerk und erprobt die Wiederherstellung
in einem getrennten Ordner. Fehlt ein aktueller, wiederherstellbarer Stand,
legt sie vor der Bereinigung eine neue Sicherung an. Der aktuelle Stand und die zwei
jüngsten wiederherstellbaren Vorgänger dieser Kasse bleiben erhalten.
Fremde und beschädigte Stände bleiben unverändert und zählen dabei nicht mit.
Sie können daher zusätzlichen Speicherplatz belegen. Bei einem Fehler erscheint ein
Hinweis mit „Sicherung prüfen“. Fehlt eine aktuelle geprüfte Sicherung,
weist die Kasse auf die Überfälligkeit hin. Freien Platz und Schreibrechte
prüfen und „Sicherung prüfen“ wählen. Damit wiederholt die Kasse auch eine
fehlgeschlagene Bereinigung, ohne dass dafür ein neuer Verkauf nötig ist.

Lokale Kopien enthalten auch die RKSV-Konfiguration und den AES-Schlüssel.
Das Gerät und den Datenordner vor unbefugtem Zugriff schützen. Wird die
Festplatte beschädigt, können alle lokalen Kopien zusammen verloren gehen.

### Geschützte Sicherung auf einem getrennten Medium

1. Offene Entwürfe parken und Zahlungen nach Möglichkeit abschließen. Unter
   **Schicht → Datensicherung** einen vollständigen Dateipfad auf einem
   angeschlossenen Laufwerk angeben, etwa `/media/USB/stand-2026-12-19.imbuss`.
   Für jeden Stand einen neuen Dateinamen wählen.
2. Ein langes, eigenes Passwort (mindestens zehn Zeichen) zweimal eingeben.
   Getrennt verwahren. Ohne Passwort ist die Sicherung nicht nutzbar.
3. **Sicherung erstellen** wählen, danach **Diese Datei jetzt prüfen**.
   Passwort erneut eingeben und **Sicherung prüfen** wählen. Datum,
   Kassennummer, letzte Fiskalbelegnummer, Verkäufe und Parkbestellungen
   vergleichen. Erst danach das Medium sicher auswerfen. Regelmäßig und
   insbesondere nach Schichtende wiederholen.
4. Bei Speicherfehlern freien Platz auf Kasse und Medium sowie Schreibrechte
   prüfen. Scheitert die **Prüfung** an Platzmangel, Speicherplatz auf dem
   Kassengerät freigeben und dieselbe Datei mit Passwort erneut prüfen.
   Bei einer neueren Dateiversion zuerst die Kassen-App aktualisieren.
   Bei beschädigter Datei eine weitere Kopie prüfen. Die letzte
   funktionierende Sicherung behalten. Ungeparkte Entwürfe und Änderungen
   nach dem Sicherungszeitpunkt sind nicht enthalten. DEP-Dateien und
   CSV-Exporte separat aufbewahren.

Die portable Datei enthält beide SQLite-Datenbanken samt Belegen,
Einstellungen und Journal. Die Kasse verwendet Argon2id und
XChaCha20-Poly1305. Für die Probeöffnung braucht sie zusätzlichen lokalen
Speicher für temporäre Datenbankkopien. Das Archiv wird im Arbeitsspeicher
verarbeitet. Beim Einlesen gilt eine Obergrenze von 2 GiB.

### Wiederherstellung auf einem Ersatzgerät

1. Alte Kasse außer Betrieb nehmen und den vollständigen Datenordner
   einschließlich WAL-Dateien getrennt erhalten. Den letzten Originalbeleg
   und unabhängige Aufzeichnungen zum Vergleich bereithalten.
2. Auf einer unbenutzten Installation vor der ersten Änderung **Schicht →
   Datensicherung** öffnen. Datei und Passwort eintragen. **Sicherung prüfen**
   wählen und den Datenstand abgleichen. Nur wenn alle Vorgänge enthalten
   sind, das Kontrollkästchen aktivieren und die Wiederherstellung bestätigen.
3. Die Kasse prüft die Sicherung erneut und übernimmt das Datenbankpaar in
   einem Schritt in den Unterordner `Bestand`. Ab jetzt liegen dort auch die
   lokalen Sicherungen und Exporte. Das ursprüngliche leere Paar bleibt inaktiv.
   Nach einer Unterbrechung die App neu starten und den angezeigten Stand prüfen.
   Die Kasse bereinigt dabei ihre markierten Importordner. Vor der Umschaltung
   bleibt die bisherige Installation aktiv. Erfolgte der Wechsel bereits,
   setzt die Kasse die Aktivierung mit gesperrtem Verkauf fort. Eine nach
   einem abgebrochenen Export verbliebene verschlüsselte Datei mit der
   Endung `.teil` ist keine veröffentlichte Sicherung.
4. Der Verkauf bleibt gesperrt. Bei Fiskalbelegen den QR-Inhalt des letzten
   tatsächlich ausgegebenen Originalbelegs scannen oder einfügen. Ohne
   Fiskalbelege den letzten Stand anhand der Aufzeichnungen prüfen. Erst nach
   diesem unabhängigen Vergleich bestätigen. Bei Abweichung keine Zahlung
   anfordern. Den neuesten vollständigen Stand beschaffen und auf einer
   unbenutzten Installation prüfen.
5. Übernommene Zahlungen mit Terminal und Bargeld abgleichen. Den Tagesbericht,
   offene Schicht und Parkbestellungen kontrollieren. Die frühere Kasse darf
   nicht parallel weiterbuchen.

`register.control` hält lokal die gemeinsame Kennung, Generation und das
Ende der Fiskalkette fest. Nach einer Freigabe bleiben auch deren Zeitpunkt,
Nachweisart und die damalige Anzahl der Fiskalbelege dokumentiert.
So erkennt die Kasse auch das gemeinsame Zurücksetzen
beider Datenbanken gegenüber diesem Kontrollstand. Keine Kontroll- oder
Markierungsdateien aus Sicherungen kopieren. Eine Ersatzkasse ohne eigene
Vorgeschichte kann neuere Vorgänge auf einem anderen Gerät nicht selbst
erkennen. Ein QR-Code aus der importierten Sicherung reicht für den
unabhängigen Vergleich nicht aus.

## Wiederaufnahme eines Verkaufs

Vor der Verkaufsbuchung schreibt die Kasse die Bestellung samt Buchungs-ID
in `checkout.sqlite3`. Diese Datei liegt im selben geschützten Verzeichnis
wie `demo.sqlite3`. Beide Dateien gehören zusammen. Beim Start und nach
einem Speicherfehler gleicht die Kasse den letzten Vorgang mit den
gespeicherten Verkäufen ab.

- Bei alten Dateien ohne gemeinsame Kassenkennung kann die Kasse eine
  offene Zahlung ohne Parkbestellung nicht automatisch zuordnen. Der Start
  hält dann bei „Gehören beide Dateien zur selben Kasse?“ an. Vergleichen
  Sie die offene Zahlung mit dem Terminal bzw. dem erhaltenen Bargeld und den
  letzten Beleg mit Ihren eigenen Aufzeichnungen. Nur wenn beide Dateien
  nachweislich zur gleichen Kasse und zum gleichen Stand gehören, das
  Kontrollkästchen antippen und „Dateien verbinden“ wählen. Diese Freigabe
  löst noch keine Buchung aus. Ändert sich der Inhalt vor der Freigabe,
  müssen Sie ihn erneut prüfen.
- Bei Zweifeln „Gesperrt lassen“ wählen, die App beenden und die Herkunft
  beider Dateien klären. Keine Zahlung erneut anfordern.
- Nach einem Versionswechsel kann auch eine bereits erfasste Bar- oder
  Kartenzahlung aus Phase 2 offen sein. Namen der Parkbestellung, Positionen,
  Betrag und Zahlungsart prüfen und „Verkauf fortsetzen“ wählen. Kein weiteres
  Geld annehmen. Die Kasse übernimmt die ursprüngliche Buchungs-ID und entfernt
  die zugehörige Parkbestellung erst beim Verkauf. Für offene Vorgänge mit
  Ayran und Kornspitz folgt die USt derselben Umstellung wie die Parkpositionen.
  Bereits gebuchte Verkäufe behalten ihre ursprünglichen Steuersätze.
- Bei einer fehlenden Parkreferenz in einer gespeicherten Reservierung oder
  einer Journalanfrage mit Zahlungsdaten sperrt die Kasse die Buchung.
  Ein ausdrücklich gespeichertes `parkedOrderId: null` bezeichnet einen
  Verkauf ohne Parkbestellung. Bei widersprüchlichen Daten den gemeinsamen
  Bestand prüfen lassen und keine neue Zahlung auslösen.
- Eine fehlende oder abweichende Datenbank sperrt den Start. Für die Wiederherstellung
  einen gemeinsamen konsistenten Stand beider Datenbanken verwenden.
- „Zahlung abgleichen“ zeigt den vorbereiteten Betrag und eine gegebenenfalls
  gespeicherte Terminalbestätigung. Vor dem Fortsetzen die tatsächlich erhaltenen
  Beträge prüfen. Über „Zahlung klären“ nur nach Ausschluss einer Zahlung oder
  vollständiger Rückzahlung zur Bearbeitung zurückkehren.
- Bei „Buchungsstatus ungeklärt“ das Speicherproblem beheben und „Erneut prüfen“ wählen.
- Bei einer offenen Buchung mit „Verkauf fortsetzen“ die unveränderte Buchung abschließen. Keine erneute Zahlung anfordern.
- Bei einem bereits gespeicherten Verkauf die angezeigte Nummer und den Betrag prüfen.
  Mit „Neue Bestellung“ wird die Kasse für den nächsten Verkauf freigegeben.

## Aufbau und Prüfungen

- `app/components/` enthält die Touch-Oberfläche, `app/domain/` die Berechnung in Cent und die Katalogprüfung. Die Verwaltung liegt in `app/components/catalog/`.
- `src-tauri/src/` prüft Artikel und Preise, berechnet Summen erneut und speichert Verkauf und Positionen in einer SQLite-Transaktion. Ein unveränderter Wiederholungsversuch verwendet dieselbe Buchungs-ID.
- Die [Zielbilder der Bedienelemente](docs/bedienelemente.md) beschreiben die Vergleichsansichten, Testdaten und Fenstergrößen.
- `tests/` prüft Rechenregeln und Bedienabläufe. Die Rust-Tests arbeiten mit eigenen temporären Datenbanken. Der [Desktop-Test](tests/desktop/README.md) prüft den vollständigen Verkaufsweg und Prozessabbrüche.

```sh
npm run lint
npm run typecheck
npm test
# Unter Linux nach dem Release-Build
npm run test:desktop
bash tests/desktop/trading-day.sh
cd src-tauri
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

## Bildschirmtastatur

Unter **Schicht → Einstellungen** gilt anfangs **Automatisch**. Finger und
Stift öffnen beim Antippen eines Eingabefelds die Tastatur. **Immer** schließt
Maus und Tastaturfokus ein, **Aus** deaktiviert die eingeblendete Tastatur.
Die Auswahl liegt im Kassenbestand (Schema 11) und verändert keinen Gerätetest.
Der Ziffernblock im Zahlungsdialog bleibt verfügbar. Bei **Bar + Karte** zuerst
das gewünschte Feld antippen. Die Beschriftung über dem Block zeigt das Ziel.

## Mitarbeiter und Übergabe

Ohne Mitarbeiter bleibt die Bedienung anonym. Unter **Schicht → Mitarbeiter**
zuerst eine Leitung anlegen. Die Leitung verwaltet das Team, das Sortiment,
den Belegkopf und die Einstellungen. Mit einer optionalen PIN (4 bis 6 Ziffern)
lässt sich die Auswahl absichern. Nach dem Start oben einen Namen wählen.
Die Kasse speichert die Bedienung bei Verkauf, Storno, Kassenbewegung und
Schichtbeginn bzw. -ende. Eine reservierte Zahlung behält ihre Zuordnung.
**Schicht übergeben** übernimmt den gezählten Endbestand als Vorschlag.

## Arbeitszeit

Den eigenen Namen oben antippen und **Kommen**, **Pause**, **Pause Ende**
oder **Gehen** wählen. Zeiterfassung und Kassenschicht sind unabhängig.
Unter **Schicht → Mitarbeiter** lassen sich Zeiten für einen Zeitraum als
CSV exportieren. Die Leitung kann Einträge mit Begründung korrigieren.

## Kartenzahlung auswählen

Die Taste **Karte** über **Kassieren** reserviert den Gesamtbetrag. Bei eingerichtetem
Leser stehen die Taste mit dem Anbieternamen und **Karte manuell** zur Wahl.
Auch unter **Kassieren → Karte** und **Bar + Karte** lässt sich der Weg wählen.
Vor der Reservierung prüfen. Nur beim manuellen Weg den Betrag am externen
Terminal eingeben und nach Erfolg bestätigen. Nach einem Neustart eine offene
Zahlung abgleichen, nie ein zweites Mal anfordern. Bei Storno entscheidet der
ursprüngliche Zahlungsweg über die Erstattung.

## Direktdruck

Unter Windows nach bestätigtem Gerätetest als Leitung **Schicht →
Einstellungen → Bondruck** öffnen. Bei **Direkt** ist der Kundenbeleg
bei jedem Verkauf voreingestellt. Alternativ nie automatisch, ab einem
Betrag oder für ausgewählte Zahlungsarten drucken. Der automatische
Küchenbon ist separat einschaltbar. Andere Systeme verwenden den Druckdialog.

Bei Direktdruck lösen **Beleg**, **Küchenbon** und **Kopie** sofort einen
Auftrag aus. Papier prüfen. Bei fehlender Ausgabe zuerst die Warteschlange
prüfen. Die Kasse wiederholt den Auftrag nicht automatisch. Keine Zahlung
wiederholen. Über den Verlauf bleibt der Nachdruck möglich.

## Kassenbericht und Gruppenprüfung

Unter **Schicht → Tagesbericht** ein Bezugsdatum und dann **Tag**, **Woche**
(Montag bis Sonntag), **Monat**, **Jahr** oder **Zeitraum** wählen. Von und
Bis schließen beide Wiener Kalendertage ein. Mehrtägige Berichte zeigen
Summen. Die Kasse prüft trotzdem jeden Beleg. Für einzelne Kopien **Tag**
wählen. Die Auswahl eines Bedieners beschränkt die Auswertung nach Prüfung
des Gesamtzeitraums. Stornos zählen beim Bediener der Gegenbuchung.

**Warengruppen** und **Artikel** zeigen Mengen und Bruttoumsatz nach Rabatt
und Storno. Beim Upgrade werden frühere Positionen dem aktuellen Sortiment
zugeordnet, fehlende Zuordnungen heißen „Ohne Warengruppe“. Danach bleibt
die Zuordnung vom Verkauf erhalten. Kassenbericht, Gruppenprüfung und
Schichtabschluss getrennt drucken. Der CSV-Export enthält die Summen.

## Münzliste

Zur Eröffnung und zum Abschluss die Summe direkt eingeben oder **Münzliste**
wählen. Die Stückzahlen für Scheine und Münzen von 500 € bis 1 Cent eingeben,
Gesamtbetrag prüfen und **Übernehmen** antippen. Eine direkte Änderung der
Summe verwirft die Liste. Die gespeicherten Listen stehen im CSV und auf dem
gedruckten Schichtabschluss.

## Aktionen und freie Artikel

Unter **Sortiment → Aktionen → + Aktion** Name, Taste, Warengruppe und
Komponenten wählen. Den Bruttopreis eingeben. Die Aufteilung folgt den
Listenpreisen, verbleibende Cent gehen an die größten Reste. Teilpreise
bei Bedarf ändern. Jeder Anteil muss mindestens einen Cent betragen.
**Übernehmen** und im Sortiment **Speichern** wählen. An der Kasse ändert
eine Mengenänderung alle Teile derselben Aktion. Der Bericht weist Aktionen
zusätzlich aus. Die Umsätze zählen bei den jeweiligen Komponenten.

Für **Diverses** einen Artikel je Steuersatz ohne Extras anlegen und
**Freier Preis und Text beim Verkauf** aktivieren. An der Kasse den
passenden Steuersatz wählen, Text und Preis eingeben und übernehmen.
Im Bericht unter **Freie Artikel** prüfen.

## Fremdwährung

Als Leitung unter **Schicht → Einstellungen** Code, Name und Eurokurs je
Einheit mit vier Nachkommastellen eintragen und die Währung aktivieren.
Die Umrechnung erfolgt offline mit dem eingetragenen Kurs. Nur Währungen
mit zwei Nachkommastellen verwenden. Bei **Bar** und **Bar + Karte** die
Währung auswählen und den erhaltenen Betrag eingeben. Die Kasse rundet
den Gegenwert auf ganze Eurocent ab. Rückgeld und Storno immer in Euro
auszahlen. Beleg, Umsatz und Steuer bleiben in Euro.

Beim Kassensturz Euro und jede Fremdwährung getrennt zählen. Der vollständige
Gegenwert der angenommenen Fremdwährung ist im Euro-Soll abgezogen.
Auch nach einem Storno bleibt die Fremdwährung bis zum Abschluss in der
Lade. Beim Abschluss alle Fremdwährungen entnehmen und nur Euro übergeben.
Die Berichte und CSV zeigen je Währung die Beträge und den gebuchten
Euro-Gegenwert.
