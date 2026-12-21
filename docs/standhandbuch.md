# Standhandbuch – Imbuss

Betriebshandbuch für das Standpersonal und die Standleitung. Die knappe
Fassung zum Aushängen ist die [Kurzanleitung](kurzanleitung.md).
Technische Abnahmen stehen in [windows-installation.md](windows-installation.md)
(Installation, Update, Windows-Abnahme) und [geraeteabnahme.md](geraeteabnahme.md)
(Bondrucker und Kassenlade). Fiskalische Hintergründe enthält das [README](../README.md).

Alle Menünamen sind so geschrieben, wie sie auf dem Bildschirm stehen.
Fett gedruckte Wörter sind Schaltflächen oder Reiter. Die Euro-Beispiele
verwenden die Preise des Demosortiments.

## Inhalt

1. [Stand dieser Fassung und offene Prüfungen](#1-stand-dieser-fassung-und-offene-prüfungen)
2. [Betriebsarten der Kasse](#2-betriebsarten-der-kasse)
3. [Installation](#3-installation)
4. [Erste Einrichtung](#4-erste-einrichtung)
5. [Sortiment und Kassentasten](#5-sortiment-und-kassentasten)
6. [Schicht eröffnen und Wechselgeld](#6-schicht-eröffnen-und-wechselgeld)
7. [Schnell verkaufen](#7-schnell-verkaufen)
8. [Parken](#8-parken)
9. [Kassieren: Bar, Karte, Bar + Karte, Trinkgeld](#9-kassieren-bar-karte-bar--karte-trinkgeld)
10. [Beleg und Küchenbon](#10-beleg-und-küchenbon)
11. [Storno und Kartenerstattung](#11-storno-und-kartenerstattung)
12. [Einlage und Entnahme](#12-einlage-und-entnahme)
13. [Tagesabschluss](#13-tagesabschluss)
14. [Datensicherung](#14-datensicherung)
15. [Störungen und was zu tun ist](#15-störungen-und-was-zu-tun-ist)
16. [Ersatzgerät und Wiederherstellung](#16-ersatzgerät-und-wiederherstellung)
17. [RKSV: Inbetriebnahme, Signaturausfall, Stilllegung](#17-rksv-inbetriebnahme-signaturausfall-stilllegung)

---

## 1. Stand dieser Fassung und offene Prüfungen

> **Diese Kasse ist noch nicht für echte Umsätze freigegeben.**
> Keine der folgenden Abnahmen ist bisher erfolgt. Erst wenn alle Punkte
> erledigt und schriftlich festgehalten sind, darf die Leitung den
> Echtbetrieb aufnehmen.

| Offene Prüfung | Wo beschrieben | Erledigt (Datum, Kürzel) |
| --- | --- | --- |
| Installation, Start, Touch und Skalierung auf dem echten Windows-Terminal | [windows-installation.md](windows-installation.md), Abschnitt 8 | ☐ |
| Bondrucker und Kassenlade mit Hardwareprotokoll, inklusive Papiermangel und Nachdruck ohne Doppelbuchung | [geraeteabnahme.md](geraeteabnahme.md), Abschnitt 6 | ☐ |
| Signaturkarte und Kartenleser offline mit Wiederverbindung | [README](../README.md#abnahme-am-stand) | ☐ |
| RKSV-Inbetriebnahme: Startbeleg, Registrierung in FinanzOnline, positive Prüfung mit der BMF-Belegcheck-App | [Abschnitt 17](#17-rksv-inbetriebnahme-signaturausfall-stilllegung) | ☐ |
| Steuersätze und Artikel des echten Sortiments geprüft (der Demokatalog enthält Beispielwerte) | [Abschnitt 5](#5-sortiment-und-kassentasten) | ☐ |
| Eine geprüfte geschützte Sicherung auf getrenntem Medium | [Abschnitt 14](#14-datensicherung) | ☐ |

Die Ersteinrichtung öffnet sich beim ersten Start. Unter **Schicht →
Ersteinrichtung** geht es später weiter. Nach dem Speichern von Belegkopf
und Sortiment, der Bestätigung der Geräte und dem Abschluss einer Schicht
mit Barverkauf markiert die Kasse die jeweiligen Schritte. Die Häkchen
bleiben lokal im Benutzerprofil. Die Gerätebestätigung liegt separat neben
der Geräteauswahl und bleibt auch bei leerem WebView-Cache erhalten.
Der Probelauf ist nur vor der Inbetriebnahme im bestätigten Demomodus möglich.
Im Echtbetrieb gehen reguläre Verkäufe und Stornos in den Umsatz ein.

Nach einem bestätigten Gerätetest mit Lade erscheint bei einer neuen
Barbuchung (auch geteilt oder Storno mit Baranteil) **Lade öffnen**.
Einmal antippen, Öffnung prüfen, Rückgeld geben und Lade schließen.
Bei Fehlern [Abschnitt 15.3](#153-kassenlade-geht-nicht-auf) beachten.
Drucken, Nachdruck und Neustart lösen keinen Impuls aus.

## 2. Betriebsarten der Kasse

| Betriebsart | Woran erkennbar | Was gilt |
| --- | --- | --- |
| **Demo** | Oben „Demomodus“, unten „Nur für Tests · Kein gültiger Kassenbeleg“, auf jedem Beleg „DEMO – KEIN FISKALBELEG“ | Zum Üben und für den Probelauf. Keine gültigen Belege. Demoverkäufe fehlen bewusst im Datenerfassungsprotokoll (DEP) und können im späteren RKSV-Betrieb nicht storniert werden. |
| **RKSV-Inbetriebnahme** | Hinweis „Startbeleg unter Schicht → RKSV prüfen“ bzw. „RKSV offen“ | Die Leitung arbeitet die Schritte unter **Schicht → RKSV** ab. Ab dem Startbeleg ist der Verkauf bis zur positiven Prüfung gesperrt. |
| **RKSV aktiv** | „RKSV aktiv“, signierte Belege mit QR-Code | Echtbetrieb, sobald alle Prüfungen aus Abschnitt 1 erledigt sind. Die Kasse signiert offline. |
| **Signaturausfall** | Roter Kasten „Sicherheitseinrichtung ausgefallen“, Belege mit „Sicherheitseinrichtung ausgefallen“ | Verkauf geht weiter, aber nur mit Ausfallhinweis. Leitung informieren, [17.3](#173-signaturausfall). |
| **Außer Betrieb** | „Kasse außer Betrieb“, Kassierknopf zeigt **RKSV-Archiv öffnen** | Nach dem Schlussbeleg endgültig. Keine Verkäufe und Stornos mehr. Nachdruck und Export bleiben möglich. |

Die Checkliste der Ersteinrichtung schaltet **niemals** den Echtbetrieb frei.
Das entscheidet allein der RKSV-Bereich.

## 3. Installation

Installation, Update und Deinstallation auf dem Windows-Terminal beschreibt
[windows-installation.md](windows-installation.md). Kurz für die Leitung:

- Installation ohne Netz vom USB-Stick, vorher Prüfsumme mit `verify-installer.ps1` kontrollieren.
- Der Installer ist **nicht codesigniert**. Windows SmartScreen warnt.
- Die Kassendaten liegen in `%LOCALAPPDATA%\at.imbuss-bude.kasse` und bleiben
  bei Update und Deinstallation erhalten. Zur Aufbewahrung siehe [Unternehmensserviceportal](https://www.usp.gv.at/themen/steuern-finanzen/steuerliche-rechte-und-pflichten/registrierkassen.html).
- Bildschirm mindestens 940 × 640 nutzbare Pixel (z. B. 1024 × 768 bei 100 %).
- Ruhezustand und automatische Windows-Neustarts während der Öffnungszeit abschalten.

## 4. Erste Einrichtung

Die ersten vier Schritte funktionieren offline. Für FinanzOnline und die externe Startbelegprüfung wird Internet benötigt.

1. **Betriebsdaten und Belegkopf**: **Schicht** → Reiter **Belegkopf**.
   Unter „Betriebsdaten für neue Belege“ **Betriebsname**, **Anschrift** und
   **Kassennummer** eintragen → **Belegkopf speichern**. Bereits gebuchte Belege
   behalten ihren bisherigen Belegkopf. Seit dem RKSV-Startbeleg ist der
   Belegkopf festgeschrieben.
2. **Sortiment und Kassentasten**: siehe [Abschnitt 5](#5-sortiment-und-kassentasten).
3. **Drucker und Kassenlade**: Druckertreiber in Windows installieren,
   Papierbreite 80 mm einstellen, Bondrucker als Standarddrucker setzen.
   Im Treiber die automatische Ladenöffnung ausschalten. Unter **Schicht → Geräte**
   wählen, speichern und den [Gerätetest](geraeteabnahme.md) durchführen.
4. **Probelauf im Demomodus**: Schicht mit 100 € eröffnen, einige Verkäufe
   mit allen Zahlarten, ein Storno, Belegdruck mit Abbruch und Nachdruck,
   Kassensturz, Tagesbericht und Sicherung. Den Ablauf in diesem Handbuch
   Schritt für Schritt nachspielen.
5. **RKSV-Inbetriebnahme** durch die Leitung: [Abschnitt 17](#17-rksv-inbetriebnahme-signaturausfall-stilllegung).

Wird ein **defektes Gerät ersetzt**, nicht neu einrichten, sondern zuerst die
Sicherung wiederherstellen ([Abschnitt 16](#16-ersatzgerät-und-wiederherstellung)).

## 5. Sortiment und Kassentasten

Oben **Sortiment** öffnet „Sortiment & Kassentasten“. Alle Änderungen gelten
erst nach **Speichern** und werden gemeinsam übernommen. **Verwerfen**
verwirft alle ungespeicherten Änderungen.

- **Warengruppen** (links): mit der Schaltfläche **Warengruppe** (Ordner mit Plus) anlegen, Namen eintragen,
  Reihenfolge mit den Pfeilen ändern. Nur leere Warengruppen lassen sich löschen.
- **Artikel** (Mitte): die Schaltfläche **Artikel** (mit Plus) antippen. Rechts **Artikelname**,
  Bruttopreis, **USt-Satz** und **Tastenbeschriftung** eintragen und eine
  **Tastenfarbe** wählen. Pfeile verschieben die Taste in der Gruppe, das
  Augensymbol blendet sie aus oder ein.
- **Symbol ändern** öffnet neben der Vorschau eine Galerie mit 16 Bildern.
  Ein Bild antippen, die Vorschau prüfen und **Übernehmen** wählen.
  **Abbrechen** verwirft die Auswahl in der Galerie. Nach **Speichern**
  bleibt das Bild auch beim Umbenennen und nach einem Neustart erhalten.
  Für die bisherige Zuordnung **Automatisch** wählen, übernehmen und speichern.
- **Extras & Beilagen**: mit der Schaltfläche **Extra** (mit Plus) Namen und Aufpreis anlegen
  (auch 0,00 € für „scharf“ oder „ohne Zwiebel“). **USt-Satz mit Extras**
  gilt für die ganze Position, sobald ein Extra gewählt ist.
- **Archivieren** nimmt einen Artikel aus dem Verkauf. Unter **Archiv** lässt
  er sich wiederherstellen. Gebuchte Verkäufe bleiben unverändert.

Beispiel: Warengruppe „Speisen“, Artikel „Grillteller“ zu 8,90 €, Taste
„Grillmix“ in Violett, Extra „Mais“ mit 1,10 € Aufpreis. Ein Grillteller mit
Mais kostet 10,00 €.

Steuersätze vor dem Echtbetrieb mit der Steuerberatung abstimmen. Üblich
sind 10 % für Speisen und 20 % für die meisten Getränke. Ermäßigte Sätze für
bestimmte Lebensmittel (z. B. 4,9 % im Demokatalog beim Kornspitz) nur nach
Prüfung der konkreten Ware verwenden.

Während eine Zahlung offen ist, ist das Sortiment gesperrt. Offene Bestellungen
vor größeren Änderungen parken oder kassieren.

## 6. Schicht eröffnen und Wechselgeld

Ohne offene Schicht zeigt der große Knopf **Schicht eröffnen** statt **Kassieren**.

1. Wechselgeld in der Lade zählen, z. B. 100,00 €.
2. **Schicht** → Reiter **Schicht** → im Feld „Wechselgeld (Anfangsbestand) in €“
   den Betrag eintragen oder **€ 100,00**, **€ 150,00** oder **€ 200,00** antippen.
3. **Schicht eröffnen**. Oben erscheint „Schicht SCH-1 offen“. **Schließen**.

Eine offene Schicht bleibt nach einem Neustart erhalten. Neue Zahlungen und
Stornos sind nur mit offener Schicht möglich.

## 7. Schnell verkaufen

- **Artikel antippen** fügt ihn zur Bestellung hinzu. Mehrere Artikel dürfen
  rasch hintereinander getippt werden.
- **+** und **−** ändern die Menge, **×** entfernt die Position sofort.
- Über **Extras** die gewünschten Zusätze wählen, die
  „Neue Positionssumme“ prüfen, **Übernehmen**.
- **Notiz und Rabatt**: Notiz (z. B. „Abholung 12:45“), dann **Rabatt in
  Prozent** (ganze Zahl bis 99) oder **Rabatt in Euro**. „Neue Gesamtsumme“
  prüfen und **Übernehmen**.
- **Leeren** und danach **Verwerfen** löscht die ganze Bestellung.

Beispiele:

- 2 × Käsekrainer à 4,50 €, Pommes 3,80 €, Cola 2,90 € = **15,70 €**.
- Käsekrainer mit „Extra Käse“ (+1,00 €) und Cola: 8,40 €. Mit 10 % Rabatt
  wird ein fester Betrag von 0,84 € abgezogen: **7,56 €**.
- Korrektur vor dem Kassieren: Leberkäs-Semmel 3,90 € und versehentlich
  Kornspitz 2,20 €. Beim Kornspitz **×** tippen: Summe wieder **3,90 €**.
  Nur was zum Zeitpunkt des Kassierens in der Bestellung steht, wird gebucht.

## 8. Parken

Für Bestellungen, die später bezahlt werden (z. B. „Tisch 2“, „Abholung Müller“):

1. **Parken & öffnen** → „Name der Bestellung“ eintragen → **Bestellung parken**.
   Die Bestellung ist gespeichert, auch über einen Neustart.
2. Weiter verkaufen.
3. Später **Parken & öffnen** → bei der Bestellung **Wiederaufnehmen** →
   ggf. ergänzen → **Kassieren**. Nach dem Kassieren verschwindet der Eintrag.
4. Geänderte Parkbestellung ohne Kassieren sichern: in **Parken & öffnen**
   **Aktualisieren**.
5. Abgesagte Bestellung: **Löschen** → „Unbezahlte Parkbestellung löschen?“ → **Endgültig löschen**.

Beispiel: Bosna 4,90 € und Radler 3,20 € als „Tisch 2“ parken (8,10 €),
später wiederaufnehmen und kassieren.

## 9. Kassieren: Bar, Karte, Bar + Karte, Trinkgeld

Grundregel: **Erst „Zahlung vorbereiten“, dann Geld nehmen oder das
Terminal starten.** Die Kasse sichert den Vorgang vorher („Vorgang lokal
gesichert“). So geht nach einem Absturz nichts verloren und nichts wird
doppelt verlangt.

**Kassieren** öffnet „Zahlung“ mit „Zu zahlen“ und der enthaltenen
Umsatzsteuer je Satz.

### Bar

1. Reiter **Bar**. Gegebenes Geld eintragen oder **Passend**, **10 €**, **20 €**, **50 €**, **100 €** oder **200 €**.
2. **Zahlung vorbereiten**. „Zahlung abschließen“ zeigt Baranteil, Bargeld und Rückgeld.
3. Geld nehmen, **Bargeld erhalten & buchen**, **Lade öffnen**, Rückgeld geben.

Beispiel: 15,70 €, Gast gibt 20,00 € → Rückgeld **4,30 €**.

### Karte mit Anbindung

Unter **Schicht → Kartenterminal** die [Einrichtung und Kompatibilität](kartenterminals.md) prüfen. **Karte → Anbieter wählen → Terminal starten** übermittelt den Betrag. Den Gast am Gerät bezahlen lassen. Die Kasse bucht nach Bestätigung automatisch. Bei unklarem Ergebnis **Status prüfen** und den Vorgang abgleichen. Keine zweite Zahlung starten.

### Karte (manuelles externes Terminal)

Beim manuellen Weg den Betrag am externen Gerät eingeben. Die Kasse speichert keine Kartendaten.

1. **Karte manuell** direkt wählen oder im Reiter **Karte** den manuellen Weg und **Zahlung vorbereiten** antippen.
2. Den Betrag am Terminal kassieren.
3. **Nur bei Erfolg** am Terminal das Häkchen „Zahlung am externen Terminal
   erfolgreich“ setzen → **Verkauf buchen**.
4. Abgelehnt? Nicht buchen, sondern **Zahlung klären** (siehe unten).

Beispiel: Dürüm 6,50 € und Ayran 2,50 € = 9,00 € mit Karte.

### Bar + Karte (Mischzahlung)

1. Reiter **Bar + Karte** → „Kartenanteil in Euro“ eintragen → Bargeld eintragen oder **Passend**.
2. **Zahlung vorbereiten**.
3. Kartenanteil am Terminal kassieren. Bei automatischer Anbindung auf Bestätigung warten, sonst nach Erfolg Häkchen setzen.
4. Bargeld nehmen → **Bargeld erhalten & buchen**. Der Knopf bleibt grau, bis die Karte bestätigt ist.

Beispiel: 8,10 € → 3,10 € Karte und 5,00 € bar (Passend), Rückgeld 0,00 €.

### Trinkgeld

Nur Bartrinkgeld. Bleibt Rückgeld übrig und will der Gast es nicht zurück,
**Stimmt so · € …** antippen. Der Betrag wird als Bartrinkgeld getrennt vom
Umsatz geführt. Die USt rechnet nur mit dem Warenwert.

Beispiel: 9,50 €, Gast gibt 10,00 € und sagt „Stimmt so“: Umsatz 9,50 €,
Bartrinkgeld 0,50 €, in der Lade 10,00 €. Kartentrinkgeld ist nicht vorgesehen.

### Manuelle Zahlung klären (abbrechen)

Ist noch nichts bezahlt oder bereits alles zurückgegeben: **Zahlung klären** →
Häkchen „Keine Zahlung erhalten oder vollständig zurückerstattet“ →
**Vorgang aufheben**. Die Bestellung ist wieder bearbeitbar. Bereits am
Terminal bezahlte Beträge vorher am Terminal erstatten.

## 10. Beleg und Küchenbon

Nach dem Buchen zeigt die Kasse z. B. „Verkauf Nr. 1 · € 15,70 · Bar · Rückgeld € 4,30“
mit den Knöpfen **Beleg** und **Küchenbon**.

Im Dialogmodus gilt folgender Ablauf. Für Direktdruck siehe [Direktdruck](#direktdruck).

1. **Beleg** öffnet die Vorschau. **Beleg drucken** öffnet den Windows-Druckdialog.
2. Im Druckdialog den Bondrucker wählen (80 mm, Ränder „Keine“, ohne Kopf-
   und Fußzeilen). Vor jedem Druck den gewählten Drucker prüfen.
3. Die Kasse fragt „Liegt der Beleg vollständig und lesbar im Drucker?“:
   - **Ausdruck vollständig**, wenn der Bon lesbar und vollständig ist.
   - **Nicht gedruckt**, wenn der Dialog abgebrochen wurde, der falsche
     Drucker gewählt war oder Papier fehlt. Zuerst Warteschlange und Papier prüfen, bei fehlendem Ausdruck **Erneut drucken**.
4. Der **Küchenbon** enthält Mengen, Extras und Hinweise, aber keine Preise.

Drucken bucht nie etwas. **Erneut drucken** ist kein neuer Verkauf.

Nachdruck später: **Verlauf** → im Feld **Beleg-Nr.** die Nummer eintragen →
**Suchen** → **Kopie** (gekennzeichnet als „KOPIE“) oder **Küchenbon**
(gekennzeichnet als „NACHDRUCK“). Nur Ziffern suchen die gedruckte
Belegnummer, Vorgangsnummern aus dem Bericht mit `V-` oder `S-` eingeben.

## 11. Storno und Kartenerstattung

Ein Storno ist eine eigene Gegenbuchung. Der ursprüngliche Verkauf bleibt
erhalten. Die Schicht muss offen sein.

1. **Verlauf** → **Beleg-Nr.** eingeben → **Suchen**.
2. Beim Verkauf **Stornieren**. Die Kasse zeigt „Bar zurückgeben“ und
   den Erstattungsweg mit Beträgen.
3. **Stornogrund (Pflichtfeld)** eintragen, z. B. „Falsches Gericht“ →
   **Stornierung bestätigen**.
4. Barteil aus der Lade zurückgeben.
5. Bei **Karte automatisch erstatten** den Status im Verlauf prüfen. Nicht separat erstatten. In diesem Fall entfällt Schritt 6.
   Bei **Karte am Terminal erstatten** den Kartenteil am externen Terminal erstatten. Die Kasse meldet
   „Kartenerstattung offen. Bitte im Verlauf bestätigen.“
6. Nach erfolgreicher Erstattung: **Verlauf** → Beleg suchen →
   **Kartenerstattung bestätigen** → Häkchen „Ich habe am Terminal geprüft …“ →
   **Erstattung bestätigen**. Danach steht dort „Kartenerstattung erledigt“.

Beispiel: Verkauf Nr. 2 über 9,00 € mit Karte stornieren. Gegenbuchung
Nr. 5 über −9,00 €. Am Terminal 9,00 € erstatten und bestätigen.
Der Tagesbericht zeigt Verkäufe 36,70 €, Stornos −9,00 €, Umsatz 27,70 €.

Die Bestätigung ändert den Umsatz nicht erneut. Offene Erstattungen
bleiben in der Schichtübersicht als „Kartenerstattungen offen“ sichtbar.
Demoverkäufe aus der Zeit vor der RKSV-Inbetriebnahme lassen sich im
RKSV-Betrieb nicht stornieren.

## 12. Einlage und Entnahme

**Schicht** → Reiter **Kassenbewegung**:

1. **Einlage** (Geld in die Lade) oder **Entnahme** (Geld aus der Lade) wählen.
2. **Betrag in €** und **Grund (Pflichtfeld)** eintragen, z. B. „Wechselgeld
   nachgelegt“ oder „Bankeinzahlung“.
3. „Nach Buchung“ prüfen → **Kassenbewegung buchen**.

Beispiel: Sollbestand 124,60 €, Entnahme 50,00 € → Sollbestand 74,60 €.

Wurde die Buchung unterbrochen, zeigt **Schicht** eine Vormerkung. Bereits
gebuchte Beträge nur bestätigen, sonst erneut ausführen oder verwerfen. Die
Schicht lässt sich erst danach schließen.

## 13. Tagesabschluss

1. Offene Parkbestellungen kassieren oder löschen. Offene Kartenerstattungen bestätigen.
2. **Schicht** → Reiter **Schicht** zeigt den Kassenstand:
   Anfangsbestand + Einlagen − Entnahmen + Barverkäufe − Barerstattungen (Storno)
   + Bartrinkgeldsaldo − Gegenwert der erhaltenen Fremdwährungen = **Euro-Sollbestand**.
3. **Schicht abschließen** → Bargeld zählen → „Gezählter Istbestand in €“ eintragen.
4. Die Kasse zeigt **Kasse stimmt**, **Fehlbetrag** oder **Überschuss**.
   Bei Differenz zuerst nachzählen. Die Differenz wird dauerhaft gespeichert.
5. Häkchen „Ich habe den Bargeldbestand gezählt und schließe die Schicht
   verbindlich ab.“ → **Abschluss bestätigen**. Der Abschluss steht danach
   unter „Frühere Abschlüsse“.
6. Reiter **Tagesbericht**: Datum (Wien) prüfen. Grün „Summen stimmen mit
   dem Buchungsjournal überein.“ muss erscheinen. **CSV exportieren** legt den
   Bericht im Ordner `Exporte` der Kassendaten ab. Unter **Belege → Kopie**
   lässt sich ein Verkaufs- oder Stornobeleg mit dem damaligen Belegkopf nachdrucken.
7. Sicherung erstellen ([Abschnitt 14](#14-datensicherung)).

Beispiel eines Tages: Anfangsbestand 100,00 €. Verkäufe 15,70 € bar,
9,00 € Karte (später storniert), 8,10 € als 5,00 € bar + 3,10 € Karte,
3,90 € bar. Barverkäufe 24,60 €, **Sollbestand 124,60 €**. Gezählt
124,60 € → „Kasse stimmt“. Umsatz 27,70 €, davon Karte/Bankomat 3,10 €
und Bar 24,60 €. USt 10 %: 1,96 €, USt 20 %: 1,01 €.

Erscheint im Tagesbericht „Abweichung zwischen Bericht und Journal. CSV-Export
gesperrt.“: **Aktualisieren**. Bleibt die Meldung, nicht weiter verkaufen und
die Leitung den Bestand prüfen lassen.

## 14. Datensicherung

Die Kasse legt laufend automatische Kopien auf dem Gerät an. Diese gehen
bei Diebstahl oder Defekt mit dem Gerät verloren. Deshalb nach jedem
Schichtende eine **geschützte Sicherung auf einem getrennten Medium**:

1. **Schicht** → Reiter **Datensicherung** → „Geschützte Sicherung erstellen“.
2. „Zielpfad“: vollständiger Pfad auf dem USB-Stick mit neuem Dateinamen,
   z. B. `E:\kasse-2026-12-20.imbuss`.
3. Passwort (mindestens 10 Zeichen) zweimal eingeben. Das Passwort getrennt
   vom Stick aufbewahren. Ohne Passwort ist die Sicherung nicht lesbar.
4. **Sicherung erstellen** → „Sicherung geschrieben“.
5. **Diese Datei jetzt prüfen** → Passwort erneut eingeben → **Sicherung prüfen**.
6. Erst bei grün „Sicherung geprüft und lesbar“ gilt die Sicherung. Zeitpunkt,
   Kassennummer, Verkäufe und Parkbestellungen mit dem Tag vergleichen.
7. Stick sicher entfernen und getrennt von der Kasse lagern.

Offene, nicht geparkte Bestellungen sind in einer Sicherung nicht enthalten.
Vorher parken oder kassieren. Im RKSV-Betrieb zusätzlich mindestens
vierteljährlich unter **Schicht → RKSV** das DEP exportieren und extern sichern.

## 15. Störungen und was zu tun ist

### 15.1 Papier leer oder Druck abgebrochen

1. In der Belegvorschau **Nicht gedruckt** wählen. Die Kasse meldet „Kein
   vollständiger Ausdruck. Der Verkauf ist gespeichert.“
2. In Windows den wartenden Auftrag prüfen. Neue Rolle einlegen (bedruckbare Seite nach außen), Deckel schließen und die Ausgabe abwarten.
3. Nur bei leerer Warteschlange und fehlender Ausgabe **Erneut drucken** → Bondrucker wählen → Ausdruck prüfen → **Ausdruck vollständig**.

**Nicht erneut kassieren.** Der Verkauf ist bereits gebucht. Wurde die
Vorschau schon geschlossen: **Verlauf** → Belegnummer → **Kopie**.
Manche Drucker melden Papiermangel nicht an Windows. Ein abgebrochener
Auftrag kann nach dem Einlegen noch erscheinen. Dann liegen zwei Bons vor,
aber nur ein Verkauf.

### 15.2 Druck wiederholen, ohne erneut zu kassieren

Jede Belegausgabe (Beleg, Küchenbon, Kopie, Sonderbeleg) ist reiner Druck.
Vor jedem neuen Versuch die Windows-Warteschlange und die Papierausgabe prüfen. Wartende Aufträge zuerst klären. Es entstehen weder Verkauf noch Belegnummer.
Prüfen: Im **Verlauf** steht der Verkauf genau einmal.

### 15.3 Kassenlade geht nicht auf

Nach bestätigtem Gerätetest ist **Lade öffnen** oben auch ohne Verkauf
verfügbar. Bei Barbuchungen die Taste bei der Bestätigung verwenden.
Die Schicht und der Tagesbericht zählen jeden Versuch, auch wenn die Lade
geschlossen bleibt. Der Gerätetest zählt nicht. Es erfolgt keine automatische
Wiederholung. Ein Versuch ohne Schicht erscheint nur im Tagesbericht.

1. Bei bestätigter Buchung nicht erneut kassieren. Druckwarteschlange prüfen, ausstehende Ladenaufträge abbrechen.
2. Lade mit dem Schlüssel oder der Notöffnung unter der Lade öffnen.
3. Kabel zwischen Lade und Bondrucker sowie Schloss (Stellung „Betrieb“) prüfen.
4. Leitung informieren. Bargeld beim Kassensturz wie gewohnt zählen.

Bei unklarem Öffnungsimpuls die Lade beaufsichtigen. Unter **Schicht → Geräte**
die Meldung lesen, den ausstehenden Geräteauftrag in Windows prüfen und
gegebenenfalls abbrechen. Erst bei wirklich leerer Warteschlange **Warteschlange
geprüft und leer** wählen. Dann Testbon und Lade erneut prüfen und bestätigen.

### 15.4 Unbekannter Zahlungsstatus

Bei angebundenem Kartenterminal den [Ablauf zum Abgleich](kartenterminals.md#bedienung) verwenden. Für manuelle Zahlungen bei **Zahlung abgleichen** oder **Buchungsstatus ungeklärt** gilt

1. **Nicht erneut kassieren und keine neue Kartenzahlung starten.**
2. Am Kartenterminal die letzte Transaktion prüfen. Erhaltenes Bargeld getrennt bereithalten.
3. Ist die Zahlung erfolgt:
   - Bei „Zahlung abgleichen“ angezeigte Beträge prüfen, bei Karte das Häkchen
     nur nach erfolgreicher Terminalzahlung setzen, dann buchen.
   - Bei offener Buchung **Verkauf fortsetzen**. „Die Zahlung ist bereits
     erfasst. „Verkauf fortsetzen“ bucht genau diese Zahlung ohne neue Belastung.“
4. Ist nichts bezahlt: **Zahlung klären** → Häkchen → **Vorgang aufheben**.
5. Bei „Buchungsstatus ungeklärt“ Speicherplatz prüfen und **Erneut prüfen**.
6. Meldet die Kasse „Dieser Verkauf wurde bereits gebucht. Nicht erneut
   kassieren.“, Nummer und Betrag prüfen. Hat der Gast keinen Beleg,
   **Kopie** drucken, dann **Neue Bestellung**.

### 15.5 Absturz und Neustart

1. Kasse neu starten.
2. Die Kasse gleicht den letzten Vorgang ab („Buchungsstatus wird geprüft …“).
3. Wird ein bestätigter Verkauf angezeigt: prüfen, ggf. **Kopie** drucken, dann **Neue Bestellung**.
4. Offene Zahlung: wie [15.4](#154-unbekannter-zahlungsstatus).
5. Offene Schicht und Parkbestellungen bleiben erhalten. Eine nicht geparkte
   Bestellung ohne vorbereitete Zahlung ist nach einem Absturz verloren und
   muss neu getippt werden.

### 15.6 Speicherfehler

- **Beim Start** erscheint „Imbuss – Speicherfehler“ mit „Die Kasse ist
  nicht bereit.“: Speicherplatz und Datenträger prüfen, dann **Erneut prüfen**.
  **Beenden** schließt die Kasse. Nicht kassieren, solange der Fehler besteht.
- **Im Betrieb** („Speicherstatus ungeklärt“, „Bitte prüfen Sie den lokalen
  Speicher.“): Die Bestellung bleibt erhalten. Speicherplatz freigeben, erneut
  versuchen. Kein Geld annehmen, bevor die Kasse „Vorgang lokal gesichert“ zeigt.
- **Hinweisleiste „Sicherung fehlgeschlagen“ oder „Sicherung überfällig“**:
  freien Platz prüfen und **Sicherung prüfen** antippen.
- Bleibt ein Fehler bestehen: auf Ersatzkasse wechseln oder händische Belege
  mit Durchschrift ausstellen und später nacherfassen. Leitung informieren.

## 16. Ersatzgerät und Wiederherstellung

Nur die Leitung. Die alte Kasse darf **nie parallel** weiterbuchen.

1. Alte Kasse außer Betrieb nehmen. Den letzten tatsächlich ausgegebenen
   Originalbeleg und eigene Aufzeichnungen bereitlegen.
2. Auf dem Ersatzgerät die Kasse installieren ([windows-installation.md](windows-installation.md)).
   Direkt in der Ersteinrichtung **Ersatzgerät?** wählen oder **Schicht → Datensicherung** öffnen.
3. Unter „Sicherung prüfen & wiederherstellen“ die **Sicherungsdatei** und das
   **Passwort der Sicherung** eingeben → **Sicherung prüfen**.
4. Zeitpunkt, Kassennummer, letzten Fiskalbeleg, Verkäufe und Parkbestellungen
   mit den Aufzeichnungen vergleichen. Fehlen Vorgänge, nicht fortfahren und
   eine neuere Sicherung beschaffen.
5. Häkchen „Ich habe Zeitpunkt, Kassennummer und letzte Belegnummer geprüft …“
   → **Wiederherstellen …** → bestätigen.
6. **Kontinuitätsprüfung**: Die Kasse zeigt „Kontinuität prüfen“ und
   „Verkauf gesperrt“.
   - Mit Fiskalbelegen: im Feld „QR-Inhalt des letzten ausgegebenen Belegs“
     den QR-Code des letzten **Originalbelegs auf Papier** scannen oder einfügen.
     Ein Code aus der Sicherung selbst reicht nicht.
   - Ohne Fiskalbelege (Demo): den Stand anhand der eigenen Aufzeichnungen prüfen.
   - Häkchen „Ich habe den letzten Stand unabhängig geprüft. Es gibt keine
     neueren Vorgänge und die alte Kasse ist außer Betrieb.“ →
     **Nachweis prüfen und Kasse freigeben**.
7. Danach Tagesbericht, offene Schicht und Parkbestellungen kontrollieren und
   übernommene Zahlungen mit Terminal und Bargeld abgleichen.

Lehnt die Kasse den Nachweis ab, bleibt der Verkauf gesperrt. Nicht umgehen,
sondern den neuesten vollständigen Stand beschaffen. Die Kontinuitätsprüfung
erscheint auch, wenn die Kasse eine Rücksetzung ihrer Daten erkennt.

## 17. RKSV: Inbetriebnahme, Signaturausfall, Stilllegung

Nur die Leitung. Ausführliche Schritte und Rechtsgrundlagen im [README](../README.md#rksv-inbetriebnahme).

### 17.1 Inbetriebnahme

Vorher Probelauf im Demomodus abschließen und die Demoschicht schließen.
Unter **Schicht → RKSV** führt die Kasse durch:

1. **Betriebsdaten & Kassen-ID**: Anschrift, Steuernummer oder UID, je Unternehmen eindeutige Kassen-ID.
2. **Signaturgerät & Zertifikat** – A-Trust a.sign RK CHIP einstecken.
   Die **Karten-PIN** mit 4 oder 6 Ziffern eingeben, **PIN speichern und prüfen**
   antippen und die Bestätigung abwarten. Die Kasse leert das Feld und
   übernimmt die bestätigte PIN sofort. Danach **Signaturgerät prüfen** wählen.
3. **AES-Schlüssel & Prüfwert**: Schlüssel erzeugen und sicher verwahren.
4. **Startbeleg**: erstellen, drucken, aufbewahren. Danach ist der Verkauf bis Schritt 6 gesperrt.
5. **FinanzOnline-Registrierung**: binnen einer Woche Signaturerstellungseinheit und
   Kasse registrieren. Die Kasse meldet nichts selbst. Datum und Referenz eintragen.
6. **Startbeleg prüfen**: mit der BMF-Belegcheck-App den QR-Code des gedruckten
   Startbelegs scannen. Nur ein tatsächlich positives Ergebnis als
   **Prüfung erfolgreich** eintragen. Prüfprotokoll mit dem Startbeleg aufbewahren.

Erst bei „RKSV aktiv“ und erledigten Abnahmen aus Abschnitt 1 eine neue
Schicht eröffnen und echt verkaufen. Am Monatsende den **Monatsbeleg**, im
Dezember den **Jahresbeleg** erstellen. Den Jahresbeleg drucken, mit der
BMF-Belegcheck-App prüfen und das Ergebnis eintragen.

#### Karten-PIN im Alltag

- Bei fehlendem Leser zuerst Anschluss und Treiber prüfen. Bei fehlender Karte
  die registrierte Karte einstecken. **Status neu laden** kostet keinen PIN-Versuch.
- Bei falscher PIN die verbleibenden Versuche beachten. Nicht raten. Die richtige
  PIN bei der Leitung klären. Bei gesperrter Karte mit A-Trust die Entsperrung
  klären und danach die Kasse neu starten.
- Die Windows-Anmeldeinformationsverwaltung bzw. der Linux Secret Service
  verwahrt die PIN für das Kassenkonto. Unter Linux den Schlüsselbund vor
  dem Kassenstart entsperren. Bei **nur für diese Sitzung** vor
  dem ersten Verkauf nach jedem Neustart unter **Schicht → RKSV** erneut
  eingeben. Auf einer Ersatzkasse ebenfalls einrichten. Sicherungen enthalten
  keine Karten-PIN.
- Für die Technik sind zwei Umgebungsvariablen optional. `RKSV_READER` wählt
  den Leser, `RKSV_CARD_PIN` dient nur als Ersatz, wenn keine gespeicherte PIN
  verfügbar ist.

### 17.2 Sonderbelege

Unter **Schicht → RKSV**: **Nullbeleg** (Kontrolle über 0,00 €),
**Trainingsbeleg** (Übung über 1,00 €, kein Umsatz), Monats- und Jahresbeleg.
Die Kasse fragt nach dem Druck „Liegt der … vollständig und lesbar im Drucker?“.
**Nicht gedruckt** → **Erneut drucken** erzeugt keinen neuen Beleg.

### 17.3 Signaturausfall

Erscheint der rote Kasten „Sicherheitseinrichtung ausgefallen“:

1. Wenn möglich auf eine Ersatzkasse wechseln.
2. Sonst weiter verkaufen. Alle Belege tragen den Hinweis „Sicherheitseinrichtung ausgefallen“.
3. Karte und Leser prüfen. Ein bekannter Defekt wird unter **Schicht → RKSV**
   mit **Ausfall erfassen** eingetragen.
4. Nach der Behebung **Ausfall & Wiederherstellung** bzw. unter **Schicht → RKSV**
   **Wiederherstellen & Sammelbeleg erstellen**. Erst der signierte Sammelbeleg beendet den Ausfall.
5. Dauert der Ausfall über 48 Stunden, Beginn und Ende ohne unnötigen Aufschub in FinanzOnline melden.
6. Ist die Karte endgültig defekt, vor dem Einsatz einer neuen Karte fachlich
   klären lassen (Kassenhersteller, Steuerberatung oder Finanzamt).

### 17.4 Endgültige Stilllegung

Nur bei tatsächlicher Außerbetriebnahme der Kasse, nicht bei Gerätetausch:

1. Schicht abschließen, fällige Monats- und Jahresbelege erledigen.
2. **Schicht → RKSV** → **Kasse endgültig außer Betrieb nehmen** → Kassen-ID bestätigen →
   **Schlussbeleg erstellen & Kasse stilllegen**.
3. Schlussbeleg ausdrucken und aufbewahren, DEP exportieren und extern sichern,
   Außerbetriebnahme in FinanzOnline melden.

Danach sind keine Verkäufe oder Stornos mehr möglich. Nachdruck und Export
bleiben verfügbar. Die Kassendaten sieben Jahre aufbewahren.

## Anzeige und Belegsuche

Oben stehen Wochentag, Datum und Uhrzeit für Wien. Bei Barzahlung lassen
sich auch 100 € und 200 € direkt auswählen. Für einzelne Beilagen normale
Artikel in der Warengruppe „Beilagen“ anlegen. Ohne Extras öffnet der Stift
die Notiz. Die Kassenbewegungen zeigen den Anfangsbestand der Schicht
auch im Tagesbericht am Eröffnungstag. Er zählt nicht als Einlage.

Im Verlauf nach dem genauen Verkaufsbetrag in Euro und nach Uhrzeit suchen.
Die Uhrzeit gilt für Verkauf oder Storno am gewählten Wiener Tag (Vorgabe
heute), einschließlich der Endminute. Bei der Umstellung auf Winterzeit
werden beide Vorkommen derselben Uhrzeit durchsucht.

## Eingabe am Touchscreen

**Schicht → Einstellungen → Bildschirmtastatur** speichert die Auswahl sofort.
**Automatisch** reagiert auf Finger und Stift. Wenn der Bildschirm Berührungen
als Mausklick übermittelt, **Immer** wählen. Mit externer Tastatur ist auch
**Aus** möglich. Vor der Kassenfreigabe gilt die Automatik. Die Geräteauswahl
und ein bestätigter Test bleiben erhalten.

Betragsfelder öffnen den Ziffernblock. **C** leert das Feld, **←** entfernt
das Zeichen vor der Einfügemarke. **Umschalt** gilt für den nächsten Buchstaben.
**123 ?!** öffnet die Zeichenansicht, **ABC** wechselt zurück. **Enter** fügt in
einer Notiz eine neue Zeile ein. **Fertig** schließt die Tastatur. Datum als TTMMJJJJ und Uhrzeit als HHMM eingeben und mit **Fertig** übernehmen. Passwörter
und PINs bei der Eingabe vor fremden Blicken schützen.

Im Zahlungsdialog bleibt der Ziffernblock sichtbar. Bei geteilter Zahlung das
Feld für den Kartenanteil antippen und eingeben, danach auf Bargeld wechseln.
Ziel über dem Ziffernblock und beide Beträge vor der Freigabe prüfen.

## Mitarbeiter und Schichtwechsel

1. **Schicht → Mitarbeiter → + Mitarbeiter** wählen. Die erste Person erhält
   die Rolle Leitung. Mindestens eine Leitung muss aktiv bleiben. Für die
   Leitung eine PIN setzen, sonst kann jeder am Gerät diese Rolle auswählen.
2. Unter **Bediener wählen** den eigenen Namen und gegebenenfalls die PIN
   eingeben. Nach fünf Fehlversuchen ist die Person 30 Sekunden gesperrt.
   Nach jedem Neustart erneut anmelden. Eine bereits vorgemerkte Zahlung
   unter dem ursprünglichen Namen abgleichen und abschließen.
3. Als Leitung weitere Personen anlegen, bearbeiten oder über **Aktiv**
   deaktivieren. Ein leeres PIN-Feld behält die bisherige PIN. Zum Entfernen
   **PIN entfernen** wählen. Nach Änderung des eigenen Eintrags erneut anmelden.
   Bei Bedienerwechsel den neuen Namen oben kontrollieren.
4. Zum Wechsel den Bestand zählen und die Schicht abschließen. **Schicht
   übergeben** wählen und die nächste Person anmelden. Den vorgeschlagenen
   Anfangsbestand mit dem übergebenen Bargeld vergleichen, gegebenenfalls
   korrigieren und die Schicht eröffnen. Der Tagesbericht kann später folgen.

Verlauf und Kundenbeleg zeigen den bei Buchung gespeicherten Namen. Frühere
Abschlüsse nennen die Personen bei Eröffnung und Abschluss. Alte Buchungen
ohne Mitarbeiterzuordnung bleiben unverändert.

## Arbeitszeit und Pausen

Nach der Anmeldung nochmals auf den Namen tippen. Mit **Kommen** beginnt die
Arbeitszeit. **Pause** und **Pause Ende** markieren die Unterbrechung. Am
Dienstende **Gehen** antippen. Beim Schichtwechsel erscheinen Erinnerungen.
Die Schicht lässt sich auch ohne Zeitbuchung eröffnen und schließen.

Unter **Schicht → Mitarbeiter** stehen die eigenen Zeiten. Die Leitung kann
andere Personen auswählen. Von und Bis gelten jeweils für den ganzen Wiener
Kalendertag. Die Anzeige in Stunden und Minuten berücksichtigt laufende
Dienste bis zum aktuellen Zeitpunkt und grenzt über Mitternacht laufende
Dienste am Periodenrand ab. **CSV exportieren** speichert Zeiten und Summen.

Für eine falsche Uhrzeit als Leitung **Korrigieren** antippen. Datum und
Wiener Uhrzeit wählen. Bei der doppelten Herbststunde Sommer- oder Winterzeit
auswählen. Die ausgelassene Frühlingsstunde ist ungültig. Grund angeben und
speichern. Das Original bleibt erhalten. Die Auswertung zählt die Korrektur.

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
