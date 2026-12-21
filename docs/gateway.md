# Zahlungsdienst für Stripe Terminal und SumUp

Der Händler betreibt pro Kasse und exklusiv zugeordnetem Leser eine Instanz mit eigenem Datenverzeichnis und eigenem Kassentoken. Der Dienst verwendet die gemeinsamen Rust-Adapter aus `src-tauri/src/payments/cloud.rs` und benötigt keine Tauri-Laufzeit. Worldline und hobex über [ZVT](local-payments.md) laufen lokal.

## Installation

Aus dem vollständigen Repository mit aktuellem Rust bauen und die Offline-Tests ausführen.

```sh
cargo test --locked --manifest-path payment-gateway/Cargo.toml
cargo build --release --locked --manifest-path payment-gateway/Cargo.toml
```

Die ausführbare Datei `payment-gateway/target/release/imbuss-payment-gateway` auf dem Server unter einem eigenen Dienstkonto ausführen. Bei gesetztem `CARGO_TARGET_DIR` liegt die Datei dort unter `release/`. Das Konto benötigt ein privates, dauerhaftes Verzeichnis für SQLite, beispielsweise `/var/lib/imbuss` mit Modus 0700. Den Prozess mit umask 0077 starten. Umgebungsvariablen über die geschützte Dienstkonfiguration setzen und Geheimnisse weder ins Repository noch in die Kommandozeile schreiben.

| Variable | Wert auf dem Server |
| --- | --- |
| `IMBUSS_PROVIDER` | `stripe` oder `sumup` |
| `IMBUSS_MERCHANT` | Stripe-Konto-ID oder SumUp-Händlercode gemäß Kassenkonfiguration |
| `IMBUSS_TERMINAL` | Feste Leser-ID (`tmr_…` oder `rdr_…`). Für erstmalige Kopplung weglassen |
| `IMBUSS_TEST` | `true` für reine Verbindungstests oder `false` für Betrieb und Kopplung. Getrennte Datenbanken, Zugänge und Token je Modus verwenden |
| `IMBUSS_DB` | Absoluter Pfad, z. B. `/var/lib/imbuss/terminal.sqlite` |
| `IMBUSS_SECRET` | Passender Anbieter-API-Schlüssel, ausschließlich auf dem Server |
| `IMBUSS_TOKEN` | Separater zufälliger Kassenschlüssel mit 64 Hexzeichen, einmalig mit `openssl rand -hex 32` erzeugen |

## Verbindung und Kopplung

Der Dienst hört auf `127.0.0.1:8787`. Einen HTTPS-Reverse-Proxy auf demselben Server betreiben. Nur die Kasse zum Dienst zulassen, Aufbauzeit und Anfragen begrenzen, automatische Wiederholungen und Zwischenspeicherung deaktivieren. Den Authorization-Header durchreichen und keine Header oder Inhalte protokollieren. Beispiel für Caddy mit eigener Domain und gültigem Zertifikat, zusätzlich zum Netzwerkzugriffsschutz.

```caddyfile
zahlungen.example.org {
    @gateway {
        method POST
        path /terminal /pair
    }
    handle @gateway {
        reverse_proxy 127.0.0.1:8787
    }
    handle {
        respond 404
    }
}
```

Auf der Kasse die Basis-URL als `IMBUSS_PAYMENT_GATEWAY=https://zahlungen.example.org` setzen und die Anwendung neu starten. Den Wert von `IMBUSS_TOKEN` im Anmeldeinformationsspeicher unter `Imbuss/<provider>/<merchant>` ablegen. Wer diesen Schlüssel besitzt, kann auf dem zugewiesenen Leser Zahlungen und vollständige Erstattungen veranlassen. Bei Verlust am Server und an der Kasse wechseln.

Für mehrere Händlerzugänge auf derselben Kasse lässt sich pro Anbieter und Händler die Adresse über `IMBUSS_PAYMENT_GATEWAY_<provider>_<merchant>` setzen, beispielsweise `IMBUSS_PAYMENT_GATEWAY_stripe_acct_ABC`. Die Kasse bevorzugt diese Adresse auch bei Erstattungen früherer Verkäufe. Für denselben Händler bleibt eine feste Leserzuordnung erforderlich.

Anbieter, Händlerkennung und Modus müssen identisch sein. Zum Koppeln ohne voreingestellte Leser-ID einmal den Registrierungscode und bei Stripe den Standort in der Kasse eingeben. Der Dienst speichert die Leser-ID im Journal und sperrt weitere Kopplungen. Bei unklarer Antwort vor jedem neuen Versuch die Zuordnung beim Anbieter prüfen. Einen bereits gekoppelten Leser über seine ID konfigurieren. Die Verbindung anschließend in der Kasse prüfen. Für einen Wechsel von Händler, Modus oder Gerät zuerst offene Vorgänge abgleichen und das bisherige Journal für spätere Erstattungen aufbewahren.

## Fehler und Wiederanlauf

- Der Dienst verarbeitet jeweils nur einen Auftrag. Für denselben Leser keine weiteren Kassen oder parallelen Anwendungen zulassen. Ein SumUp-Abbruch kann den aktuell aktiven Leservorgang betreffen.
- Das Journal speichert Schlüssel, Betrag, Anbieterreferenzen und Ergebnisse. Den Datenbestand regelmäßig konsistent sichern. Kein zweites Gateway aus einer Kopie starten. Ein älterer Stand kann den Schutz gegen doppelte Aufträge verlieren.
- Nach Verbindungsabbruch zuerst den Status abfragen. Die Kasse kann eine fehlende Zahlungsreferenz über den ursprünglichen Schlüssel und den Betrag wiederfinden, wenn der Dienst sie bereits gespeichert hat. Ein begonnener Auftrag ohne gespeichertes Ergebnis wird nicht automatisch wiederholt. Bei fehlender Anbieterreferenz den Vorgang direkt beim Anbieter abgleichen.
- Pro bestätigter Zahlung ist ein vollständiger Erstattungsauftrag möglich. Derselbe Erstattungsschlüssel bleibt für Statusabfragen erforderlich. Bei unklarem Ausgang keine neue Zahlung oder Erstattung auslösen, bis das Anbieterjournal geprüft wurde.
