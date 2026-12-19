# Imbuss-bude

Deutschsprachige Offline-Demokasse für einen österreichischen Imbissstand.
Alle Verkäufe sind Testbuchungen. Die App erzeugt keine gültigen Kassenbelege.
Die aktuelle Bestellung bleibt bis zum Kassieren im Arbeitsspeicher.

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

1. Zweimal Käsekrainer und einmal Ayran antippen. Die Summe beträgt 11,50 €.
2. Die Menge der Käsekrainer mit Minus reduzieren. Die Summe beträgt 7,00 €.
3. Den Ayran mit dem Kreuz entfernen. Die Summe beträgt 4,50 €.
4. „Bar kassieren“ antippen. Nach der Speicherbestätigung ist die Bestellung leer.
5. Die App neu starten. Der Verkauf bleibt in `demo.sqlite3` im lokalen
   App-Datenverzeichnis erhalten. Unter Linux liegt die Datei standardmäßig
   unter `~/.local/share/at.imbuss-bude.kasse/demo.sqlite3`.

Die folgenden Abfragen zeigen Verkäufe und Positionen in einem SQLite-Client.

```sql
SELECT id, created_at, is_demo_bar_sale, total_cents FROM sales ORDER BY id DESC;
SELECT sale_id, name, quantity, unit_price_cents, line_total_cents
FROM sale_lines ORDER BY sale_id DESC, line_index;
```

## Wiederaufnahme eines Barverkaufs

Vor der Verkaufsbuchung schreibt die Kasse die Bestellung samt Buchungs-ID
in `checkout.sqlite3`. Diese Datei liegt im selben geschützten Verzeichnis
wie `demo.sqlite3`. Beide Dateien gehören zusammen. Beim Start und nach
einem Speicherfehler gleicht die Kasse den letzten Vorgang mit den
gespeicherten Verkäufen ab.

- Bei „Buchungsstatus ungeklärt“ das Speicherproblem beheben und „Erneut prüfen“ wählen.
- Bei einer offenen Buchung mit „Verkauf fortsetzen“ dieselbe Bestellung abschließen.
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
