# Unabhängige RKSV-/DEP-Referenzprüfung

Lokal und offline ausführbares Prüfwerkzeug für Datenerfassungsprotokolle (DEP) nach der
Registrierkassensicherheitsverordnung (Algorithmensuite R1). Es nutzt **nur Node.js-Standardmodule**
(`node:crypto` für SHA-256, AES-256-CTR, ECDSA P-256 und X.509; `node:fs`) und importiert **keine**
Module der Kasse (weder `app/` noch `src-tauri/`). Benötigt Node.js ≥ 20, keine npm-Pakete,
keine Änderung an `package.json`.

| Datei | Inhalt |
| --- | --- |
| `rksv-pruefung.mjs` | Prüfwerkzeug (CLI und Funktion `pruefeDep`) |
| `rksv-pruefung.test.mjs` | Tests (`node:test`) |
| `testkasse.mjs` | **nur Testmaterial**: erzeugt Belegketten mit Laufzeitschlüsseln, optional Test-CA via OpenSSL |
| `referenz/bmf-mustercode-1.0.0/` | **nur Testmaterial**: veröffentlichte BMF-Referenzdaten, Herkunft in `HERKUNFT.md` |

## Aufruf

```bash
node tests/rksv/rksv-pruefung.mjs \
  --dep <dep-export.json> \
  --aes-schluessel <datei-mit-base64-aes-schluessel> \
  [--schluessel <oeffentliche-schluessel.json>] \
  [--qr <qr-nutzdaten.json|.txt>] [--auszug] [--json]
```

* `--aes-schluessel`: Textdatei mit dem Base64-Schlüssel (oder JSON mit `base64AESKey`). Wird
  getrennt vom DEP übergeben; ausgegeben wird nur der Prüfwert laut BMF (4 Zeichen).
* `--schluessel`: öffentliche Schlüssel/Zertifikate je Zertifikat-Seriennummer bzw. Schlüssel-ID
  (BMF-Format `{"certificateOrPublicKeyMap": {...}}` oder `{"<id>": "<Base64-DER>"}`). Nötig, wenn
  Gruppen kein `Signaturzertifikat` enthalten (geschlossene Systeme, BMF-Beispiele).
* `--qr`: QR-Nutzdaten in Belegreihenfolge, JSON-Array (wie `qr-code-rep.json`) oder eine Zeile je Beleg.
* `--auszug`: DEP beginnt nicht mit dem Startbeleg; Kette und Zähler werden ab dem ersten Beleg geprüft.

**Exitcodes:** `0` gültig · `1` abgelehnt (mindestens ein Befund) · `2` Aufruffehler (Argumente) ·
`3` Eingabedatei fehlt/unlesbar oder AES-Schlüssel ungültig.

## Was geprüft wird

1. **Struktur:** Objekt nur mit `Belege-Gruppe` (nicht leer); jede Gruppe genau `Signaturzertifikat`
   (Text), `Zertifizierungsstellen` (Textliste), `Belege-kompakt` (nicht leere Textliste).
2. **Zertifikatsgruppen:** Zertifikat lesbar, P-256-Schlüssel, Seriennummer = Belegfeld
   „Zertifikat-Seriennummer“, Ausstellung durch die erste Zertifizierungsstelle (Signatur geprüft);
   Hinweis bei zwei aufeinanderfolgenden Gruppen mit gleichem Zertifikat.
3. **JWS:** Header exakt `{"alg":"ES256"}`, kanonisches Base64url, 13 Felder `_R1-ATn_…`.
4. **ES256-Signaturen** (64 Byte R ‖ S) mit Gruppenzertifikat oder `--schluessel`.
5. **Verkettung ab Startbeleg:** erster Beleg mit SHA-256(Kassen-ID)[0..8], danach SHA-256 der
   vorigen JWS-Kompaktdarstellung; Startbeleg ist signierter Nullbeleg.
6. **Kopfdaten:** gleichbleibende Kassen-ID, eindeutige Belegnummern, gültige und nicht rückläufige
   Belegzeit, Seriennummer hexadezimal (offen) bzw. `{S|U|G}:ID-Schlüssel` bei `AT0`.
7. **Steuerfelder:** Format `-?Euro,Cent` für Normal, Ermäßigt-1, Ermäßigt-2, Null, Besonders; Summen
   je Feld in der Statistik. **Betrag-Satz-Besonders** enthält 19 % und seit 1. 7. 2026 den Satz
   **4,9 %** (BMF-Information zur RKSV-Anlage, im Mustercode-README zitiert); er zählt wie alle
   Felder in den Umsatzzähler.
8. **Zählerverlauf:** AES-256-ICM-Entschlüsselung (IV = SHA-256(Kassen-ID ‖ Belegnummer)[0..16],
   5–16 Byte Zweierkomplement) gegen die laufende Summe aller Belege außer Training.
9. **Kennzeichen:** Storno `U1RP` (zählt), Training `VFJB` (zählt nicht).
10. **Nullbelege** müssen signiert sein; der **Ausfallwert** muss exakt
    „Sicherheitseinrichtung ausgefallen“ sein; nach Ausfallbelegen muss der nächste signierte Beleg
    ein **Sammelbeleg** (Nullbeleg) sein. Ein DEP, das im Ausfall endet, ist gültig mit Hinweis.
11. **QR-Übereinstimmung:** jeder QR-Inhalt = JWS-Nutzdaten `_` Base64(Signatur), gleiche Anzahl.

## Reproduzierbare Offline-Tests

```bash
node --test tests/rksv/                      # 23 Tests, ohne Netz
npx eslint tests/rksv --max-warnings=0       # Lint wie im Projekt
# Einzelprüfung einer BMF-Referenz (Exitcode 0):
R=tests/rksv/referenz/bmf-mustercode-1.0.0/offen-szenario-1
node tests/rksv/rksv-pruefung.mjs --dep $R/dep-export.json --aes-schluessel $R/test-aes-schluessel.txt \
  --schluessel $R/oeffentliche-schluessel.json --qr $R/qr-code-rep.json
```

Die Tests prüfen vier BMF-Referenzszenarien (offenes System `AT100`, geschlossenes System `AT0`, je
80–81 Belege mit Start-, Standard-, Storno-, Trainings-, Null- und Ausfallbelegen) als gültig und
lehnen gezielt verfälschte Kopien ab: geänderter Betrag, entfernter bzw. vertauschter Beleg, falscher
AES-Schlüssel, fehlende Schlüssel, Demosignatur statt Ausfallwert, abweichende QR-Daten, Strukturfehler.
Eine eigene, zur Laufzeit signierte Kette deckt 4,9 % im besonderen Satz, negative Beträge,
5-Byte-Zähler, Monats-/Jahres-(Null-)Belege, Ausfall mit und ohne Sammelbeleg, unsignierte Null- und
Startbelege, gezählte Training- bzw. ungezählte Stornobeträge, doppelte Belegnummern, falsches
Seriennummernformat und – sofern `openssl` installiert ist – Zertifikatsgruppen mit CA und
Einheitenwechsel ab. Exitcodes werden über die CLI getestet.

## Später: Prüfung unseres Kassenexports

Derzeit gibt es noch keinen DEP-Export der Kasse; die Prüfung läuft deshalb gegen die BMF-Beispiele.
Sobald der Export vorhanden ist:

1. In der Kasse eine **Test- oder Trainingskasse** (eigene Kassen-ID, Test-AES-Schlüssel, Simulator
   oder Testkarte) Belege erzeugen und das DEP sowie die QR-Inhalte exportieren – Dateien
   **außerhalb des Repositorys** ablegen (z. B. `/tmp/kasse-test/`).
2. Den Test-AES-Schlüssel in eine eigene Datei legen (`chmod 600`), bei Kartenbetrieb sind keine
   `--schluessel` nötig, wenn die Gruppen das Signaturzertifikat enthalten.
3. `node tests/rksv/rksv-pruefung.mjs --dep /tmp/kasse-test/dep.json --aes-schluessel /tmp/kasse-test/aes.txt --qr /tmp/kasse-test/qr.txt`
   → Exitcode 0 erwartet; Befunde einzeln beheben.
4. Für eine Produktivkasse nur mit Zustimmung des Unternehmers prüfen; produktive AES-Schlüssel,
   DEP-Dateien und Belegdaten **nie** in das Repository übernehmen und danach löschen.

Zusätzlich empfohlen: dasselbe DEP mit dem offiziellen BMF-Prüftool (`regkassen-verification-1.1.1`,
Java, Releases des Mustercodes) gegenprüfen.

## Grenzen

* Keine Prüfung der Zertifikatskette bis zu einer vertrauenswürdigen Wurzel, keine Sperrlisten
  (OCSP/CRL) und keine Prüfung, ob die Signatureinheit in FinanzOnline registriert ist.
* Gültigkeitszeiträume der Zertifikate werden nicht gegen die Belegzeit geprüft.
* Belegart wird aus dem Code abgeleitet: Monats-, Jahres-, Sammel- und Schlussbelege sind als
  Nullbelege nicht unterscheidbar; ob ein Monatsbeleg je Monat vorhanden ist, wird nicht geprüft.
* Ob 4,9 % oder 19 % im besonderen Satz vorliegen, ist aus dem Beleg nicht ersichtlich.
* Bei der Zeitumstellung werden beide möglichen Wiener UTC-Abstände berücksichtigt.
* OCR- und URL-Darstellung des Belegcodes werden nicht geprüft, nur die QR-Darstellung.
* Die Prüfung ersetzt nicht das BMF-Prüftool bzw. die Belegcheck-App des BMF.

## Quellen

* BMF: Registrierkassen – Technische Informationen (Detailspezifikation, Festlegungen zu Detailfragen
  V1.2, Prüfwertberechnung AES-Schlüssel):
  <https://www.bmf.gv.at/public/informationen/registrierkassen-beispiele-detailspezifikation.html>
* BMF-Mustercode und Referenzausgaben: <https://github.com/BMF-RKSV-Technik/at-registrierkassen-mustercode>
  (README: 4,9 % als „Betrag-Satz-Besonders“ ab 1. 7. 2026)
* RKSV samt Anlage: <https://ris.bka.gv.at/GeltendeFassung.wxe?Abfrage=Bundesnormen&Gesetzesnummer=20009390>
