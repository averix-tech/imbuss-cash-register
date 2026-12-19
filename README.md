# Imbuss-bude

Deutschsprachige Offline-Demokasse für einen österreichischen Imbissstand.
Alle Verkäufe sind Testbuchungen. Die App erzeugt keine gültigen Kassenbelege.
Parkbestellungen und Verkäufe liegen lokal in SQLite. Noch nicht geparkte
Entwürfe bleiben bis zum Kassieren im Arbeitsspeicher. Die Steuersätze
des Demokatalogs sind Beispielwerte.

## Installation und Start

Benötigt werden Node.js 22.12+ mit npm, eine aktuelle stabile Rust-Toolchain und die
Systembibliotheken für Tauri 2. Unter Linux gehören dazu ein C/C++-Compiler,
pkg-config, GTK 3 und die Entwicklungspakete für WebKitGTK 4.1.
SQLite wird mitkompiliert.

Einmal mit Netz im Projektverzeichnis ausführen, um Abhängigkeiten für die aktuelle Plattform zu laden.

```sh
npm ci
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
```

Danach startet `npm run desktop` die Entwicklungsfassung mit lokalem Nuxt-Server.
`npm run dev` allein zeigt eine Browservorschau ohne Zugriff auf die Datenbank.

## Offline-Build

```sh
CARGO_NET_OFFLINE=true npm_config_offline=true npm run desktop:build
./src-tauri/target/release/imbuss-bude
```

Die Befehle gelten für Linux. Der Build bettet die statische Oberfläche samt
Schrift und Illustrationen ein. Die fertige App benötigt weder Node.js noch einen
laufenden Server. Sie verwendet die WebView des Systems. Installationspakete
sind in dieser Phase deaktiviert.

## Probelauf

1. Käsekrainer antippen und über den Stift „Extra Käse“ und eine Notiz ergänzen.
   Mit einer Cola ergibt das 8,40 €. Unter „Notiz und Rabatt“ 10 % auswählen.
   Der Rabatt wird als fester Betrag von 0,84 € übernommen. Die Summe ist 7,56 €.
2. Unter „Parken & öffnen“ einen Namen eingeben und die Bestellung parken.
   Eine zweite Bestellung unter einem anderen Namen parken und die App neu starten.
   Beide Bestellungen sind dort wieder abrufbar. Beim Öffnen bleibt die gespeicherte
   Fassung erhalten. „Aktualisieren“ oder „Kassieren“ sichert Änderungen.
   Erst die erfolgreiche Buchung entfernt den Eintrag aus der Parkliste.
3. Erste Bestellung öffnen. „Kassieren“ zeigt die enthaltene USt je Satz.
   Bei „Bar + Karte“ 2,56 € als Kartenanteil eintragen. Im Demomodus den
   erfolgreichen Terminalvorgang simulieren und bestätigen. Bei 10 € gegeben
   beträgt das Rückgeld 5 €. „Zahlung bestätigen“ speichert beide Anteile.
4. Bei der zweiten Bestellung „Bar“ und „Passend“ oder „Karte“ wählen.
   Kartenumsätze und Erstattungen werden extern abgewickelt. Die App speichert
   die bestätigten Beträge und führt keine Terminalaktionen durch.
5. Über „Verlauf“ einen Verkauf stornieren und den Grund angeben.
   Die Gegenbuchung erhält eine eigene Nummer und verweist auf das Original.
   Zahlungsanteile, Umsatz und Steuer werden mit umgekehrtem Vorzeichen erfasst.

Die lokale Datenbank liegt unter Linux standardmäßig in
`~/.local/share/at.imbuss-bude.kasse/demo.sqlite3`. Die erste Öffnung
übernimmt frühere Demo-Barverkäufe mit Barzahlung und ergänzt die USt
anhand des Demokatalogs. Rabattcent werden proportional zum Positionsbrutto
verteilt. Restcent gehen zuerst an die größten Divisionsreste, bei Gleichstand
entscheidet die Positionsreihenfolge. Die Kasse berechnet die enthaltene USt
je Satz aus dem rabattierten Brutto und rundet kaufmännisch auf Cent.

Die folgenden Abfragen zeigen Verkäufe und Positionen in einem SQLite-Client.

```sql
SELECT id, created_at, total_cents, reversal_of_sale_id, reversal_reason FROM sales ORDER BY id DESC;
SELECT sale_id, method, amount_cents, tendered_cents, change_cents FROM payments;
SELECT sale_id, vat_rate, gross_cents, net_cents, vat_cents FROM sale_vat;
SELECT sale_id, name, quantity, unit_price_cents, line_total_cents
FROM sale_lines ORDER BY sale_id DESC, line_index;
```

## Wiederaufnahme eines Verkaufs

Vor der Verkaufsbuchung schreibt die Kasse die Bestellung samt Buchungs-ID
in `checkout.sqlite3`. Diese Datei liegt im selben geschützten Verzeichnis
wie `demo.sqlite3`. Beide Dateien gehören zusammen. Beim Start und nach
einem Speicherfehler gleicht die Kasse den letzten Vorgang mit den
gespeicherten Verkäufen ab.

- Bei „Buchungsstatus ungeklärt“ das Speicherproblem beheben und „Erneut prüfen“ wählen.
- Bei einer offenen Buchung mit „Verkauf fortsetzen“ die unveränderte Buchung abschließen. Keine erneute Zahlung anfordern.
- Bei einem bereits gespeicherten Verkauf die angezeigte Nummer und den Betrag prüfen.
  Mit „Neue Bestellung“ wird die Kasse für den nächsten Verkauf freigegeben.

## Aufbau und Prüfungen

- `app/components/` enthält die Touch-Oberfläche, `app/domain/` die Berechnung in Cent und den gemeinsamen Demokatalog.
- `src-tauri/src/` prüft Artikel und Preise, berechnet Summen erneut und speichert Verkauf und Positionen in einer SQLite-Transaktion. Ein unveränderter Wiederholungsversuch verwendet dieselbe Buchungs-ID.
- `tests/` prüft Rechenregeln und Bedienabläufe. Die Rust-Tests arbeiten mit eigenen temporären Datenbanken. Der [Desktop-Test](tests/desktop/README.md) prüft den vollständigen Verkaufsweg und Prozessabbrüche.

```sh
npm run lint
npm run typecheck
npm test
# Unter Linux nach dem Release-Build
npm run test:desktop
cd src-tauri
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```
