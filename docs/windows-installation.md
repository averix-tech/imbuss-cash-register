# Imbuss auf Windows-Touchterminals

Diese Anleitung beschreibt Bau, Installation ohne Netz, Start, Update,
Deinstallation und Abnahme der Kasse auf einem Windows-x64-Terminal. Bedienung,
RKSV-Inbetriebnahme und Datensicherung stehen im [Standhandbuch](standhandbuch.md).

> **Vor dem Live-Betrieb beachten**
>
> - Der Installer ist **nicht codesigniert**. Windows SmartScreen warnt beim
>   Start. Die Prüfsumme über einen unabhängigen, vertrauenswürdigen Kanal beziehen.
> - Installation, Start, Touchbedienung, Skalierung, Druck, Kassenlade und
>   Signaturkarte sind **auf echter Windows-Hardware noch nicht geprüft**.
>   Die Abnahme in Abschnitt 8 ist vor dem ersten Verkauf vollständig
>   durchzuführen und zu protokollieren.
> - Die Rust-Tests laufen unter Windows erst im Buildjob. Ein Ergebnis von
>   einem echten Windows-Lauf liegt noch nicht vor.

## 1. Lieferumfang

| Datei | Zweck |
| --- | --- |
| `Imbuss_<Version>_x64-setup.exe` | Deutscher Installer (NSIS) mit Programm, Oberfläche und WebView2-Offline-Installer |
| `Imbuss_<Version>_x64-setup.exe.sha256` | SHA-256-Prüfsumme des Installers |
| `scripts/windows/verify-installer.ps1` | Prüft die Prüfsumme offline am Terminal |
| `scripts/windows/check-terminal.ps1` | Prüft Windows, WebView2, Bildschirm, Touch, Smartcard-Dienst, Kartenleser, Drucker und Datenordner |

Diese vier Dateien zusammen auf einen USB-Stick kopieren. Die Oberfläche ist
im Programm eingebettet. Am Terminal werden weder Internet noch Node.js noch
ein Server benötigt.

Eigenschaften des Installers:

- Windows 10 ab Version 1809 oder Windows 11, jeweils x64.
- Installation für alle Benutzer nach `C:\Program Files\Imbuss`
  (Administratorrechte nötig). Startmenü- und Desktopverknüpfung „Imbuss“.
- Fehlt die WebView2-Laufzeit, installiert der Installer sie offline aus der
  eingebetteten Microsoft-Datei. Dadurch ist der Installer rund 290 MB groß,
  das Programm selbst etwa 15 MB.
- Ältere Versionen lassen sich nicht über eine neuere installieren.
- Die App-ID bleibt `at.imbuss-bude.kasse`. Daraus folgt der Datenordner.

## 2. Datenablage

Die Kassendaten liegen **pro Windows-Benutzer** unter

```
%LOCALAPPDATA%\at.imbuss-bude.kasse
```

also z. B. `C:\Users\Kasse\AppData\Local\at.imbuss-bude.kasse`. Dort befinden
sich die Datenbanken (`demo.sqlite3`, `checkout.sqlite3` samt WAL-Dateien),
`register.control`, die automatischen Sicherungen in `sicherungen\`, nach einer
Wiederherstellung der Unterordner `Bestand\` sowie der WebView-Zwischenspeicher
in `webview\`. Das Programmverzeichnis enthält keine Kassendaten.

Folgen daraus:

- Die Kasse immer mit **demselben Windows-Konto** betreiben. Ein anderes Konto
  sieht eine leere Kasse.
- Updates und Deinstallation lassen diesen Ordner unangetastet (Abschnitt 6
  und 7).
- Der Ordner unterliegt der Aufbewahrungspflicht. Er gehört nicht in einen
  Cloud-Sync-Ordner und darf nicht von Bereinigungsprogrammen geleert werden.

## 3. Installer bauen

Der Build erfolgt auf einem Windows-x64-Rechner mit Internet. Benötigt werden:

- Node.js 26.13.1 mit npm (mindestens 22.12)
- Rust 1.100.0 über rustup mit Ziel `x86_64-pc-windows-msvc`
- Visual Studio Build Tools 2022 mit „Desktopentwicklung mit C++“ und Windows-SDK
- WebView2-Laufzeit (unter Windows 11 vorhanden)

PC/SC benötigt unter Windows keine zusätzlichen Pakete. `winscard.dll` ist Teil
des Systems. Die Visual-C++-Laufzeit wird statisch eingebunden.

Im Projektverzeichnis in PowerShell:

```powershell
npm run desktop:build:windows
```

Das ruft `scripts\windows\build-installer.ps1` auf und führt aus:

1. `rustup target add x86_64-pc-windows-msvc`
2. `npm ci` nach `package-lock.json`
3. `cargo fetch --locked` nach `src-tauri\Cargo.lock`
4. `npm run lint`, `npm run typecheck`, `npm test` und `cargo test --locked`
   für Kasse, `rksv-core` und `rksv-signer` (`-SkipTests` überspringt das,
   nur für Wiederholungen)
5. `tauri build --target x86_64-pc-windows-msvc -- --locked`: Nuxt-Oberfläche
   statisch erzeugen, Release-Binary bauen, NSIS-Installer mit den Einstellungen
   aus `src-tauri\tauri.windows.conf.json` erstellen
6. SHA-256-Prüfsumme schreiben und Signaturstatus anzeigen

Ergebnis:

```
src-tauri\target\x86_64-pc-windows-msvc\release\bundle\nsis\Imbuss_<Version>_x64-setup.exe
src-tauri\target\x86_64-pc-windows-msvc\release\bundle\nsis\Imbuss_<Version>_x64-setup.exe.sha256
```

Derselbe Ablauf läuft im GitHub-Workflow `.github/workflows/windows-release.yml`
(manuell, bei Tags `v*` und bei Änderungen an Tauri- oder Builddateien). Das
Artefakt `imbuss-windows-x64-<Commit>` enthält Installer, Prüfsumme, Prüfhilfen und Handbücher und
wird 30 Tage aufbewahrt. Der Job installiert die Kasse auf dem frischen
Windows-Runner und prüft, ob Fenster, Datenbanken und Kontrollstand erscheinen.
Der Runner hat Netz und ersetzt die Offline-Abnahme in Abschnitt 8 nicht. Gleiche Quellen, gleiche Sperrdateien und gleiche
Werkzeugversionen ergeben denselben Programmstand. Ein bitgleicher Installer
ist nicht garantiert, da Zeitstempel und der beim Build geladene
WebView2-Installer eingehen. Maßgeblich ist daher die Prüfsumme des
tatsächlich verteilten Installers.

Beim Push eines Tags wie `v0.2.0` hängt der Workflow nach erfolgreicher Prüfung
den Installer und seine Prüfsumme an das zugehörige GitHub-Release an.
Die Version im Tag muss zur Installer-Version passen. Fehlt das Release,
legt der Workflow einen Entwurf mit beiden Dateien an. Vorhandene Dateien
gleichen Namens werden nicht überschrieben. Manuelle Builds und Pull Requests
erzeugen nur das Actions-Artefakt.

Die Linux-Fassung baut unverändert mit `npm run desktop:build` ohne Paket.

### Probebuild unter Linux

Zum Prüfen von Konfiguration und Installer ohne Windows-Rechner:

```sh
sudo apt install nsis lld llvm clang
rustup target add x86_64-pc-windows-msvc
cargo install --locked cargo-xwin
npm run desktop:build:windows-cross
```

Dieser Weg ist von Tauri als experimentell gekennzeichnet und ersetzt weder
die Windows-Tests noch die Abnahme. Für ausgelieferte Installer den
Windows-Build verwenden.

### Codesignatur

Es ist **keine Codesignatur eingerichtet**. Für den Live-Betrieb wird ein
Code-Signing-Zertifikat (OV oder EV) empfohlen. Es kann über
`bundle.windows.certificateThumbprint`, `digestAlgorithm` und `timestampUrl`
oder `signCommand` in `tauri.windows.conf.json` ergänzt werden. Bis dahin
gilt: nur Installer verwenden, deren Prüfsumme mit der aus dem Buildjob
übereinstimmt.

## 4. Installation ohne Netz

1. Terminal vom Netz trennen (WLAN aus, Kabel ab). Mit dem Konto anmelden,
   unter dem später kassiert wird.
2. USB-Stick einstecken. PowerShell öffnen und die Prüfsumme kontrollieren:

   ```powershell
   powershell -ExecutionPolicy Bypass -File E:\verify-installer.ps1 -Path E:\Imbuss_0.2.0_x64-setup.exe
   ```

   Nur bei „Prüfsumme stimmt.“ und Übereinstimmung mit dem separat bezogenen Buildwert fortfahren. Eine mitgelieferte Prüfsumme allein belegt keine Herkunft.
3. Installer doppelt antippen. Bei einer SmartScreen-Warnung Freigabe und
   Herkunft durch die verantwortliche Leitung prüfen lassen. Die Benutzerkontensteuerung mit einem
   Administratorkonto bestätigen.
4. Den Schritten des deutschen Installers folgen. Fehlt WebView2, wird sie
   still aus dem Installer nachinstalliert. Das dauert bis zu einige Minuten.
5. Am Ende „Imbuss ausführen“ aktiviert lassen oder die Kasse über die
   Desktopverknüpfung starten.

Unbeaufsichtigte Installation durch Administratoren:
`Imbuss_0.2.0_x64-setup.exe /S`. Der Rechner benötigt auch dafür kein Netz.

## 5. Erster Start und Einrichtung

1. Die Kasse startet maximiert und ohne Netzverbindung. Sie legt den
   Datenordner aus Abschnitt 2 an.
2. Die geführte Ersteinrichtung führt durch Betrieb und Belegkopf, Sortiment
   und Kassentasten, Drucker und Kassenlade sowie einen Probelauf. Alle
   Schritte funktionieren offline.
3. Bondrucker: Windows-Treiber des Herstellers installieren, Papierbreite
   (meist 80 mm) im Treiber einstellen und den Drucker als **Standarddrucker**
   setzen. Die Kasse druckt Belege über den Windows-Druckdialog der WebView.
   Ladenöffnung im Treiber für Dokumentbeginn und -ende **deaktivieren**.
   Unter **Schicht → Geräte** Testbon und Kassenlade prüfen und das
   [Hardwareprotokoll](geraeteabnahme.md) ausfüllen. Nur „Lade öffnen“
   löst den Impuls aus.
4. Signaturkarte (RKSV): Lesertreiber installieren, A-Trust a.sign RK CHIP
   einstecken. Unter **Schicht → RKSV** zuerst die Betriebsdaten speichern.
   In **Schritt 2 – Signaturgerät & Zertifikat** die **Karten-PIN** (4 oder 6
   Ziffern) eingeben und **PIN speichern und prüfen** wählen. Dann
   **Signaturgerät prüfen** und gemäß [README](../README.md#rksv-inbetriebnahme)
   fortfahren. Ein Neustart ist für die Übernahme der PIN nicht erforderlich.

   Die Windows-Anmeldeinformationsverwaltung speichert die geprüfte PIN für
   das Kassenkonto auf diesem Gerät. Bei **nur für diese Sitzung** die PIN
   nach jedem Neustart unter **Schicht → RKSV** erneut eingeben. Auch nach
   einem Geräte- oder Kontowechsel die PIN vor dem ersten Verkauf einrichten.
   Sie wird nicht mit der Kassensicherung übertragen.

   Beide Umgebungsvariablen sind optional. `RKSV_READER` wählt den Leser per
   Namen aus. `RKSV_CARD_PIN` dient als Ersatz, wenn keine gespeicherte PIN
   verfügbar ist. Eine alte PIN aus den Benutzer-Umgebungsvariablen entfernen,
   sobald die dauerhafte Einrichtung bestätigt ist. Programme des Kontos
   können die Variable lesen.
5. `check-terminal.ps1` ausführen und das Ergebnis ins Abnahmeprotokoll
   übernehmen:

   ```powershell
   powershell -ExecutionPolicy Bypass -File E:\check-terminal.ps1
   ```

### Windows für den Standbetrieb einstellen

- **Anzeige → Skalierung**: Die Kasse braucht mindestens 940 × 640 logische
  Pixel ohne Taskleiste. Geeignet sind z. B. 1024 × 768 oder 1366 × 768 bei
  100 %, 1920 × 1080 bei bis zu 150 %. 1366 × 768 bei 125 % ist zu niedrig.
  `check-terminal.ps1` meldet das.
- **Energie**: Ruhezustand und Bildschirmabschaltung während der
  Öffnungszeiten deaktivieren. USB-Energiesparen für Kartenleser und Drucker
  im Geräte-Manager ausschalten.
- **Windows Update**: Nutzungszeit auf die Öffnungszeiten legen, damit kein
  Neustart während des Verkaufs erfolgt.
- **Bildschirmtastatur**: Unter Windows 11 „Bildschirmtastatur anzeigen, wenn
  keine Tastatur angeschlossen ist“ aktivieren, damit Eingabefelder per Touch
  bedienbar sind.
- **Autostart** (optional): Verknüpfung in `shell:startup` des Kassenkontos
  ablegen.
- **Smartcard-Dienst**: `SCardSvr` darf nicht deaktiviert sein.

## 6. Update unter Erhalt der Kassendaten

Ein Update ersetzt nur das Programmverzeichnis. Der Datenordner bleibt
erhalten, die Kasse übernimmt Datenbanken und Einstellungen beim Start.

Beim ersten Wechsel auf den Namen **Imbuss** kann Windows die frühere
Version als separate Anwendung führen. Nach der Sicherung die bisherige
Kasse schließen und die alte Programmversion über **Installierte Apps**
deinstallieren, falls sie noch vorhanden ist. Den Datenordner unverändert
lassen und Imbuss mit demselben Windows-Benutzerkonto starten.

1. Update außerhalb der Öffnungszeiten durchführen. Schicht abschließen,
   Tagesbericht erstellen.
2. Unter **Schicht → Datensicherung** eine geschützte Sicherung auf einem
   getrennten Medium erstellen und mit **Diese Datei jetzt prüfen**
   bestätigen.
3. Kasse beenden. Läuft `imbuss.exe` noch, fordert der Installer zum
   Beenden auf. Die Kasse nicht über den Task-Manager abschießen, solange
   ein Verkauf offen ist.
4. Prüfsumme des neuen Installers kontrollieren (Abschnitt 4, Schritt 2) und
   den Installer starten. Bei bestehender Installation fragt er, ob die
   vorhandene Version vorher entfernt werden soll. Beide Wege lassen den
   Datenordner unverändert.
5. Kasse starten. Versionsnummer, Artikel, letzte Belege, Tagesbericht und
   RKSV-Status kontrollieren. Erst danach wieder verkaufen.

Ein Rückschritt auf eine ältere Version ist gesperrt, weil eine neuere
Version die Datenbanken bereits umgestellt haben kann. Im Fehlerfall die
neuere Version erneut installieren oder nach README „Wiederherstellung auf
einem Ersatzgerät“ vorgehen.

## 7. Deinstallation

**Einstellungen → Apps → Installierte Apps → Imbuss → Deinstallieren.**

- Programmdateien, Verknüpfungen und Registrierungseinträge werden entfernt.
- Der Datenordner `%LOCALAPPDATA%\at.imbuss-bude.kasse` **bleibt immer
  erhalten**. Das Kästchen „App-Daten löschen“ im Deinstallationsdialog und
  der Schalter `/DELETEAPPDATA` sind durch `scripts/windows/installer-hooks.nsh`
  wirkungslos. Das Protokoll zeigt „Kassendaten bleiben erhalten“.
- Eine erneute Installation unter demselben Konto setzt mit den vorhandenen
  Daten fort.

Zur [Aufbewahrung von Belegen](https://www.usp.gv.at/themen/steuern-finanzen/steuerliche-rechte-und-pflichten/registrierkassen.html) die geltenden Fristen beachten. Den Ordner erst nach der
Außerbetriebnahme der Kasse in FinanzOnline, einem abschließenden DEP-Export,
einer geprüften Sicherung und Ablauf der Aufbewahrungsfrist manuell löschen.

## 8. Abnahme auf einem sauberen Windows-Gerät

Vor dem ersten echten Verkauf auf dem Zielgerät durchführen. Jeden Punkt mit
Datum, Ergebnis und Kürzel protokollieren.

**Ausgangslage:** frisch installiertes Windows 10 (ab 1809) oder 11 x64 mit
Touchbildschirm, Bondrucker samt Kassenlade, PC/SC-Kartenleser. Keine frühere
Imbuss-Installation, kein Datenordner. Netzwerk getrennt.

| Nr. | Prüfung | Erwartung |
| --- | --- | --- |
| 1 | `verify-installer.ps1` vom USB-Stick | „Prüfsumme stimmt.“ |
| 2 | `check-terminal.ps1` vor der Installation | keine FEHLER außer fehlender Kasse |
| 3 | Installation offline wie Abschnitt 4 | deutscher Installer, keine Netzanfrage, WebView2 bei Bedarf offline installiert |
| 4 | Start über Desktopverknüpfung | Kasse maximiert in unter 10 s, Ersteinrichtung sichtbar, keine Fehlermeldung |
| 5 | Skalierung 100 %, 125 % und 150 % (soweit vom Bildschirm unterstützt) | alle Tasten vollständig sichtbar und antippbar, Dialoge passen auf den Bildschirm; bei zu kleiner Fläche meldet `check-terminal.ps1` FEHLER |
| 6 | Touch: Artikel, Beilagen, Menge, Zahlung, Bildschirmtastatur in Eingabefeldern | jede Berührung löst genau eine Aktion aus, kein Zoom, keine Textmarkierung beim Wischen |
| 7 | Ersteinrichtung: Betrieb, Sortiment, eigene Taste anlegen | Änderungen nach Neustart vorhanden |
| 8 | Gerätetest Drucker | Testbeleg mit Umlauten und lesbarem QR-Code |
| 9 | Kassenlade laut [Geräteprotokoll](geraeteabnahme.md) prüfen. Nach den Fehlertests Testbon und Lade erneut bestätigen, Kasse neu starten und in der Demoschicht einen Barverkauf buchen. | „Lade öffnen“ erscheint und löst genau einen Impuls aus. Die Lade schließt mechanisch sauber. |
| 10 | Papier entnehmen, Barverkauf abschließen, Druck schlägt fehl; Papier einlegen, Beleg erneut drucken | genau ein Verkauf im Verlauf, Kopie als solche gekennzeichnet, kein zweiter Umsatz |
| 11 | Drucker ausschalten, Verkauf, Drucker einschalten, Nachdruck | wie Nr. 10 |
| 12 | Signaturkarte an separater Testkasse gemäß README prüfen, Karte ziehen, wieder stecken und Sammelbeleg erstellen | Ausfall wird angezeigt, Signatur nach Wiedereinstecken wieder aktiv |
| 13 | Simulierter Handelstag: Schicht öffnen, rasche Bestellungen, Bar/Karte/geteilte Zahlung, Storno, Belege, Tagesabschluss, geschützte Sicherung, Neustart | Summen im Tagesbericht stimmen, Daten nach Neustart unverändert |
| 14 | Nur an der Testkasse bei reservierter Zahlung den Prozess beenden und neu starten | Zahlungsstatus abgleichen, dieselbe Buchung einmal abschließen |
| 15 | Update: denselben oder einen neueren Installer erneut ausführen | Daten und Einstellungen unverändert, Version korrekt |
| 16 | Ältere Version über neuere installieren | wird verweigert |
| 17 | Deinstallation mit angehaktem „App-Daten löschen“ | Datenordner bleibt vollständig erhalten |
| 18 | Neuinstallation nach Nr. 17 | Kasse setzt mit allen Belegen fort |
| 19 | `check-terminal.ps1` nach der Abnahme | keine FEHLER |

Alle Probeläufe im Demomodus durchführen. Für Schritt 12 gesonderte Testdaten verwenden.
Erst wenn alle Punkte erfüllt sind und die RKSV-Inbetriebnahme (Startbeleg,
Prüfung des Startbelegs, Registrierung in FinanzOnline) abgeschlossen ist,
die Kasse für den Verkauf freigeben.

## 9. Prüfstand dieser Fassung

| Bereich | Stand |
| --- | --- |
| Tauri-Konfiguration gegen das installierte Schema (Tauri CLI 2.13.1) | geprüft |
| Windows-Release-Build (x64, MSVC) und NSIS-Installer | nur als Linux-Cross-Build mit cargo-xwin und NSIS 3.10 erzeugt: deutscher Installer, Modus „alle Benutzer“, WebView2-Offline-Installer eingebettet, Hook gegen Datenlöschung eingebunden, Programm als x64-GUI-Anwendung mit winspool und WinSCard und ohne separate VC-Laufzeit |
| PowerShell-Skripte | Syntax mit PowerShell 7 unter Linux; `verify-installer.ps1` dort mit richtiger und falscher Prüfsumme ausgeführt; unter Windows nicht ausgeführt |
| GitHub-Workflow | nicht ausgeführt |
| Rust-Tests unter Windows | nicht ausgeführt |
| Installation, Start, Touch, Skalierung, Update, Deinstallation unter Windows | **nicht geprüft** |
| Bondrucker, Kassenlade, Kartenleser unter Windows | **nicht geprüft** |
| Codesignatur | **fehlt** |

### Nachweise aus der Integration unter Linux

Die folgenden Prüfungen wurden mit Testdaten durchgeführt. Für die Abnahme
am Stand gelten weiterhin Abschnitt 8 und das [Geräteprotokoll](geraeteabnahme.md).

| Prüfbereich | Ergebnis | Vor dem Echtbetrieb |
| --- | --- | --- |
| Geld und RKSV | Der [Verkaufstag](../tests/desktop/trading-day.md) lief zweimal durch, einmal auf einem CPU-Kern. Vier Verkäufe, ein Storno, 27,70 € Umsatz, 124,60 € Soll und Ist. Der separate Kartensimulator prüfte acht Fiskalbelege einschließlich Ausfall und Sammelbeleg. | Kassen-ID, Steuersätze, echte Karte, Registrierung und Startbelegprüfung bestätigen. |
| Offline und Datenbestand | Der PDF-Nachdruck nach Abbruch ließ Buchungen und Journal unverändert. Geprüfte Sicherung, Neustart und Wiederherstellung auf einer leeren Testkasse bestanden. Vertauschte Datenbanken wurden abgelehnt. | Offline-Start unter Windows und Wiederanlauf mit den vorgesehenen Datenträgern testen. |
| Bedienung | Die Desktop-App öffnete die Ersteinrichtung. Der Belegkopf wurde gespeichert, der Gerätetest meldete die fehlende Windows-Anbindung unter Linux. Nach simulierter Inbetriebnahme blieb der Probelauf gesperrt. Layoutprüfungen für Sortiment, Wiederanlauf und Belege bestanden. | Touch, Skalierung, Papierausgabe und Ladenöffnung am Terminal bestätigen. |
| Sicherheit | Prüfsumme des Cross-Builds verifiziert, falsche Prüfsumme abgelehnt. Das Geräteprotokoll sendet feste Befehle. Die Wiederherstellung wies eine beschädigte Sicherung und einen falschen Belegnachweis ab. | Vertrauenswürdige Installationsquelle, Schutz des Kassenkontos und Zugriff auf PIN und Sicherungen prüfen. Codesignatur fehlt. |

Diese Softwareprüfungen ersetzen weder die unabhängigen Reviews noch die Freigabe am Stand.
