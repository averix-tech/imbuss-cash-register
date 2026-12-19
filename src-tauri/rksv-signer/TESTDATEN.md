# Testdaten (Simulator)

Alle Tests in `tests/signer.rs` nutzen `simulator::simulator(&SimulatorOptions)`. Standardwerte:
PIN `123456` (dokumentierte A-Trust-Standard-PIN), 3 PIN-Versuche, Seriennummer
`0x7684d8f2` (= dezimal `1988417778`, Beispielwert aus dem A-Trust-EXE-Handbuch), Aussteller
`CN=Imbuss RKSV-Simulator CA,O=Imbuss Simulator,C=AT` → ZDA-ID `AT100` (Testkennung des
BMF-Mustercodes), gültig von gestern bis in einem Jahr. Schlüssel: zur Laufzeit zufällig.

Signatureingabe aller Tests: `INPUT` (JWS-Header `eyJhbGciOiJFUzI1NiJ9` + Beispielpayload).

## Erfolg

| Test | Daten | Erwartung |
| --- | --- | --- |
| `success_status_and_identity_for_all_card_generations` | ACOS, CardOS 5.3, ACOS ID | Status `Ready`, ZDA `AT100`, Seriennummer `7684d8f2`/`1988417778`, gültige Signatur |
| `documented_apdu_sequences_and_single_hashing` | CardOS 5.3: `00A4000C023F00`, `00A4000C02DF01`, `002000810826123456FFFFFFFF`, `002A9E9A20<SHA-256(INPUT)>40`; ACOS: `…DF70`, MSE `002241B606840188800144`, VERIFY `00200081083132333435360000`, PUT HASH `002A908120<SHA-256>`, `002A9E9A00`; ACOS ID: VERIFY `0020008A08…` | exakt diese APDUs; Folgesignatur nur VERIFY + SIGN |
| `four_digit_pin_blocks` | PIN `1234` | Format 2 `241234FFFFFFFFFF`, ACOS `3132333400000000` |
| `der_encoded_card_answer_is_normalized_to_r_s` | Karte antwortet DER | 64 Byte R ‖ S, gültig |
| `end_to_end_with_rksv_core` | Start, Verkauf 8,90 €, Ausfall, Sammelbeleg | `rksv-core` akzeptiert Kartensignaturen; bei gezogener Karte Ausfallbeleg statt Ersatzsignatur |

## Ausfall und Fehler

| Test | Daten | Erwartung |
| --- | --- | --- |
| `invalid_signatures_are_detected_never_replaced` | `SimFault::DoubleHash`, `CorruptSignature`, `ForeignKey` | `InvalidSignature`, danach wieder normal |
| `hash_or_arbitrary_bytes_are_rejected_as_input` | 32-Byte-Hash, leer, ohne/mit zu vielen Punkten | `InvalidInput`, keine APDU gesendet |
| `missing_configuration_is_typed` | keine PIN, PIN `12a4` | `NotConfigured`, Seriennummer trotzdem lesbar, kein PIN-Versuch |
| `wrong_cards_are_typed` | fremde ATR `3B6800000073C84013009000`, nicht zugeordneter Aussteller, Seriennummer `ABCDEF` erwartet, Kartentausch auf Seriennummer `1234` | `WrongCard`, keine Signatur |
| `unavailable_unit_is_typed_and_produces_no_signature` | Leser abgesteckt, Karte gezogen, 100 Übertragungsfehler, Statuswort `6982` | `NoReader`, `NoCard`, `Service`, `CardStatus(0x6982)` |
| `wrong_pin_stops_further_attempts` | Karten-PIN `654321`, konfiguriert `123456`; 1 Restversuch | `WrongPin{2}`, keine weitere APDU bis `set_config`; `PinBlocked` |
| `certificate_validity_is_enforced` | gültig 2020–2023 bzw. Uhr auf 0 | `CertificateNotValid` |
| `certificate_file_padding_is_trimmed` | Zertifikat + 300 × `FF` | DER-Länge wird korrekt abgeschnitten |

## Wiederverbindung

`reconnection_after_reset_removal_and_transient_errors`: Kartenreset → genau ein neuer
Verbindungsaufbau und gültige Signatur; ein einzelner Übertragungsfehler wird durch die
Wiederverbindung abgefangen; Karte ziehen → Status `NoCard`, stecken → `Ready` und Signatur;
`reconnect()` explizit. Insgesamt genau 5 Kartensignaturen (keine doppelten).
