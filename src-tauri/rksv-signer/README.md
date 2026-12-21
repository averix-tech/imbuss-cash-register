# rksv-signer – Offline-Signatur mit der A-Trust a.sign RK CHIP

Eigenständige Rust-Bibliothek, die eine österreichische RKSV-Signaturerstellungseinheit
**lokal und ohne Netz** anspricht: die Smartcard **a.sign RK CHIP** von A-Trust in einem
PC/SC-Kartenleser. Grundlage sind ausschließlich veröffentlichte Herstellerunterlagen:

* A-Trust „Cash register smart card – Developer Manual“ V0.3 (APDU-Schnittstelle) und die
  zugehörigen C#-Beispiele, <https://github.com/A-Trust/RKSV> → `a.sign RK CHIP/APDU Examples`
  (verlinkt vom A-Trust-RKSV-Portfolio)
* A-Trust „Aktivierungshilfe a.sign RK CHIP“ (Aktivierung, Standard-PIN `123456`)
* BMF „Festlegungen zu Detailfragen der RKSV“ V1.2: Zertifikat-Seriennummer **hexadezimal ohne 0x**
* RKSV-Detailspezifikation: Algorithmus R1 = ES256 (ECDSA P-256 mit SHA-256)

## Was die Bibliothek leistet

| Funktion | API |
| --- | --- |
| Gerätestatus (bereit, kein Leser, keine Karte, falsche Karte, PIN, Zertifikat, nicht konfiguriert) | `RksvCardSigner::status()` → `DeviceStatus` |
| Zertifikat (DER), Seriennummer hex/dezimal, Aussteller, Gültigkeit, öffentlicher Schlüssel | `device_info()`, `certificate_der()`, `certificate_serial_hex()` |
| Vertrauensdiensteanbieter-Kennung (A-Trust = `AT1`) | `zda_id()` |
| ES256-Signatur, Ergebnis R ‖ S (64 Byte) | `sign_es256(signing_input: &[u8]) -> Result<[u8; 64]>` |
| Wiederverbindung | automatisch genau einmal pro Signatur, ausdrücklich über `reconnect()` |

`sign_es256` erwartet die JWS-Signatureingabe `Base64url(Header).Base64url(Payload)`, wie sie
`rksv_core::PreparedReceipt::signing_input()` liefert:

1. Eingabe wird geprüft; ein bereits berechneter Hash oder beliebige Bytes werden mit
   `InvalidInput` abgewiesen.
2. **SHA-256 wird genau einmal** in der Bibliothek gebildet. Die Karte signiert den Hash
   (ACOS: `PUT HASH` + `COMPUTE DIGITAL SIGNATURE`; CardOS 5.3/ACOS ID: `COMPUTE DIGITAL
   SIGNATURE` mit Hash), sie hasht nicht erneut. Eine doppelte Hashbildung würde in Schritt 3
   auffallen.
3. Die Kartenantwort wird mit dem **öffentlichen Schlüssel des Kartenzertifikats** über die
   Signatureingabe geprüft (die Prüfung hasht selbst einmal). Ungültig → `InvalidSignature`.
4. Rückgabe R ‖ S (64 Byte); eine DER-kodierte Kartenantwort wird umgewandelt.

Es gibt **keinen** Ersatz durch Software- oder Demosignaturen. Der Simulator ist ein eigener
Transport, nie ein Rückfallweg, und ist über `DeviceInfo::simulated`/`DeviceStatus::simulated`
immer erkennbar.

### Typisierte Fehler (`SignerError`)

| Fehler | Bedeutung | Empfehlung für die Kasse |
| --- | --- | --- |
| `NotConfigured` | PIN fehlt oder nicht 4/6 Ziffern | Inbetriebnahme sperren, Einrichtung öffnen |
| `WrongCard` | unbekannte ATR, Signaturanwendung fehlt, Aussteller nicht zugeordnet, andere Seriennummer als registriert, Kartentausch | Kein Signieren; Hinweis „falsche Karte“ |
| `Unavailable(NoReader/NoCard/ConnectionLost/Service/CardStatus)` | Einheit nicht erreichbar | Beleg mit „Sicherheitseinrichtung ausgefallen“ (`rksv_core::SignatureOutcome::DeviceFailure`), Ausfall anzeigen |
| `InvalidSignature` | Karte lieferte Signatur, die nicht zum Zertifikat passt | wie Ausfall behandeln und melden – nie die Signatur verwenden |
| `WrongPin { retries_left }` / `PinBlocked` | PIN abgelehnt bzw. gesperrt | Keine automatische Wiederholung. Eine korrigierte Eingabe ist nur bei verbleibenden Versuchen möglich |
| `CertificateNotValid` | Zertifikat abgelaufen/noch nicht gültig | neue Karte, neue Registrierung |
| `InvalidInput` | keine JWS-Signatureingabe | Programmierfehler |

## Unterstützte Hardware und Plattformen

* **Karten:** a.sign RK CHIP aller drei dokumentierten Generationen, erkannt an der ATR
  (Präfixe aus `CashRegisterSmartCardFactory.cs`):
  * ACOS (`3BBF11008131FE45455041…`, `3BBF11008131FE454D4341…`) – PIN-Block ASCII, Referenz 0x81
  * CardOS 5.3 (`3BDF18008131FE588031B052…`, `3BDF18008131FE58803190…`) – PIN-Block Format 2, 0x81
  * ACOS ID (V2 kalt/warm, V3, V4.1) – PIN-Block Format 2, Referenz 0x8A
* **Leser:** jeder PC/SC-fähige Kontakt-Chipkartenleser (USB-CCID), Protokoll T=1 laut A-Trust.
* **Nicht unterstützt:** a.sign RK HSM (online, nicht offlinefähig), a.sign RK EXE/COM/DLL
  (nur Windows, wird nicht benötigt), Karten anderer Anbieter (Ausstellerzuordnung erweiterbar
  über `SignerConfig::issuers`, aber nur A-Trust ist umgesetzt und dokumentiert).
* **Plattformen** (Cargo-Feature `pcsc`):
  * Windows 10/11: WinSCard ist Teil des Systems, Leser-Treiber genügt.
  * macOS: PCSC.framework ist Teil des Systems.
  * Linux (Debian/Ubuntu): Laufzeit `pcscd libccid`, zum Bauen zusätzlich `libpcsclite-dev
    pkgconf`. Der Dienst muss laufen (`systemctl enable --now pcscd.socket`).

Ohne Feature `pcsc` baut die Bibliothek ohne PC/SC-Abhängigkeit (Simulator und Tests).

## Einrichtung an der Kasse (Schritt für Schritt)

1. **Karte aktivieren** mit der A-Trust-Aktivierungssoftware (Ordnungsbegriff UID, GLN oder
   Steuernummer). Danach lautet die PIN `123456`; sie sollte mit A-Trust-Werkzeugen geändert werden.
2. **Leser anschließen**, unter Linux `pcscd` installieren und starten. Prüfen:
   `pcsc_scan` (Paket `pcsc-tools`) zeigt Leser und ATR.
3. **Gerätetest** am echten Gerät ausführen (siehe unten). Er zeigt ZDA-ID `AT1` und die
   Seriennummer hex.
4. **Schicht → RKSV → Schritt 2** öffnen, **Karten-PIN** (4 oder 6 Ziffern)
   eingeben und **PIN speichern und prüfen** wählen. Nach erfolgreicher Prüfung
   übernimmt die Kasse die PIN sofort. Windows-Anmeldeinformationsverwaltung bzw.
   Linux Secret Service haben Vorrang vor der optionalen Variable `RKSV_CARD_PIN`.
   Bei **nur für diese Sitzung** nach jedem Neustart erneut eingeben. Optional
   wählt `RKSV_READER` den Leser.
5. **Signaturgerät prüfen** wählen, AES-Schlüssel erzeugen und Startbeleg erstellen.
6. Mit der [RKSV-Inbetriebnahme](../../README.md#rksv-inbetriebnahme) fortfahren
   und die Registrierung und Startbelegprüfung dokumentieren.

Einbindung (Projektleitung): `RksvCardSigner<PcscTransport>` in einem `Mutex` halten,
`SigningDevice` von `rksv-core` aus `device_info()` (ZDA-ID, Seriennummer hex, Schlüssel)
bilden, `sign_es256(prepared.signing_input().as_bytes())` aufrufen und bei `Err` den Beleg mit
`SignatureOutcome::DeviceFailure` abschließen. `status()` eignet sich für die Statusanzeige
(fragt Karte nur ab, kein PIN-Versuch).

## Reproduzierbarer Test am echten Gerät

Das separate Testprogramm liest die PIN aus der Prozessumgebung. Es greift
nicht auf den PIN-Speicher der Kasse zu.

```bash
cd src-tauri/rksv-signer
# Linux einmalig: sudo apt install pcscd libccid libpcsclite-dev pkgconf pcsc-tools
read -r -p "Seriennummer (hex): " serial
read -r -s -p "Karten-PIN: " pin
RKSV_CARD_PIN="$pin" cargo run --features pcsc --example hardware_check -- \
    --count 5 --expect-serial "$serial" --reconnect-test
unset pin
```

Erwartete Ausgabe: Leserliste, Status `Ready`, Karte/ZDA `AT1`/Seriennummer, fünf gültige
Signaturen mit Laufzeit, beim Reconnect-Test „Karte gezogen erkannt“, „Signatur ohne Karte
abgewiesen“, „Karte wieder bereit“, eine weitere gültige Signatur und `Ergebnis: BESTANDEN`
(Exit-Code 0). `--reader` wählt einen bestimmten Leser (Namensteil). Ohne `--expect-serial`
wird die Seriennummer nur angezeigt.

## Tests ohne Hardware

```bash
cd src-tauri/rksv-signer
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
# mit PC/SC (Linux braucht libpcsclite-dev):
cargo clippy --all-targets --features pcsc -- -D warnings
```

Der Transport ist injizierbar (`CardTransport`). `simulator::simulator()` bildet die
dokumentierten APDUs aller drei Kartengenerationen nach; Schlüssel und Zertifikat entstehen
bei jedem Start im Speicher, im Projekt liegen **keine privaten Schlüssel**. Die Testdaten
für Erfolg, Ausfall und Wiederverbindung sind in [TESTDATEN.md](TESTDATEN.md) beschrieben.

## Tatsächlich gelaufene Hardwaretests

**Keine.** In der Entwicklungsumgebung gab es weder Kartenleser noch a.sign RK CHIP noch einen
laufenden `pcscd`. Gelaufen sind:

* `cargo test` (14 Tests, Simulator) mit und ohne Feature `pcsc`, `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings` mit und ohne `pcsc`.
* Das Beispiel `hardware_check` wurde gegen die echte PC/SC-Bibliothek (`libpcsclite.so.1`)
  gebaut und gestartet; ohne Dienst meldete es erwartungsgemäß
  `Unavailable(Service("PC/SC-Dienst läuft nicht"))` und `Ergebnis: NICHT BESTANDEN`.

Nicht verifiziert sind damit das tatsächliche Antwortverhalten der Karten (Signaturformat,
Statusworte, Laufzeiten) und die Leserauswahl mit echten Lesern. Vor dem Produktivbetrieb ist
der obige Gerätetest mit der eingesetzten Karte durchzuführen und sein Ergebnis zu dokumentieren.
