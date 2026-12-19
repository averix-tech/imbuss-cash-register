# rksv-core

Eigenständige, rein funktionale Rust-Bibliothek für die österreichische
Registrierkassensicherheitsverordnung (RKSV, Algorithmensuite **R1**) der
Imbuss-Bude-Kasse. Keine Datenbank, keine Geräte, keine eingebauten Schlüssel:
die Kasse übergibt Identität, gespeicherten Kettenzustand und Beträge und
bekommt Signatureingabe, fertigen Beleg und Folgezustand zurück.

Grundlagen: RKSV samt Anlage (Detailspezifikation), BMF „Festlegungen zu
Detailfragen“ V1.2, BMF „Prüfwertberechnung AES-Schlüssel“, BMF-Mustercode
(Referenzausgaben in `tests/fixtures/bmf`) sowie die BMF-Information zum
Steuersatz 4,9 % ab 1. 7. 2026 (Feld *Betrag-Satz-Besonders*).

## Umfang

| Baustein | Umsetzung |
| --- | --- |
| Belegaufbereitung | `_R1-<ZDA>_<Kassen-ID>_<Belegnr>_<Zeit>_<5 Beträge>_<Zähler>_<Zert.-Nr>_<Verkettung>` |
| Belegzeit | Unix-ms → Wiener Ortszeit `JJJJ-MM-TTThh:mm:ss` (eingebettete tzdb, offline) |
| Beträge | `i64`-Cent, `0,00`/`-12,34`; Promille 200 → Normal, 100 → Ermäßigt-1, 130 → Ermäßigt-2, 0 → Null, 190 und 49 → Besonders |
| JWS | Header `{"alg":"ES256"}`, Signatureingabe `Header.Payload` (Base64url), ES256-Rohsignatur r‖s (64 Byte) |
| QR-Code | Payload `_` Base64(Signatur) |
| Verkettung | SHA-256, erste 8 Byte, Base64; Startbeleg über die Kassen-ID |
| Umsatzzähler | AES-256-ICM, IV = SHA-256(Kassen-ID‖Belegnr)[0..16], 5–8 Byte Zweierkomplement |
| Storno / Training | Zähler `U1RP` („STO“, Zähler wird fortgeschrieben) / `VFJB` („TRA“, Zähler unverändert) |
| Ausfall | Signatur = „Sicherheitseinrichtung ausgefallen“ (QR: `U2ljaGVy…bGxlbg==`) |
| AES-Prüfwert | Base64(SHA-256(Base64-Schlüssel)[0..3]) ohne `=` für FinanzOnline |
| DEP | `Belege-Gruppe` → `Signaturzertifikat`, `Zertifizierungsstellen`, `Belege-kompakt`; Gruppenwechsel bei Zertifikatswechsel |
| DEP-Prüfung | Struktur, Formate, Kassen-ID, eindeutige Belegnummern, Zeitfolge, Verkettung, Startbeleg, Zählerentschlüsselung gegen Betragssumme, Ausfall → Sammelbeleg, ES256-Signaturen |

Belegarten (`ReceiptKind`): `Start`, `Sale` (Verkauf, auch negativ), `Cancellation`
(Storno), `Training`, `Zero` (Nullbeleg), `Monthly`, `Annual`, `Collective`
(Sammelbeleg), `Closing` (Schlussbeleg). Monats-, Jahres-, Sammel- und Schlussbeleg
sind im Code Nullbelege; die Art bestimmt die Regeln und bleibt für Ausdruck und
Journal erhalten.

## API

```rust
use rksv_core::*;

let register = RegisterIdentity::new("IMBUSS-1", AesKey::from_base64(&aes_b64)?, 8)?;
let device = SigningDevice::new("AT1", &certificate_serial, verifying_key_from_base64(&cert_b64)?)?;
let mut state: ChainState = load_from_db();           // ChainState::new() vor dem Startbeleg

let amounts = TaxSums::from_rates(&[RateGross { vat_permille: 100, gross_cents: 890 }])?;
let prepared = prepare_receipt(&register, &device, &state, &ReceiptInput {
    receipt_number: "1042",
    unix_millis: now_ms,
    kind: ReceiptKind::Sale,
    amounts,
})?;

// Signatureinheit (Karte, HSM, Cloud) signiert prepared.signing_input() mit ES256.
let outcome = match device_sign(prepared.signing_input().as_bytes()) {
    Ok(raw_r_s) => SignatureOutcome::Signed(raw_r_s),
    Err(_) => SignatureOutcome::DeviceFailure,         // nur Verkauf/Storno/Training
};
let receipt = prepared.complete(&outcome)?;           // prüft die Signatur gegen den Schlüssel
// receipt.jws → DEP, receipt.qr_code → Bon, receipt.next_state → im selben Commit speichern
```

* `prepare_receipt` ist rein: der Zustand ändert sich erst mit dem gespeicherten
  `SignedReceipt::next_state`. Beleg, Zustand und Verkauf müssen in **einer**
  Transaktion gespeichert werden.
* `PreparedReceipt::complete(&self, …)` kann nach einem Fehler erneut aufgerufen
  werden (z. B. erst `Signed`, dann bei abgewiesener Signatur `DeviceFailure`).
* Ungültige, fremde oder falsch lange Signaturen ergeben `InvalidSignature`; es wird
  nie ein Ersatz- oder Demowert eingesetzt.
* Weitere Bausteine: `ParsedReceipt::{from_jws, from_qr, verify}`, `qr_from_jws`,
  `encrypt_turnover`/`decrypt_turnover`, `start_chain_value`/`chain_value_of`,
  `AesKey::{generate, to_base64, check_value}`, `verifying_key_from_der` (SEC1, SPKI
  oder X.509-Zertifikat), `vienna_local_time`/`vienna_unix_millis`,
  `build_dep`/`export_dep_json`, `validate_dep` mit `DepCheckOptions`.
* `ChainState` und `SignedReceipt` sind `serde`-serialisierbar (camelCase).
  `AesKey` ist es bewusst nicht und wird beim Verwerfen genullt.

### Regeln, die die Bibliothek erzwingt

* Vor dem Startbeleg ist nichts zulässig, danach kein zweiter Startbeleg; nach dem
  Schlussbeleg ist die Kette geschlossen.
* Start-, Null-, Monats-, Jahres-, Sammel- und Schlussbeleg haben Betrag 0 und
  müssen signiert sein.
* Belegnummer und Kassen-ID: 1–64 druckbare ASCII-Zeichen ohne `_` und Leerzeichen;
  die Belegnummer darf nicht der vorigen entsprechen. **Eindeutigkeit über die ganze
  Kette stellt die Kasse sicher** (fortlaufender Zähler in der Datenbank).
* Belegzeit darf nicht vor dem vorigen Beleg liegen (Systemuhr prüfen).
* Umsatzzähler muss in die gewählte Länge passen (`TurnoverOverflow`).

## Ausfall der Sicherheitseinrichtung

1. Signatur scheitert → `complete(&SignatureOutcome::DeviceFailure)`. Der Beleg trägt
   „Sicherheitseinrichtung ausgefallen“, Zähler und Kette laufen normal weiter,
   `next_state.outage` hält Beginn, ersten Beleg und Anzahl fest. Die Kasse druckt
   den Hinweis auf dem Bon und verkauft weiter.
2. `state.outage_requires_notice(now)` meldet einen Ausfall über 48 Stunden; dann
   ist Ausfall (und später Wiederinbetriebnahme) über FinanzOnline zu melden.
3. Sobald die Einheit wieder signiert, verlangt `requires_collective_receipt()` einen
   **signierten Sammelbeleg** (`ReceiptKind::Collective`, Betrag 0). Andere signierte
   Belege werden bis dahin mit `CollectiveReceiptRequired` abgewiesen; bereits
   aufbereitete Belege können weiterhin als Ausfallbeleg abgeschlossen werden.
4. Nullbelege (Start, Monat, Jahr, Sammel, Schluss) sind während des Ausfalls nicht
   erstellbar (`SignatureRequired`) und werden nach dem Sammelbeleg nachgeholt.

## Inbetriebnahme (Bezug für den Kassenablauf)

1. `AesKey::generate()` → Base64-Schlüssel und `check_value()` (4 Zeichen) für die
   Registrierung der Kasse in FinanzOnline gemeinsam mit der Kassen-ID notieren.
2. Signatureinheit in FinanzOnline registrieren (ZDA-Kennung und Zertifikat-
   Seriennummer bzw. im geschlossenen System `UID-Schlüssel-ID`).
3. Startbeleg mit `ReceiptKind::Start` erstellen, ausdrucken und mit der BMF-
   Belegcheck-App prüfen; erst nach erfolgreicher Prüfung produktiv kassieren.
4. Monatsbeleg am Monatsende, Jahresbeleg (= Dezember-Monatsbeleg) ausdrucken,
   prüfen und aufbewahren; DEP regelmäßig mit `export_dep_json` sichern und mit
   `validate_dep` prüfen.

## Tests und Prüfungen

```bash
cd src-tauri/rksv-core
cargo test                                  # Referenz- und Regeltests
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

* `tests/bmf_reference.rs` spielt die BMF-Szenarien 1 und 4 (offenes System `AT100`,
  geschlossenes System `AT0`, je ~80 Belege mit Start-, Standard-, Storno-, Trainings-,
  Null- und Ausfallbelegen) über die API nach und vergleicht Signatureingabe, JWS und
  QR-Code byteweise mit den veröffentlichten Referenzausgaben. Die Referenzsignaturen
  werden dabei gegen die veröffentlichten öffentlichen Schlüssel geprüft; das
  Referenz-DEP besteht `validate_dep` inklusive Zählerentschlüsselung, und der eigene
  Export ist mit ihm identisch. Der AES-Prüfwert `omRR` wurde unabhängig (Python
  `hashlib`) berechnet.
* `tests/receipts.rs` erzeugt Schlüssel zur Laufzeit und prüft u. a. alle Belegarten,
  4,9 %/19 % im Feld *Besonders*, negative Beträge, unveränderten Trainingszähler,
  Ausfallketten mit Sammelbeleg, abgewiesene Fremd-/Nullsignaturen, Sommer-/Winterzeit,
  Zählerüberlauf, DEP-Gruppenwechsel und Manipulationserkennung.
