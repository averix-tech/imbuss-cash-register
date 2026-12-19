//! Lokale, offline nutzbare SQLite-Verkaufsablage für die Imbuss-bude.
//!
//! Speichert Demo-Barverkäufe atomar und idempotent. Jede Bestellung trägt eine
//! eindeutige `request_id`; ein erneuter Aufruf mit identischen Daten liefert
//! dasselbe Ergebnis, ein abweichender Aufruf mit derselben `request_id` wird
//! abgelehnt.

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

const SCHEMA_SQL: &str = include_str!("../migrations/0001_init.sql");

const MAX_REQUEST_ID_LEN: usize = 200;
const MAX_LINES_PER_SALE: usize = 500;
const MAX_PRODUCT_ID_LEN: usize = 200;
const MAX_NAME_LEN: usize = 200;
const MAX_QUANTITY: i64 = 1_000_000;
const MAX_UNIT_PRICE_CENTS: i64 = 100_000_000;

/// Position einer Bestellung. Alle Geldbeträge sind ganzzahlige Cent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleLine {
    pub product_id: String,
    pub name: String,
    pub unit_price_cents: i64,
    pub quantity: i64,
}

/// Anfrage zum Speichern eines Demo-Barverkaufs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleRequest {
    pub request_id: String,
    pub lines: Vec<SaleLine>,
}

/// Ergebnis eines gespeicherten Demo-Barverkaufs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleResult {
    pub sale_id: i64,
    pub total_cents: i64,
}

/// Thread-sichere Verkaufsablage auf Basis einer lokalen SQLite-Datei.
pub struct Store {
    conn: Mutex<Connection>,
}

/// SQLite übernimmt den Modus der Hauptdatei für neu angelegte WAL- und SHM-Dateien.
pub fn open_database(path: &Path) -> Result<Connection, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(|_| "Datenbank nicht beschreibbar")?;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "Datenbankrechte konnten nicht gesetzt werden")?;
    }
    let conn = Connection::open(path).map_err(|_| "Datenbank konnte nicht geöffnet werden")?;
    if conn
        .is_readonly(rusqlite::MAIN_DB)
        .map_err(|_| "Schreibzugriff konnte nicht geprüft werden")?
    {
        return Err("Datenbank nicht beschreibbar".into());
    }
    Ok(conn)
}

impl Store {
    /// Öffnet (oder erstellt) die Datenbank unter `path` und legt das Schema an.
    pub fn open(path: &Path) -> Result<Store, String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "Datenverzeichnis {} konnte nicht angelegt werden: {e}",
                        parent.display()
                    )
                })?;
            }
        }

        let conn = open_database(path)?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))
            .map_err(|e| format!("busy_timeout konnte nicht gesetzt werden: {e}"))?;

        // SQLite synchronisiert den WAL bei jedem Commit.
        let _journal_mode: String = conn
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(|e| format!("journal_mode konnte nicht gesetzt werden: {e}"))?;
        conn.pragma_update(None, "synchronous", "FULL")
            .map_err(|e| format!("synchronous konnte nicht gesetzt werden: {e}"))?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| format!("foreign_keys konnten nicht aktiviert werden: {e}"))?;

        conn.execute_batch(SCHEMA_SQL)
            .map_err(|e| format!("Datenbankschema konnte nicht angelegt werden: {e}"))?;

        Ok(Store {
            conn: Mutex::new(conn),
        })
    }

    pub fn status(&self, request: &SaleRequest) -> Result<Option<SaleResult>, String> {
        let validated = validate_request(request)?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        Self::lookup(&conn, &validated)
    }

    fn lookup(
        conn: &Connection,
        validated: &ValidatedRequest<'_>,
    ) -> Result<Option<SaleResult>, String> {
        // Duplikatschutz: bestehende Bestellung mit derselben request_id prüfen.
        let existing: Option<(i64, i64)> = conn
            .query_row(
                "SELECT id, total_cents FROM sales WHERE request_id = ?1",
                params![validated.request_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("Bestellung konnte nicht geprüft werden: {e}"))?;

        if let Some((sale_id, total_cents)) = existing {
            let mut stmt = conn
                .prepare(
                    "SELECT product_id, name, unit_price_cents, quantity \
                     FROM sale_lines WHERE sale_id = ?1 ORDER BY line_index ASC",
                )
                .map_err(|e| format!("Positionen konnten nicht gelesen werden: {e}"))?;

            let stored_lines = stmt
                .query_map(params![sale_id], |row| {
                    Ok(SaleLine {
                        product_id: row.get(0)?,
                        name: row.get(1)?,
                        unit_price_cents: row.get(2)?,
                        quantity: row.get(3)?,
                    })
                })
                .map_err(|e| format!("Positionen konnten nicht gelesen werden: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Positionen konnten nicht gelesen werden: {e}"))?;
            drop(stmt);

            if stored_lines == validated.lines && total_cents == validated.total_cents {
                return Ok(Some(SaleResult {
                    sale_id,
                    total_cents,
                }));
            }
            return Err("Diese Buchungs-ID gehört zu einer anderen Bestellung.".into());
        }
        Ok(None)
    }

    /// Speichert einen Demo-Barverkauf atomar und idempotent.
    ///
    /// Die Summe wird serverseitig aus den Positionen berechnet. Eine bereits
    /// gespeicherte `request_id` liefert bei identischen Daten das ursprüngliche
    /// Ergebnis; bei abweichenden Daten wird ein Fehler zurückgegeben.
    pub fn save_demo_sale(&self, request: SaleRequest) -> Result<SaleResult, String> {
        let validated = validate_request(&request)?;

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt".to_string())?;

        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Transaktion konnte nicht gestartet werden: {e}"))?;

        if let Some(result) = Self::lookup(&tx, &validated)? {
            return Ok(result);
        }

        tx.execute(
            "INSERT INTO sales (request_id, created_at, is_demo_bar_sale, total_cents) \
             VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 1, ?2)",
            params![validated.request_id, validated.total_cents],
        )
        .map_err(|e| format!("Bestellung konnte nicht gespeichert werden: {e}"))?;

        let sale_id = tx.last_insert_rowid();

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_lines \
                     (sale_id, line_index, product_id, name, unit_price_cents, quantity, line_total_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(|e| format!("Positionen konnten nicht vorbereitet werden: {e}"))?;

            for (index, line) in validated.lines.iter().enumerate() {
                let line_total_cents = line
                    .unit_price_cents
                    .checked_mul(line.quantity)
                    .ok_or_else(|| "Positionssumme läuft über".to_string())?;
                stmt.execute(params![
                    sale_id,
                    index as i64,
                    line.product_id,
                    line.name,
                    line.unit_price_cents,
                    line.quantity,
                    line_total_cents
                ])
                .map_err(|e| format!("Position konnte nicht gespeichert werden: {e}"))?;
            }
        }

        tx.commit()
            .map_err(|e| format!("Transaktion konnte nicht abgeschlossen werden: {e}"))?;

        Ok(SaleResult {
            sale_id,
            total_cents: validated.total_cents,
        })
    }
}

struct ValidatedRequest<'a> {
    request_id: &'a str,
    lines: Vec<SaleLine>,
    total_cents: i64,
}

fn validate_request(request: &SaleRequest) -> Result<ValidatedRequest<'_>, String> {
    let request_id = request.request_id.trim();
    if request_id.is_empty() {
        return Err("requestId darf nicht leer sein".to_string());
    }
    if request_id.len() > MAX_REQUEST_ID_LEN {
        return Err(format!(
            "requestId darf höchstens {MAX_REQUEST_ID_LEN} Zeichen lang sein"
        ));
    }
    if request_id.chars().any(char::is_control) {
        return Err("Ungültige Buchungs-ID.".into());
    }
    if request_id != request.request_id {
        return Err(
            "requestId darf keine führenden oder nachgestellten Leerzeichen enthalten".to_string(),
        );
    }

    if request.lines.is_empty() {
        return Err("Bestellung enthält keine Positionen".to_string());
    }
    if request.lines.len() > MAX_LINES_PER_SALE {
        return Err(format!(
            "Bestellung darf höchstens {MAX_LINES_PER_SALE} Positionen enthalten"
        ));
    }

    let mut total_cents: i64 = 0;
    let mut lines = Vec::with_capacity(request.lines.len());

    for (index, line) in request.lines.iter().enumerate() {
        let position = index + 1;

        if line.product_id.trim().is_empty() {
            return Err(format!(
                "Position {position}: productId darf nicht leer sein"
            ));
        }
        if line.product_id.trim() != line.product_id || line.product_id.len() > MAX_PRODUCT_ID_LEN {
            return Err(format!("Position {position}: productId ist ungültig"));
        }
        if line.name.trim().is_empty() {
            return Err(format!("Position {position}: Name darf nicht leer sein"));
        }
        if line.name.trim() != line.name || line.name.len() > MAX_NAME_LEN {
            return Err(format!("Position {position}: Name ist ungültig"));
        }
        if line.unit_price_cents <= 0 || line.unit_price_cents > MAX_UNIT_PRICE_CENTS {
            return Err(format!(
                "Position {position}: unitPriceCents muss zwischen 1 und {MAX_UNIT_PRICE_CENTS} liegen"
            ));
        }
        if line.quantity <= 0 || line.quantity > MAX_QUANTITY {
            return Err(format!(
                "Position {position}: quantity muss zwischen 1 und {MAX_QUANTITY} liegen"
            ));
        }

        let line_total_cents = line
            .unit_price_cents
            .checked_mul(line.quantity)
            .ok_or_else(|| format!("Position {position}: Summe läuft über"))?;
        total_cents = total_cents
            .checked_add(line_total_cents)
            .ok_or_else(|| "Gesamtsumme läuft über".to_string())?;

        lines.push(SaleLine {
            product_id: line.product_id.clone(),
            name: line.name.clone(),
            unit_price_cents: line.unit_price_cents,
            quantity: line.quantity,
        });
    }

    Ok(ValidatedRequest {
        request_id,
        lines,
        total_cents,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDb {
        path: PathBuf,
    }

    impl TempDb {
        fn new(name: &str) -> TempDb {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let id = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "imbuss-store-test-{}-{}-{}-{}.sqlite3",
                std::process::id(),
                name,
                nanos,
                id
            ));
            let _ = fs::remove_file(&path);
            let _ = fs::remove_file(path.with_extension("sqlite3-wal"));
            let _ = fs::remove_file(path.with_extension("sqlite3-shm"));
            TempDb { path }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
            let _ = fs::remove_file(self.path.with_extension("sqlite3-wal"));
            let _ = fs::remove_file(self.path.with_extension("sqlite3-shm"));
        }
    }

    fn line(product_id: &str, name: &str, unit_price_cents: i64, quantity: i64) -> SaleLine {
        SaleLine {
            product_id: product_id.to_string(),
            name: name.to_string(),
            unit_price_cents,
            quantity,
        }
    }

    fn request(request_id: &str, lines: Vec<SaleLine>) -> SaleRequest {
        SaleRequest {
            request_id: request_id.to_string(),
            lines,
        }
    }

    fn sample_request(request_id: &str) -> SaleRequest {
        request(
            request_id,
            vec![
                line("kaesekrainer", "Käsekrainer", 450, 2),
                line("radler", "Radler 0,5l", 380, 1),
            ],
        )
    }

    #[test]
    fn store_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Store>();
    }

    #[test]
    fn dto_serializes_in_camel_case() {
        let req = sample_request("req-json");
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("\"requestId\":\"req-json\""));
        assert!(json.contains("\"unitPriceCents\":450"));
        assert!(json.contains("\"productId\":\"kaesekrainer\""));

        let parsed: SaleRequest = serde_json::from_str(
            r#"{"requestId":"req-parse","lines":[{"productId":"p1","name":"Test","unitPriceCents":100,"quantity":3}]}"#,
        )
        .unwrap();
        assert_eq!(parsed.request_id, "req-parse");
        assert_eq!(parsed.lines[0].unit_price_cents, 100);
        assert_eq!(parsed.lines[0].quantity, 3);

        let result = SaleResult {
            sale_id: 7,
            total_cents: 300,
        };
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"saleId":7,"totalCents":300}"#
        );
    }

    #[test]
    fn saves_sale_with_server_side_total() {
        let db = TempDb::new("total");
        let store = Store::open(&db.path).unwrap();

        let result = store.save_demo_sale(sample_request("req-1")).unwrap();
        assert_eq!(result.sale_id, 1);
        assert_eq!(result.total_cents, 450 * 2 + 380);

        let conn = Connection::open(&db.path).unwrap();
        let (total, is_demo, created_at, lines): (i64, i64, String, i64) = conn
            .query_row(
                "SELECT total_cents, is_demo_bar_sale, created_at, \
                 (SELECT COUNT(*) FROM sale_lines WHERE sale_id = sales.id) FROM sales WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(total, 1280);
        assert_eq!(is_demo, 1);
        assert!(!created_at.is_empty());
        assert_eq!(lines, 2);

        let line_sum: i64 = conn
            .query_row(
                "SELECT SUM(line_total_cents) FROM sale_lines WHERE sale_id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(line_sum, 1280);
    }

    #[test]
    fn rejects_empty_and_invalid_requests() {
        let db = TempDb::new("invalid");
        let store = Store::open(&db.path).unwrap();

        assert!(store
            .save_demo_sale(request("", vec![line("p", "Test", 100, 1)]))
            .is_err());
        assert!(store
            .save_demo_sale(request("   ", vec![line("p", "Test", 100, 1)]))
            .is_err());
        assert!(store.save_demo_sale(request("req", vec![])).is_err());
        assert!(store
            .save_demo_sale(request("req", vec![line("", "Test", 100, 1)]))
            .is_err());
        assert!(store
            .save_demo_sale(request("req", vec![line("p", "  ", 100, 1)]))
            .is_err());
        assert!(store
            .save_demo_sale(request("req", vec![line("p", "Test", 0, 1)]))
            .is_err());
        assert!(store
            .save_demo_sale(request("req", vec![line("p", "Test", -100, 1)]))
            .is_err());
        assert!(store
            .save_demo_sale(request("req", vec![line("p", "Test", 100, 0)]))
            .is_err());
        assert!(store
            .save_demo_sale(request("req", vec![line("p", "Test", 100, -2)]))
            .is_err());

        // Überlauf der Positions- und Gesamtsumme.
        assert!(store
            .save_demo_sale(request(
                "overflow-line",
                vec![line("p", "Teuer", i64::MAX / 2, 3)]
            ))
            .is_err());
        assert!(store
            .save_demo_sale(request(
                "overflow-total",
                vec![
                    line("a", "A", i64::MAX / 2, 1),
                    line("b", "B", i64::MAX / 2, 1),
                ]
            ))
            .is_err());

        // Zu lange oder mit Leerzeichen umgebene Kennungen.
        assert!(store
            .save_demo_sale(request(
                &"x".repeat(MAX_REQUEST_ID_LEN + 1),
                vec![line("p", "Test", 100, 1)]
            ))
            .is_err());
        assert!(store
            .save_demo_sale(request(" req ", vec![line("p", "Test", 100, 1)]))
            .is_err());

        // Nichts davon darf gespeichert worden sein.
        let conn = Connection::open(&db.path).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn duplicate_request_is_idempotent_and_conflicts_are_rejected() {
        let db = TempDb::new("duplicate");
        let store = Store::open(&db.path).unwrap();

        let first = store.save_demo_sale(sample_request("req-dup")).unwrap();
        let second = store.save_demo_sale(sample_request("req-dup")).unwrap();
        assert_eq!(first, second);

        // Abweichende Positionen mit identischer request_id.
        let other_lines = request("req-dup", vec![line("kaesekrainer", "Käsekrainer", 450, 1)]);
        let error = store.save_demo_sale(other_lines).unwrap_err();
        assert!(!error.contains("req-dup"));
        let malicious = sample_request("id\ngefälschter Eintrag");
        let error = store.save_demo_sale(malicious).unwrap_err();
        assert!(!error.contains("gefälschter"));

        // Abweichende Menge mit gleicher Summe? (Preis/Menge geändert)
        let other_qty = request(
            "req-dup",
            vec![
                line("kaesekrainer", "Käsekrainer", 900, 1),
                line("radler", "Radler 0,5l", 380, 1),
            ],
        );
        assert!(store.save_demo_sale(other_qty).is_err());

        // Abweichender Name.
        let other_name = request(
            "req-dup",
            vec![
                line("kaesekrainer", "Käsekrainer Spezial", 450, 2),
                line("radler", "Radler 0,5l", 380, 1),
            ],
        );
        assert!(store.save_demo_sale(other_name).is_err());

        // Nur ein Verkauf und zwei Positionen wurden gespeichert.
        let conn = Connection::open(&db.path).unwrap();
        let sales: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        let lines: i64 = conn
            .query_row("SELECT COUNT(*) FROM sale_lines", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sales, 1);
        assert_eq!(lines, 2);
    }

    #[test]
    fn failed_save_is_atomic_and_can_be_retried() {
        let db = TempDb::new("atomic");
        let store = Store::open(&db.path).unwrap();

        let first = store.save_demo_sale(sample_request("req-first")).unwrap();
        assert_eq!(first.sale_id, 1);

        // Fehler beim Schreiben der Positionen erzwingen.
        {
            let conn = Connection::open(&db.path).unwrap();
            conn.execute_batch(
                "CREATE TRIGGER fail_sale_lines BEFORE INSERT ON sale_lines \
                 BEGIN SELECT RAISE(ABORT, 'simulierter Schreibfehler'); END;",
            )
            .unwrap();
        }

        let failed = store.save_demo_sale(sample_request("req-atomic"));
        assert!(failed.is_err());

        // Der Verkaufskopf darf nicht ohne Positionen zurückbleiben.
        {
            let conn = Connection::open(&db.path).unwrap();
            let sales: i64 = conn
                .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
                .unwrap();
            let lines: i64 = conn
                .query_row("SELECT COUNT(*) FROM sale_lines", [], |r| r.get(0))
                .unwrap();
            assert_eq!(sales, 1);
            assert_eq!(lines, 2);

            conn.execute_batch("DROP TRIGGER fail_sale_lines;").unwrap();
        }

        // Nach Behebung des Fehlers gelingt derselbe Request ohne Duplikat.
        let retried = store.save_demo_sale(sample_request("req-atomic")).unwrap();
        assert_eq!(retried.sale_id, 2);
        assert_eq!(retried.total_cents, 1280);

        let again = store.save_demo_sale(sample_request("req-atomic")).unwrap();
        assert_eq!(again, retried);

        let conn = Connection::open(&db.path).unwrap();
        let sales: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sales, 2);
    }

    #[test]
    fn sales_survive_close_and_reopen() {
        let db = TempDb::new("reopen");

        let saved_first = {
            let store = Store::open(&db.path).unwrap();
            let first = store
                .save_demo_sale(sample_request("req-persist-1"))
                .unwrap();
            let second = store
                .save_demo_sale(request(
                    "req-persist-2",
                    vec![line("leberkaese", "Leberkässemmel", 420, 3)],
                ))
                .unwrap();
            assert_eq!(first.sale_id, 1);
            assert_eq!(second.sale_id, 2);
            assert_eq!(second.total_cents, 1260);
            first
        };

        let store = Store::open(&db.path).unwrap();
        // Idempotentes Wiederholen nach Neustart.
        let replay = store
            .save_demo_sale(sample_request("req-persist-1"))
            .unwrap();
        assert_eq!(replay, saved_first);

        // Abweichende Daten auch nach Neustart abgelehnt.
        assert!(store
            .save_demo_sale(request(
                "req-persist-2",
                vec![line("leberkaese", "Leberkässemmel", 420, 4)]
            ))
            .is_err());

        let conn = Connection::open(&db.path).unwrap();
        let total: i64 = conn
            .query_row("SELECT SUM(total_cents) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total, 1280 + 1260);
        let line_total: i64 = conn
            .query_row("SELECT SUM(line_total_cents) FROM sale_lines", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(line_total, 1280 + 1260);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn open_creates_missing_parent_directories() {
        let db = TempDb::new("nested");
        let nested_dir = db.path.with_extension("dir").join("sub");
        let nested_path = nested_dir.join("kasse.sqlite3");

        let store = Store::open(&nested_path).unwrap();
        let result = store.save_demo_sale(sample_request("req-nested")).unwrap();
        assert_eq!(result.total_cents, 1280);

        let _ = fs::remove_dir_all(db.path.with_extension("dir"));
    }
}
