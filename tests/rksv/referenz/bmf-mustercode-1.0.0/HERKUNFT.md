# Herkunft der Referenzdaten (nur Testmaterial)

Quelle: BMF-Mustercode, Release V1.0.0, Datei `example-output-1.0.0.zip`
<https://github.com/BMF-RKSV-Technik/at-registrierkassen-mustercode/releases/download/V1.0.0/example-output-1.0.0.zip>
(Apache License 2.0), SHA-256 des Archivs beim Abruf am 2026-12-19:
`b5d50c0c8258595327c431ebcb6613d98cbf584b945676bdc9376d2cf42d5473`.

Übernommen aus `open system`/`closed system`, `TESTSUITE_TEST_SZENARIO_1` und `_2`:

* `dep-export.json`, `qr-code-rep.json`: unverändert.
* `cryptographicMaterialContainer.json` aufgeteilt in `test-aes-schluessel.txt` (veröffentlichter
  Test-AES-Schlüssel, Feld `base64AESKey`) und `oeffentliche-schluessel.json` (nur
  `certificateOrPublicKeyMap`: öffentliche Schlüssel bzw. Zertifikate). Private Schlüssel sind im
  Archiv nicht enthalten und liegen nirgends im Projekt.

Diese Daten sind öffentliche Testdaten. Sie dürfen nie in einer produktiven Kasse verwendet werden.

Prüfsummen der unveränderten Dateien:

```
0511c00cf2374ed4c9ac2c4ccbed97925e2bea1941fb439bc43f7c59f883321b  geschlossen-szenario-1/dep-export.json
6b360b8f74701dca9527bf82457a69db32ad3075cae232c1cda95c68fe0efe6f  geschlossen-szenario-2/dep-export.json
0476108e3dcd22d72b93d2fba4734bdec3041f98892c458e9cc959156728af60  offen-szenario-1/dep-export.json
f6ee40f9e0a4c5a677d94c515957cc7c2f40ccb93d940c6216c1e8e97f62294e  offen-szenario-2/dep-export.json
480db92dab840221c45f13e41698772ba6dcad916ac0426ee826a89fd8124f91  geschlossen-szenario-1/qr-code-rep.json
b6a42564569b3140f83ce5ccde3f9f24f2ca12ae0b9b2b8a75a27104b49ba396  geschlossen-szenario-2/qr-code-rep.json
c22e2610eb6b7453aa7c2d0a58886bd33e214c59fd66b670d14a61135640f078  offen-szenario-1/qr-code-rep.json
6d7001f60bed79a00b6184f7db44c81f80523f639741350636c6754cf2af6b62  offen-szenario-2/qr-code-rep.json
```
