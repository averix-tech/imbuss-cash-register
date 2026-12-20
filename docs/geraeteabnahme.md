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
| Kundenbeleg, Küchenbon, Kopie | Druckdialog der WebView über den Windows-Druckertreiber | Belegansicht der Kasse. Unverändert, öffnet nie die Lade |
| Testbon (Geräte → Testbon drucken) | RAW-Auftrag in die Windows-Druckwarteschlange | Fester ESC/POS-Testbon „GERÄTETEST – KEIN BELEG – UNVERKÄUFLICH“ |
| Kassenlade (Gerätetest oder nach Barbuchung → Lade öffnen) | RAW-Auftrag in die Windows-Druckwarteschlange | Nur der Impuls `ESC p 0 25 250` (Bytes `1B 70 00 19 FA`): Pin 2, 50 ms an, 500 ms Pause |

Grundsätze:

- Testbon und Ladenöffnung buchen nichts. Sie lesen und ändern keine
  Verkaufsdaten, Belegnummern oder Zähler.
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
Drucker gewählt, Lade aus.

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
| „… hängt noch in der Windows-Warteschlange …“ | Löschen fehlgeschlagen | **Erst** in Windows löschen, dann erneut auslösen |
| „… bearbeitet noch den vorherigen Geräteauftrag“ | Doppeltipp | Kurz warten |

## 5. Grenzen

- Die Kasse erkennt nicht, ob Papier tatsächlich bedruckt oder die Lade
  geöffnet wurde. Das bestätigt das Personal.
- Kundenbelege laufen über den Druckdialog. Dessen Fehlerbehandlung,
  Nachdruck als Kopie und die Sperre gegen doppelte Buchung liegen in der
  Belegansicht. Dieses Protokoll prüft sie mit (Schritte 8, 10 und 12).
- Pin 5, Impulslängen anderer Laden, serielle, Bluetooth- und
  Netzwerkdrucker sind nicht unterstützt.

## 6. Hardwareprotokoll

Nur im Demomodus mit offener Testschicht durchführen. Ausdrucken oder als Kopie ausfüllen. Jeden Schritt mit ☐ bestanden /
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
| 2 | Testbon prüfen | Umlaute „ÄÖÜ äöü ß €“ korrekt, Linealzeile vollständig auf 48 Zeichen, QR-Code mit dem Handy scanbar („IMBUSS-BUDE GERAETETEST - KEIN BELEG“), Bon sauber geschnitten | ☐ bestanden ☐ nicht bestanden | |
| 3 | Bei deaktivierter Lade den Gerätetest ansehen | Hinweis „Keine Kassenlade eingerichtet. Dieser Test entfällt.“, Lade bleibt zu | ☐ bestanden ☐ nicht bestanden | |
| 4 | Lade aktivieren, speichern, Testbon bestätigen, „Lade öffnen“ | Lade springt genau einmal auf, kein Papiervorschub | ☐ bestanden ☐ nicht bestanden | |
| 5 | „Lade ist offen“ bestätigen, schließen, „Lade erneut öffnen“ zweimal schnell antippen und Öffnung bestätigen | Lade öffnet höchstens einmal | ☐ bestanden ☐ nicht bestanden | |
| 6 | Barverkauf über 1 Artikel, „Lade öffnen“ antippen, schließen, Kundenbeleg über den Druckdialog drucken | Einmalige Öffnung auf Befehl, Beleg gedruckt, Lade öffnet **nicht** durch den Druck. Verkaufszahl +1 | ☐ bestanden ☐ nicht bestanden | |
| 7 | Papier entnehmen, Testbon drucken. Danach 1 Minute warten, Papier einlegen | Meldung Papiermangel oder „verworfen“, nach dem Einlegen **kein** verspäteter Testbon. Notieren, falls doch einer erscheint | ☐ bestanden ☐ nicht bestanden | |
| 8 | Papier entnehmen, Barverkauf über 1 Artikel abschließen, Druck schlägt fehl. Wartenden Auftrag löschen, Papier einlegen, nur bei fehlendem Ausdruck **denselben** Beleg mit „Erneut drucken“ bzw. über Verlauf als Kopie drucken | Genau ein Verkauf gebucht (Verkaufszahl +1), Beleg genau einmal lesbar gedruckt, Lade öffnet beim Nachdruck nicht | ☐ bestanden ☐ nicht bestanden | |
| 9 | Testbon drucken und bestätigen. Drucker ausschalten oder USB-Kabel ziehen. Lade öffnen, dann Testbon drucken. Danach wieder verbinden und 1 Minute warten | Meldungen „nicht erreichbar“ oder „verworfen“. Windows-Warteschlange leer. Nach dem Verbinden weder Bon noch Ladenöffnung | ☐ bestanden ☐ nicht bestanden | |
| 10 | Drucker ausschalten, Barverkauf über 1 Artikel abschließen, Druck versuchen. Warteschlange leeren, Drucker einschalten, bei fehlendem Ausdruck denselben Beleg erneut drucken | Genau ein Verkauf gebucht (Verkaufszahl +1), keine zweite Buchung, keine doppelte Zahlung | ☐ bestanden ☐ nicht bestanden | |
| 11 | Nach Behebung Testbon erneut drucken | Genau ein Testbon | ☐ bestanden ☐ nicht bestanden | |
| 12 | Kontrolle der Verkaufszahl | Anzahl Verkäufe = Ausgangswert + 3 (Schritte 6, 8, 10). Tagesumsatz und Barbestand nur um diese drei Verkäufe erhöht. Testbons und Ladentests erscheinen nicht im Verlauf | ☐ bestanden ☐ nicht bestanden | |
| 13 | Die drei Testverkäufe nach README stornieren oder als Schulungsvorgänge dokumentieren | Tagesbericht stimmt mit Barbestand überein | ☐ bestanden ☐ nicht bestanden | |

**Endwerte nach Schritt 12**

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
