# BMF-Referenzdaten

Unveränderte Auszüge aus `example-output-1.0.0.zip` des BMF-Mustercodes
(<https://github.com/BMF-RKSV-Technik/at-registrierkassen-mustercode>, Release V1.0.0,
Apache License 2.0), Szenarien 1 und 4 jeweils für das offene (`open-*`, ZDA `AT100`)
und das geschlossene System (`closed-*`, ZDA `AT0`):

| Datei | Inhalt |
| --- | --- |
| `scenario.json` | Kassenanweisungen (`TESTSUITE_TEST_SZENARIO_n.json`) |
| `qr-code-rep.json` | erwartete QR-Code-Inhalte |
| `dep-export.json` | erwarteter DEP-Export |
| `cryptographicMaterialContainer.json` | veröffentlichter Test-AES-Schlüssel und **öffentliche** Schlüssel/Zertifikate |

Private Signaturschlüssel sind nicht enthalten. Der AES-Schlüssel ist ein öffentlicher
Testwert des BMF und darf nie produktiv verwendet werden.
