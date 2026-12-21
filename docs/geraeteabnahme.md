# Geräteabnahme: Bondrucker und Kassenlade unter Windows

Diese Anleitung beschreibt das unterstützte Druckermodell, die nötigen
Treibereinstellungen, das Verhalten der Kasse bei Gerätefehlern und das
Hardwareprotokoll vor dem Live-Betrieb. Installation der Kasse:
[windows-installation.md](windows-installation.md).

> **Stand dieser Fassung: Es wurde keine Hardwareabnahme durchgeführt.**
> Ablauf, Fehlerbehandlung und ESC/POS-Befehle sind nur mit einer
> Attrappe der Druckwarteschlange automatisch getestet. Die Anbindung an
> die Windows-Druckwarteschlange ist für Windows x64 kompiliert, lief aber
> noch auf keinem Windows-Gerät. Vor dem ersten Verkauf ist das
> Protokoll in Abschnitt 6 mit dem echten Drucker und der echten Lade
> vollständig auszufüllen.

## 1. Was die Kasse an den Drucker sendet

| Vorgang | Weg | Inhalt |
| --- | --- | --- |
| Kundenbeleg, Küchenbon, Kopie | Druckdialog oder direkter ESC/POS-Auftrag unter Windows | Belegansicht der Kasse. Unverändert, öffnet nie die Lade |
| Testbon (Geräte → Testbon drucken) | RAW-Auftrag in die Windows-Druckwarteschlange | Fester ESC/POS-Testbon „GERÄTETEST – KEIN BELEG – UNVERKÄUFLICH“ |
| Kassenlade (Gerätetest, direkt oder nach Barbuchung → Lade öffnen) | RAW-Auftrag in die Windows-Druckwarteschlange | Nur der Impuls `ESC p 0 25 250` (Bytes `1B 70 00 19 FA`): Pin 2, 50 ms an, 500 ms Pause |

Grundsätze:

- Testbon und Ladenöffnung verändern weder Umsatz noch Kassenstand.
  Außerhalb des Gerätetests erfasst die Kasse vor dem Impuls einen Versuch
  mit oder ohne Barbeleg. Die Rückmeldung ergänzt nur das Ergebnis.
  Auch Fehler und unterbrochene Versuche zählen. Einen manuellen Versuch
  ohne Verkauf prüfen und die Anzahl in Schicht und Bericht vergleichen.
- Die Lade öffnet nur auf ausdrücklichen Befehl und nur, wenn sie unter
  **Geräte** aktiviert ist. Standard ist **aus**. Der Testbon enthält keinen
  Ladenimpuls. Ein Nachdruck oder eine Kopie öffnet die Lade nie.
- Jeder Auftrag wird genau einmal übergeben. Die Kasse wiederholt nichts
  automatisch. Erneut auslösen kann nur das Personal.
- Kann Windows einen Auftrag nicht an den Drucker weitergeben (Papiermangel,
  offline, Störung oder keine Übernahme binnen 20 s beim Testbon bzw. 8 s
  bei der Lade), fordert die Kasse das Löschen des Auftrags an. Eine bereits übertragene
  Ausgabe kann das Gerät später noch ausführen. Warteschlange immer prüfen.
- Ein zweiter Tipp, während ein Geräteauftrag läuft, wird abgewiesen und
  nicht eingereiht.
- Die Kasse wartet nie unbegrenzt auf die Geräteanbindung: höchstens 15 s auf
  Geräteliste und Speichern, 35 s auf den Testbon und 20 s auf die Lade. Danach
  ist die Kasse wieder bedienbar. Ein Testbon oder Ladenimpuls ohne Antwort
  gilt als **unklar** und wird nie automatisch wiederholt.
- Bei einem unklaren oder nicht löschbaren Auftrag zeigt die Geräteansicht
  eine eigene Warnung „… unklar: Windows-Warteschlange prüfen“. Weitere Tests
  bleiben gesperrt, bis das Personal die Warteschlange in Windows geleert und
  „Warteschlange geprüft und leer“ getippt hat.
- Wird der gespeicherte Drucker nicht mehr gefunden, hebt die Kasse die
  Gerätebestätigung auf und sperrt den Testbon. Nach dem Wiederanschluss und
  „Liste aktualisieren“ sind Testbon und ggf. Ladentest erneut durchzuführen.
- Jeder neue Testbon hebt die Bestätigung von Testbon **und** Lade auf. Erst
  wenn beides wieder bestätigt ist, bietet die Kasse direkt und nach Barverkäufen
  „Lade öffnen“ an. Bis dahin meldet die Geräteansicht „Gerätetest nicht
  abgeschlossen“.
- Vor dem Senden prüft die Kasse den Drucker. Ist er offline, ohne Papier,
  gestört oder angehalten oder warten noch andere Aufträge, sendet sie nichts.

### Papier und Lade persönlich kontrollieren

Windows meldet den Auftrag als übergeben oder führt ihn nicht mehr in der Warteschlange. Ob der Bon lesbar auf dem
Papier steht oder die Lade aufgesprungen ist, kann die Software nicht
feststellen. Deshalb fragt die Kasse danach ausdrücklich „Liegt der Testbon
vollständig und lesbar im Drucker, mit Umlauten und QR-Code?“ bzw. „Ist die
Lade tatsächlich aufgesprungen?“. Nur diese Bestätigung des Personals
gilt als bestandener Gerätetest.

Bei Druckern ohne Statusrückmeldung (viele USB-Treiber melden immer
„Bereit“) erkennt Windows Papiermangel oder ein ausgeschaltetes Gerät
möglicherweise gar nicht. Ein bereits übergebener Auftrag liegt dann im
Druckerspeicher und kann nach dem Einlegen von Papier noch erscheinen.
Genau das prüft das Protokoll in Schritt 7 und 9.

Im Dialogmodus vor **jedem** Druck prüfen,
dass der Bondrucker gewählt ist. Die Auswahl kann sich etwa nach einem
Windows-Update oder einem neuen Standarddrucker ändern.

## 2. Unterstütztes Modell und Voraussetzungen

**Referenzmodell:** Epson TM-T20III (80 mm, ESC/POS), USB-Anschluss,
Kassenlade am Anschluss „DK“ (RJ12, 24 V).

| Bereich | Voraussetzung |
| --- | --- |
| Betriebssystem | Windows 10 ab 1809 oder Windows 11, x64 |
| Drucker | Epson TM-T20III, Schnittstelle USB. Andere ESC/POS-Drucker nur nach bestandenem Protokoll in Abschnitt 6. Benötigt werden `ESC t 16` (Codetabelle WPC1252), `GS V 66` (Schnitt) und `ESC p 0` (Lade an Pin 2) |
| Papier | Thermorolle 80 mm (79,5 ± 0,5 mm), Schrift A mit 48 Zeichen je Zeile |
| Kassenlade | 24-V-Lade mit Magnetauslöser, Kabel auf **Pin 2** des DK-Anschlusses. Laden an Pin 5 öffnen mit dem festen Impuls nicht und sind nicht unterstützt |
| Treiber | EPSON Advanced Printer Driver (APD) 6 für TM-T20III, Druckername z. B. „EPSON TM-T20III Receipt“ |
| Netz | Nicht erforderlich. Netzwerkdrucker sind nicht abgenommen |

Die Geräteauswahl gilt nur für dieses Terminal und liegt getrennt von den
Kassendaten in `%APPDATA%\at.imbuss-bude.kasse\geraete.json`. Sie ist nicht
Teil der Datensicherung und wird bei einer Wiederherstellung nicht
überschrieben. Fehlt die Datei oder ist sie beschädigt, gilt: kein
Drucker gewählt, Lade aus. Die Bestätigung liegt daneben in `geraete-test.json`.
Sie gilt nur für dieselbe Kombination aus Drucker und Ladeneinstellung.
Das Leeren des WebView-Caches löscht diese Bestätigung nicht.
Bei ausstehender Bestätigung warnt die Kasse vor dem Schließen des Gerätetests.
„Trotzdem schließen“ lässt die Lade im Verkauf gesperrt.

## 3. Treibereinstellungen

In **Einstellungen → Bluetooth und Geräte → Drucker und Scanner → EPSON
TM-T20III Receipt**:

1. **Druckereigenschaften → Anschlüsse:** der USB-Anschluss des Druckers
   (bei APD `ESDPRT001` oder `USB001`). „Bidirektionale Unterstützung“
   aktivieren, sonst meldet Windows Papiermangel und Offline nicht.
2. **Druckereigenschaften → Erweitert:**
   - „Druckaufträge direkt zum Drucker leiten“ **nicht** wählen, sondern
     „Über Spooler drucken, um Druckvorgänge schneller abzuschließen“ mit
     „Drucken beginnen, nachdem letzte Seite gespoolt wurde“.
   - „Druckaufträge nach dem Drucken nicht löschen“ **aus**.
   - Druckprozessor `WinPrint`, Standarddatentyp `RAW`. Die Kasse sendet
     Testbon und Ladenimpuls als RAW-Daten.
3. **Druckeinstellungen → Papier:** Rollenpapier 80 × 297 mm bzw. 80 mm
   Rolle, Schnitt „Nach Dokument“.
4. **Druckeinstellungen → Kassenlade (Cash Drawer):** **„Nicht öffnen“**.
   Die Lade wird ausschließlich durch die Kasse geöffnet. Eine Öffnung durch
   den Treiber würde bei jedem Kundenbeleg und jeder Kopie auslösen.
5. Im Drucker-Menü „Drucker offline verwenden“ darf **nicht** gesetzt sein.
6. Den Drucker als **Standarddrucker** festlegen, damit der Druckdialog der
   Kundenbelege ihn vorauswählt.

In der Kasse unter **Schicht → Geräte** den Drucker wählen, bei angeschlossener Lade
„Kassenlade am Bondrucker angeschlossen“ aktivieren und **Speichern**. Danach Testbon und
Ladentest durchführen.

## 4. Meldungen der Kasse

| Meldung (gekürzt) | Bedeutung | Abhilfe |
| --- | --- | --- |
| „… werden nur unter Windows unterstützt“ | Anderes Betriebssystem | Kundenbelege über den Druckdialog drucken |
| „Kein Bondrucker gewählt“ | Keine Auswahl gespeichert | Unter Geräte wählen und speichern |
| „Die Kassenlade ist nicht eingerichtet“ | Lade nicht aktiviert | Aktivieren und speichern |
| „… ist in Windows nicht eingerichtet“ | Druckername unbekannt | Drucker anschließen oder neu wählen |
| „… ist nicht erreichbar“ | Offline, ausgeschaltet, Kabel ab | Einschalten, Kabel prüfen |
| „… meldet Papiermangel“ | Kein Papier | Rolle einlegen |
| „… meldet eine Störung“ | Deckel offen, Papierstau, Fehler | Beheben |
| „Die Druckwarteschlange … ist angehalten“ | Warteschlange pausiert | In Windows fortsetzen |
| „In der Warteschlange … warten noch Aufträge“ | Andere Aufträge offen | Abwarten oder in Windows löschen |
| „… nicht angenommen. Nichts wurde gedruckt.“ | Spooler lehnt ab | Treiber prüfen |
| „… Der Auftrag wurde verworfen.“ | Übergabe gescheitert, Auftrag gelöscht | Ursache beheben, bewusst erneut auslösen |
| „… hängt noch in der Windows-Warteschlange …“ (eigene Warnung „… unklar: Windows-Warteschlange prüfen“) | Löschen fehlgeschlagen, Auftrag kann noch ausgeführt werden | **Erst** in Windows löschen, „Warteschlange geprüft und leer“ tippen, dann bewusst erneut auslösen |
| „Keine Antwort vom Bondrucker …“ / „Keine Antwort von der Kassenlade …“ | Wartezeit überschritten, Ausgang unklar | Wie oben: Warteschlange prüfen und leeren, bestätigen, erst dann erneut auslösen |
| „Die Geräteanbindung antwortet nicht …“ | Liste oder Speichern ohne Antwort | „Liste aktualisieren“, gespeicherte Auswahl kontrollieren |
| „Drucker nicht gefunden …“ | Gespeicherter Drucker fehlt, Test gesperrt | Verbinden, „Liste aktualisieren“, Testbon und Lade neu bestätigen |
| „… bearbeitet noch den vorherigen Geräteauftrag“ | Doppeltipp | Kurz warten |

## 5. Grenzen

- Die Kasse erkennt nicht, ob Papier tatsächlich bedruckt oder die Lade
  geöffnet wurde. Das bestätigt das Personal.
- Die nächsten Prüfschritte verwenden die Einstellung **Druckdialog**. Fehlerbehandlung,
  Nachdruck als Kopie und die Sperre gegen doppelte Buchung liegen in der
  Belegansicht. Dieses Protokoll prüft sie mit (Schritte 8, 10 und 13).
- Pin 5, Impulslängen anderer Laden, serielle, Bluetooth- und
  Netzwerkdrucker sind nicht unterstützt.

## 6. Hardwareprotokoll

Nur im Demomodus mit offener Testschicht durchführen. Auf einer Kasse mit
aktiver RKSV wären die Testverkäufe echte Umsätze. Dort entfallen die
Schritte 6, 8, 10 und 12; es sind nur die buchungsfreien Gerätetests erlaubt. Ausdrucken oder als Kopie ausfüllen. Jeden Schritt mit ☐ bestanden /
☐ nicht bestanden markieren. Bei „nicht bestanden“ die Kasse nicht in
Betrieb nehmen.

**Angaben**

| Feld | Eintrag |
| --- | --- |
| Datum, Uhrzeit | |
| Prüfer/in | |
| Terminal (Hersteller, Modell) | |
| Windows-Version und Build | |
| Kassenversion | |
| Druckermodell, Seriennummer | |
| Druckerfirmware | |
| Treiber und Version | |
| Druckername in Windows, Anschluss | |
| Kassenlade (Hersteller, Modell, Pin) | |
| Papier (Breite, Hersteller) | |

**Ausgangswerte vor Schritt 1** (aus **Verlauf** und **Tagesbericht**)

| Wert | Eintrag |
| --- | --- |
| Anzahl Verkäufe heute | |
| Letzte Belegnummer | |
| Tagesumsatz brutto | |
| Barbestand laut Kasse | |

**Prüfschritte**

| Nr. | Durchführung | Erwartung | Ergebnis | Bemerkung |
| --- | --- | --- | --- | --- |
| 1 | Geräte: Drucker wählen, Lade **aus**, speichern. Testbon drucken | Genau ein Bon „GERÄTETEST – KEIN BELEG – UNVERKÄUFLICH“, Lade bleibt zu | ☐ bestanden ☐ nicht bestanden | |
| 2 | Testbon prüfen | Umlaute „ÄÖÜ äöü ß €“ korrekt, Linealzeile vollständig auf 48 Zeichen, QR-Code mit dem Handy scanbar („IMBUSS GERAETETEST - KEIN BELEG“), Bon sauber geschnitten | ☐ bestanden ☐ nicht bestanden | |
| 3 | Bei deaktivierter Lade den Gerätetest ansehen | Hinweis „Keine Kassenlade eingerichtet. Dieser Test entfällt.“, Lade bleibt zu | ☐ bestanden ☐ nicht bestanden | |
| 4 | Lade aktivieren, speichern, Testbon bestätigen, „Lade öffnen“ | Lade springt genau einmal auf, kein Papiervorschub | ☐ bestanden ☐ nicht bestanden | |
| 5 | „Lade ist offen“ bestätigen, schließen, „Lade erneut öffnen“ zweimal schnell antippen und Öffnung bestätigen | Lade öffnet höchstens einmal | ☐ bestanden ☐ nicht bestanden | |
| 6 | Barverkauf über 1 Artikel, „Lade öffnen“ antippen, schließen, Kundenbeleg über den Druckdialog drucken | Einmalige Öffnung auf Befehl, Beleg gedruckt, Lade öffnet **nicht** durch den Druck. Verkaufszahl +1 | ☐ bestanden ☐ nicht bestanden | |
| 7 | Papier entnehmen, Testbon drucken. Danach 1 Minute warten, Papier einlegen | Meldung Papiermangel oder „verworfen“, nach dem Einlegen **kein** verspäteter Testbon. Notieren, falls doch einer erscheint | ☐ bestanden ☐ nicht bestanden | |
| 8 | Papier entnehmen, Barverkauf über 1 Artikel abschließen, Druck schlägt fehl. Wartenden Auftrag löschen, Papier einlegen, nur bei fehlendem Ausdruck **denselben** Beleg mit „Erneut drucken“ bzw. über Verlauf als Kopie drucken | Genau ein Verkauf gebucht (Verkaufszahl +1), Beleg genau einmal lesbar gedruckt, Lade öffnet beim Nachdruck nicht | ☐ bestanden ☐ nicht bestanden | |
| 9 | Testbon drucken und bestätigen. Drucker ausschalten oder USB-Kabel ziehen. Lade öffnen, dann Testbon drucken. Danach wieder verbinden und 1 Minute warten | Meldungen „nicht erreichbar“ oder „verworfen“, spätestens nach 20 s (Lade) bzw. 35 s (Testbon) wieder bedienbar. Erscheint die Warnung „… unklar: Windows-Warteschlange prüfen“, sind weitere Tests gesperrt, bis die Warteschlange geleert und bestätigt ist. Windows-Warteschlange leer. Nach dem Verbinden weder Bon noch Ladenöffnung | ☐ bestanden ☐ nicht bestanden | |
| 10 | Drucker ausschalten, Barverkauf über 1 Artikel abschließen, Druck versuchen. Warteschlange leeren, Drucker einschalten, bei fehlendem Ausdruck denselben Beleg erneut drucken | Genau ein Verkauf gebucht (Verkaufszahl +1), keine zweite Buchung, keine doppelte Zahlung | ☐ bestanden ☐ nicht bestanden | |
| 11 | Nach Behebung unter Geräte „Liste aktualisieren“, Testbon drucken und „Ausdruck vollständig“ bestätigen. Bei aktivierter Lade danach „Lade öffnen“ und „Lade ist offen“ bestätigen | Genau ein Testbon, Lade öffnet genau einmal. Die Geräteansicht zeigt „Gerätetest bestanden: Testbon und Lade bestätigt.“ (ohne Lade: „… Testbon bestätigt.“), kein Hinweis „Gerätetest nicht abgeschlossen“ | ☐ bestanden ☐ nicht bestanden | |
| 12 | Geräte schließen, Barverkauf über 1 Artikel abschließen | Nach der Barbuchung wird „Lade öffnen“ angeboten (nur bei aktivierter Lade), öffnet auf Antippen genau einmal. Verkaufszahl +1 | ☐ bestanden ☐ nicht bestanden | |
| 13 | Kontrolle der Verkaufszahl | Anzahl Verkäufe = Ausgangswert + 4 (Schritte 6, 8, 10, 12). Tagesumsatz und Barbestand nur um diese vier Verkäufe erhöht. Testbons und Ladentests erscheinen nicht im Verlauf | ☐ bestanden ☐ nicht bestanden | |
| 14 | Die vier Testverkäufe nach README stornieren oder als Schulungsvorgänge dokumentieren | Tagesbericht stimmt mit Barbestand überein | ☐ bestanden ☐ nicht bestanden | |

**Endwerte nach Schritt 13**

| Wert | Eintrag |
| --- | --- |
| Anzahl Verkäufe heute | |
| Letzte Belegnummer | |
| Tagesumsatz brutto | |
| Barbestand laut Kasse | |

**Ergebnis**

☐ Alle Schritte bestanden, Drucker und Lade für den Betrieb freigegeben.
☐ Nicht bestanden. Grund und Maßnahme:

Unterschrift Prüfer/in: ____________________  Datum: ____________

Ausgefülltes Protokoll zusammen mit der Kassendokumentation aufbewahren.

### Anzeige am Kassenterminal

Bei 940 × 640 und 1024 × 768 Datum und Uhrzeit mit der Wiener Ortszeit
vergleichen. Extras öffnen, 100 € und 200 € antippen und die Rückgeldanzeige
prüfen. Im Verlauf nach Betrag und Uhrzeit suchen. Anfangsbestand mit
Schichtbeginn in beiden Bewegungslisten vergleichen.

### Bildschirmtastatur am Stand

Bei beiden Auflösungen mit Finger und Stift Notiz, Rabatt, Artikelpreis,
Parkname, Schicht, Einlage, Suche und geteilte Zahlung ohne externe Tastatur
eingeben. Das aktive Feld muss sichtbar bleiben. Umlaute, Komma, Korrektur,
Fokuswechsel und **Fertig** prüfen. Passwort und PIN nur mit Testdaten ohne
Bestätigung erproben. Automatisch, Immer und Aus testen. Nach dem Neustart
Auswahl und unveränderten Gerätetest kontrollieren. Modell, Auflösung,
Eingabeart, Ergebnis und Abweichungen protokollieren.

### Bedienerwechsel

Mit Testpersonal die Anmeldung mit und ohne PIN, die Sperre nach fünf
Fehlversuchen und eine Übergabe prüfen. Eine reservierte Zahlung nach
Neustart fortsetzen. Ursprünglichen Namen im Verlauf und auf 72 mm
Druckbreite prüfen. Beide Namen im Schichtverlauf vergleichen.

### Arbeitszeit

Am Touchscreen Anmeldung, Kommen, Pause, Pause Ende und Gehen mit Testpersonen
prüfen. Nach Neustart Status, Zeitstempel und CSV vergleichen. Prüfen, dass
die Leitung eine Uhrzeit nur mit Begründung korrigieren kann.

### Kartenzahlungswege

Je einen Gesamtbetrag und eine geteilte Zahlung mit angebundenem Leser
und mit **Karte manuell** prüfen. Im manuellen Fall darf die Kasse keinen
Terminalauftrag senden. Nach unterbrochener Reservierung und nach Storno
Zahlungsweg und Ergebnis am Gerät abgleichen.

## 7. Direktdruck unter Windows – Abnahme offen

Die signierte Ausgabe beim vorgesehenen Abnahmetermin mit einem regulär
ausgestellten Beleg prüfen. Keine fiktiven Umsätze im Echtbetrieb erzeugen.

1. Treiber mit deaktivierter Lade prüfen, Gerätetest bestätigen und unter
   **Schicht → Einstellungen** Direktdruck wählen. Den Papierlauf und
   einen sauberen Schnitt mit der vorgesehenen 80-mm-Rolle prüfen.
2. Einen signierten Beleg mit langem Namen und mehreren Steuersätzen
   tatsächlich ausgeben. Der QR-Code muss einschließlich weißer Randzone
   auf die 72 mm breite Druckfläche passen. Die Modulgröße ist auf vier
   Druckpunkte eingestellt. Mit der BMF-Belegcheck-App scannen und Ergebnis,
   Belegnummer, Modell, Treiber, Datum und prüfende Person dokumentieren.
3. Je einen manuellen und automatischen Druck, die Betragsgrenze, beide
   Zahlungsarten, Küchenbon und Kopie prüfen. Bei Papiermangel Auftrag
   kontrollieren. Es darf keine automatische Wiederholung geben. Bei
   unklarer Rückmeldung Warteschlange leeren und Gerät erneut testen.

### Kassenberichte

Tag und Woche am Stand vergleichen. Kassenbericht, Gruppenprüfung und
Schichtabschluss einzeln ausgeben. Die Kopfzeile „KASSENBERICHT – KEIN
BELEG“, lange Namen, Beträge und Papiertrennung prüfen. Ein Bericht
darf keinen Ladenimpuls auslösen.

### Münzliste

Am Touchscreen Stückzahlen für 500 €, 5 € und 1 Cent eingeben. Anzeige,
Übernahme, korrigierte Stückzahlen, CSV und gedruckten Schichtabschluss
vergleichen. Auch den Abschluss mit direkt eingegebener Summe prüfen.

### Aktionen und freie Artikel

Eine Aktion mit zwei Steuersätzen, einen freien Artikel und einen Rabatt
erfassen. Gruppierung auf Kundenbeleg und Küchenbon, Teilbeträge, Steuer
und Gruppenprüfung vor und nach Storno vergleichen.

### Fremdwährung

In der Testschicht einen manuellen Kurs mit vier Nachkommastellen einstellen.
Bar und geteilt kassieren. Betrag, Kurs, Abrundung und Euro-Rückgeld auf dem
Beleg prüfen. Storno in Euro, getrennte Zählung und Übernahme nur des
Eurobestands an der Kasse bestätigen.
