//! Lokale, offline nutzbare SQLite-Verkaufsablage für die Imbuss-bude.
//!
//! Speichert Verkäufe, Zahlungen, USt-Aufschlüsselung, Parkbestellungen und
//! Stornierungen atomar. Jede Buchung trägt eine eindeutige `request_id`; ein
//! erneuter Aufruf mit identischen vollständigen Daten liefert dasselbe
//! Ergebnis, ein abweichender Aufruf mit derselben `request_id` wird abgelehnt.

use crate::catalog;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

const MIGRATION_0001: &str = include_str!("../migrations/0001_init.sql");
const MIGRATION_0002: &str = include_str!("../migrations/0002_orders_payments.sql");

const MAX_REQUEST_ID_LEN: usize = 200;
const MAX_ID_LEN: usize = 200;
const MAX_LINES_PER_SALE: usize = 500;
const MAX_PRODUCT_ID_LEN: usize = 200;
const MAX_NAME_LEN: usize = 200;
const MAX_PARKED_NAME_LEN: usize = 100;
const MAX_NOTE_LEN: usize = 500;
const MAX_LINE_NOTE_LEN: usize = 500;
const MAX_REASON_LEN: usize = 500;
const MAX_QUANTITY: i64 = 1_000_000;
const MAX_UNIT_PRICE_CENTS: i64 = 100_000_000;
const MAX_EXTRAS_PER_LINE: usize = 50;
// Entspricht der größten sicheren JavaScript-Ganzzahl (Cent-Beträge).
const MAX_TOTAL_CENTS: i64 = 9_007_199_254_740_991;

/// Zahlungsart. Externe Kartenterminals werden nur als bestätigte Zahlung erfasst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaymentMethod {
    Cash,
    Card,
}

impl PaymentMethod {
    fn as_str(self) -> &'static str {
        match self {
            PaymentMethod::Cash => "cash",
            PaymentMethod::Card => "card",
        }
    }

    fn from_db(value: &str) -> Result<Self, String> {
        match value {
            "cash" => Ok(PaymentMethod::Cash),
            "card" => Ok(PaymentMethod::Card),
            _ => Err("Gespeicherte Zahlungsart ist ungültig.".into()),
        }
    }
}

/// Zusatzposition eines Artikels, z. B. Käse oder Sauce.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineExtra {
    pub id: String,
    pub name: String,
    pub price_cents: i64,
}

/// Position einer Bestellung. Alle Geldbeträge sind ganzzahlige Cent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleLine {
    pub product_id: String,
    pub name: String,
    pub unit_price_cents: i64,
    pub quantity: i64,
    #[serde(default)]
    pub line_id: String,
    #[serde(default)]
    pub extras: Vec<LineExtra>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub vat_rate: i64,
}

/// Gemeinsamer Bestellentwurf für Parken und Kassieren.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderDraft {
    #[serde(default)]
    pub lines: Vec<SaleLine>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub discount_cents: i64,
}

/// Dauerhaft geparkte, benannte Bestellung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParkedOrder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub lines: Vec<SaleLine>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub discount_cents: i64,
}

/// Zahlungsanteil einer Anfrage. Bar: gegeben mindestens Anteil. Karte: nur bestätigt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub method: PaymentMethod,
    pub amount_cents: i64,
    pub tendered_cents: i64,
    pub confirmed: bool,
}

/// Anfrage zum Speichern eines Verkaufs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleRequest {
    pub request_id: String,
    #[serde(default)]
    pub lines: Vec<SaleLine>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub discount_cents: i64,
    #[serde(default)]
    pub payments: Vec<Payment>,
    #[serde(default)]
    pub parked_order_id: Option<String>,
}

/// Ergebnis eines gespeicherten Verkaufs oder Stornos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleResult {
    pub request_id: String,
    pub sale_id: i64,
    pub total_cents: i64,
    pub change_cents: i64,
}

/// Anfrage für eine einmalige Stornogegenbuchung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReverseSaleRequest {
    pub request_id: String,
    pub sale_id: i64,
    pub reason: String,
}

/// Aufschlüsselung der enthaltenen Umsatzsteuer je Steuersatz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatBreakdown {
    pub vat_rate: i64,
    pub gross_cents: i64,
    pub net_cents: i64,
    pub vat_cents: i64,
}

/// Gespeicherte Position inklusive Preis-, Rabatt- und Bruttobetrag nach Rabatt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleLineRecord {
    pub line_id: String,
    pub product_id: String,
    pub name: String,
    pub unit_price_cents: i64,
    pub quantity: i64,
    pub extras: Vec<LineExtra>,
    pub note: String,
    pub vat_rate: i64,
    pub gross_cents: i64,
    pub discount_cents: i64,
    pub discounted_gross_cents: i64,
}

/// Gespeicherter Zahlungsanteil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentRecord {
    pub method: PaymentMethod,
    pub amount_cents: i64,
    pub tendered_cents: i64,
    pub confirmed: bool,
    pub change_cents: i64,
}

/// Vollständiger Verkaufsdatensatz für die Oberfläche.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleRecord {
    pub sale_id: i64,
    pub request_id: String,
    pub created_at: String,
    pub is_demo_bar_sale: bool,
    pub note: String,
    pub discount_cents: i64,
    pub total_cents: i64,
    pub change_cents: i64,
    pub parked_order_id: Option<String>,
    pub is_reversal: bool,
    pub reversal_of_sale_id: Option<i64>,
    pub reversal_reason: Option<String>,
    pub is_reversed: bool,
    pub reversed_by_sale_id: Option<i64>,
    pub lines: Vec<SaleLineRecord>,
    pub payments: Vec<PaymentRecord>,
    pub vat_breakdown: Vec<VatBreakdown>,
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
    /// Öffnet (oder erstellt) die Datenbank unter `path` und migriert das Schema.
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

        let mut conn = open_database(path)?;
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

        conn.execute_batch(MIGRATION_0001)
            .map_err(|e| format!("Datenbankschema konnte nicht angelegt werden: {e}"))?;
        migrate_database(&mut conn)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| format!("foreign_keys konnten nicht aktiviert werden: {e}"))?;
        let violation: Option<String> = conn
            .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
            .optional()
            .map_err(|e| format!("Fremdschlüsselprüfung fehlgeschlagen: {e}"))?;
        if violation.is_some() {
            return Err("Gespeicherte Daten verletzen die Datenbankintegrität.".into());
        }

        Ok(Store {
            conn: Mutex::new(conn),
        })
    }

    pub fn reversal_id(&self, sale_id: i64) -> Result<Option<i64>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        conn.query_row(
            "SELECT id FROM sales WHERE reversal_of_sale_id = ?1",
            [sale_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("Storno konnte nicht geprüft werden: {e}"))
    }

    pub fn status(&self, request: &SaleRequest) -> Result<Option<SaleResult>, String> {
        let validated = validate_sale(request)?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        if let Some(result) = Self::lookup(&conn, &validated)? {
            return Ok(Some(result));
        }
        Self::check_parked_available(&conn, &validated)?;
        Ok(None)
    }

    fn lookup(conn: &Connection, validated: &ValidatedSale) -> Result<Option<SaleResult>, String> {
        let existing: Option<SaleHeader> = conn
            .query_row(
                "SELECT id, request_id, created_at, is_demo_bar_sale, total_cents, note, \
                 discount_cents, change_cents, parked_order_id, is_reversal, \
                 reversal_of_sale_id, reversal_reason \
                 FROM sales WHERE request_id = ?1",
                params![validated.request_id],
                SaleHeader::from_row,
            )
            .optional()
            .map_err(|e| format!("Bestellung konnte nicht geprüft werden: {e}"))?;

        let Some(stored) = existing else {
            return Ok(None);
        };
        if stored.is_reversal {
            return Err("Diese Buchungs-ID gehört zu einem anderen Vorgang.".into());
        }

        let stored_lines = load_sale_lines(conn, stored.id)?;
        let stored_payments = load_sale_payments(conn, stored.id)?;
        let lines_match = stored_lines.len() == validated.order.lines.len()
            && stored_lines
                .iter()
                .zip(&validated.order.lines)
                .all(|(stored, current)| stored.line == current.line);
        let payments_match = stored_payments.len() == validated.payments.len()
            && stored_payments
                .iter()
                .zip(&validated.payments)
                .all(|(stored, current)| {
                    stored.method == current.method
                        && stored.amount_cents == current.amount_cents
                        && stored.tendered_cents == current.tendered_cents
                        && stored.confirmed == current.confirmed
                });

        if lines_match
            && payments_match
            && stored.note == validated.order.note
            && stored.discount_cents == validated.order.discount_cents
            && stored.parked_order_id == validated.parked_order_id
            && stored.total_cents == validated.order.total_cents
            && stored.change_cents == validated.change_cents
        {
            return Ok(Some(SaleResult {
                request_id: stored.request_id,
                sale_id: stored.id,
                total_cents: stored.total_cents,
                change_cents: stored.change_cents,
            }));
        }
        Err("Diese Buchungs-ID gehört zu einer anderen Bestellung.".into())
    }

    fn check_parked_available(conn: &Connection, validated: &ValidatedSale) -> Result<(), String> {
        let Some(parked_id) = &validated.parked_order_id else {
            return Ok(());
        };
        let already_sold: Option<i64> = conn
            .query_row(
                "SELECT id FROM sales WHERE parked_order_id = ?1",
                params![parked_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Parkbestellung konnte nicht geprüft werden: {e}"))?;
        if already_sold.is_some() {
            return Err("Diese Parkbestellung wurde bereits abgerechnet.".into());
        }
        let Some(parked) = load_parked_order(conn, parked_id)? else {
            return Err("Die Parkbestellung wurde nicht gefunden.".into());
        };
        let lines_match = parked.lines.len() == validated.order.lines.len()
            && parked
                .lines
                .iter()
                .zip(&validated.order.lines)
                .all(|(stored, current)| stored == &current.line);
        if !lines_match
            || parked.note != validated.order.note
            || parked.discount_cents != validated.order.discount_cents
        {
            return Err("Die Parkbestellung stimmt nicht mit der Bestellung überein.".into());
        }
        Ok(())
    }

    /// Speichert einen Verkauf atomar und idempotent.
    ///
    /// Summe, Rabatt, USt und Wechselgeld werden serverseitig aus den
    /// Positionen und Zahlungsanteilen berechnet. Eine bereits gespeicherte
    /// `request_id` liefert bei identischer vollständiger Anfrage das
    /// ursprüngliche Ergebnis; bei Abweichungen wird ein Fehler zurückgegeben.
    pub fn save_demo_sale(&self, request: SaleRequest) -> Result<SaleResult, String> {
        let validated = validate_sale(&request)?;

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
        Self::check_parked_available(&tx, &validated)?;

        tx.execute(
            "INSERT INTO sales \
             (request_id, created_at, is_demo_bar_sale, total_cents, note, discount_cents, \
              change_cents, parked_order_id, is_reversal, reversal_of_sale_id, reversal_reason) \
             VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?7, ?2, ?3, ?4, ?5, ?6, 0, NULL, NULL)",
            params![
                validated.request_id,
                validated.order.total_cents,
                validated.order.note,
                validated.order.discount_cents,
                validated.change_cents,
                validated.parked_order_id.as_deref(),
                validated.payments.iter().all(|payment| payment.method == PaymentMethod::Cash),
            ],
        )
        .map_err(|e| format!("Bestellung konnte nicht gespeichert werden: {e}"))?;

        let sale_id = tx.last_insert_rowid();

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_lines \
                     (sale_id, line_index, line_id, product_id, name, unit_price_cents, quantity, \
                      extras_json, note, vat_rate, line_total_cents, discount_cents, discounted_gross_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                )
                .map_err(|e| format!("Positionen konnten nicht vorbereitet werden: {e}"))?;

            for (index, line) in validated.order.lines.iter().enumerate() {
                let extras_json = serde_json::to_string(&line.line.extras)
                    .map_err(|_| "Extras konnten nicht gespeichert werden.".to_string())?;
                stmt.execute(params![
                    sale_id,
                    index as i64,
                    line.line.line_id,
                    line.line.product_id,
                    line.line.name,
                    line.line.unit_price_cents,
                    line.line.quantity,
                    extras_json,
                    line.line.note,
                    line.line.vat_rate,
                    line.gross_cents,
                    line.discount_cents,
                    line.discounted_gross_cents,
                ])
                .map_err(|e| format!("Position konnte nicht gespeichert werden: {e}"))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO payments \
                     (sale_id, payment_index, method, amount_cents, tendered_cents, confirmed, change_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(|e| format!("Zahlungen konnten nicht vorbereitet werden: {e}"))?;

            for (index, payment) in validated.payments.iter().enumerate() {
                let change_cents = match payment.method {
                    PaymentMethod::Cash => payment.tendered_cents - payment.amount_cents,
                    PaymentMethod::Card => 0,
                };
                stmt.execute(params![
                    sale_id,
                    index as i64,
                    payment.method.as_str(),
                    payment.amount_cents,
                    payment.tendered_cents,
                    if payment.confirmed { 1 } else { 0 },
                    change_cents,
                ])
                .map_err(|e| format!("Zahlung konnte nicht gespeichert werden: {e}"))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_vat (sale_id, vat_rate, gross_cents, net_cents, vat_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(|e| format!("USt-Aufschlüsselung konnte nicht vorbereitet werden: {e}"))?;
            for vat in &validated.order.vat_breakdown {
                stmt.execute(params![
                    sale_id,
                    vat.vat_rate,
                    vat.gross_cents,
                    vat.net_cents,
                    vat.vat_cents
                ])
                .map_err(|e| format!("USt-Aufschlüsselung konnte nicht gespeichert werden: {e}"))?;
            }
        }

        if let Some(parked_id) = &validated.parked_order_id {
            tx.execute(
                "DELETE FROM parked_order_lines WHERE parked_id = ?1",
                params![parked_id],
            )
            .map_err(|e| format!("Parkbestellung konnte nicht entfernt werden: {e}"))?;
            let removed = tx
                .execute(
                    "DELETE FROM parked_orders WHERE id = ?1",
                    params![parked_id],
                )
                .map_err(|e| format!("Parkbestellung konnte nicht entfernt werden: {e}"))?;
            if removed != 1 {
                return Err("Parkbestellung konnte nicht entfernt werden.".into());
            }
        }

        tx.commit()
            .map_err(|e| format!("Transaktion konnte nicht abgeschlossen werden: {e}"))?;

        Ok(SaleResult {
            request_id: validated.request_id,
            sale_id,
            total_cents: validated.order.total_cents,
            change_cents: validated.change_cents,
        })
    }

    /// Speichert oder aktualisiert eine benannte Parkbestellung.
    pub fn park_order(&self, order: &ParkedOrder) -> Result<ParkedOrder, String> {
        validate_parked_order(order)?;
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Transaktion konnte nicht gestartet werden: {e}"))?;

        let sold: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sales WHERE parked_order_id = ?1)",
                [&order.id],
                |row| row.get(0),
            )
            .map_err(|e| format!("Parkbestellung konnte nicht geprüft werden: {e}"))?;
        if sold {
            return Err("Diese Parkbestellung wurde bereits abgerechnet.".into());
        }
        tx.execute(
            "INSERT INTO parked_orders \
             (id, name, note, discount_cents, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), \
                     strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) \
             ON CONFLICT(id) DO UPDATE SET \
                 name = excluded.name, \
                 note = excluded.note, \
                 discount_cents = excluded.discount_cents, \
                 updated_at = excluded.updated_at",
            params![order.id, order.name, order.note, order.discount_cents],
        )
        .map_err(|e| format!("Parkbestellung konnte nicht gespeichert werden: {e}"))?;
        tx.execute(
            "DELETE FROM parked_order_lines WHERE parked_id = ?1",
            params![order.id],
        )
        .map_err(|e| format!("Parkpositionen konnten nicht aktualisiert werden: {e}"))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO parked_order_lines \
                     (parked_id, line_index, line_id, product_id, name, unit_price_cents, quantity, \
                      extras_json, note, vat_rate) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .map_err(|e| format!("Parkpositionen konnten nicht vorbereitet werden: {e}"))?;
            for (index, line) in order.lines.iter().enumerate() {
                let extras_json = serde_json::to_string(&line.extras)
                    .map_err(|_| "Extras konnten nicht gespeichert werden.".to_string())?;
                stmt.execute(params![
                    order.id,
                    index as i64,
                    line.line_id,
                    line.product_id,
                    line.name,
                    line.unit_price_cents,
                    line.quantity,
                    extras_json,
                    line.note,
                    line.vat_rate,
                ])
                .map_err(|e| format!("Parkposition konnte nicht gespeichert werden: {e}"))?;
            }
        }

        tx.commit()
            .map_err(|e| format!("Transaktion konnte nicht abgeschlossen werden: {e}"))?;
        Ok(order.clone())
    }

    /// Liefert alle Parkbestellungen, ohne sie zu verändern oder zu löschen.
    pub fn list_parked_orders(&self) -> Result<Vec<ParkedOrder>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        let headers: Vec<(String, String, String, i64)> = {
            let mut stmt = conn
                .prepare(
                    "SELECT id, name, note, discount_cents FROM parked_orders \
                     ORDER BY created_at ASC, id ASC",
                )
                .map_err(|e| format!("Parkbestellungen konnten nicht gelesen werden: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })
                .map_err(|e| format!("Parkbestellungen konnten nicht gelesen werden: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Parkbestellungen konnten nicht gelesen werden: {e}"))?;
            rows
        };
        let mut orders = Vec::with_capacity(headers.len());
        for (id, name, note, discount_cents) in headers {
            orders.push(ParkedOrder {
                lines: load_parked_lines(&conn, &id)?,
                id,
                name,
                note,
                discount_cents,
            });
        }
        Ok(orders)
    }

    /// Lädt eine Parkbestellung, ohne sie zu verändern oder zu löschen.
    pub fn get_parked_order(&self, id: &str) -> Result<Option<ParkedOrder>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        load_parked_order(&conn, id)
    }

    /// Liefert alle Verkäufe samt Positionen, Zahlungen, USt und Stornostatus.
    pub fn list_sales(&self) -> Result<Vec<SaleRecord>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        let headers: Vec<SaleHeader> = {
            let mut stmt = conn
                .prepare(
                    "SELECT id, request_id, created_at, is_demo_bar_sale, total_cents, note, \
                     discount_cents, change_cents, parked_order_id, is_reversal, \
                     reversal_of_sale_id, reversal_reason \
                     FROM sales ORDER BY id ASC",
                )
                .map_err(|e| format!("Verkäufe konnten nicht gelesen werden: {e}"))?;
            let rows = stmt
                .query_map([], SaleHeader::from_row)
                .map_err(|e| format!("Verkäufe konnten nicht gelesen werden: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Verkäufe konnten nicht gelesen werden: {e}"))?;
            rows
        };
        let reversed_by: HashMap<i64, i64> = {
            let mut stmt = conn
                .prepare(
                    "SELECT reversal_of_sale_id, id FROM sales \
                     WHERE is_reversal = 1 AND reversal_of_sale_id IS NOT NULL",
                )
                .map_err(|e| format!("Stornostatus konnte nicht gelesen werden: {e}"))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
                .map_err(|e| format!("Stornostatus konnte nicht gelesen werden: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Stornostatus konnte nicht gelesen werden: {e}"))?;
            rows.into_iter().collect()
        };

        let mut records = Vec::with_capacity(headers.len());
        for header in headers {
            let lines = load_sale_lines(&conn, header.id)?
                .into_iter()
                .map(|stored| SaleLineRecord {
                    line_id: stored.line.line_id,
                    product_id: stored.line.product_id,
                    name: stored.line.name,
                    unit_price_cents: stored.line.unit_price_cents,
                    quantity: stored.line.quantity,
                    extras: stored.line.extras,
                    note: stored.line.note,
                    vat_rate: stored.line.vat_rate,
                    gross_cents: stored.gross_cents,
                    discount_cents: stored.discount_cents,
                    discounted_gross_cents: stored.discounted_gross_cents,
                })
                .collect();
            let payments = load_sale_payments(&conn, header.id)?
                .into_iter()
                .map(|payment| PaymentRecord {
                    method: payment.method,
                    amount_cents: payment.amount_cents,
                    tendered_cents: payment.tendered_cents,
                    confirmed: payment.confirmed,
                    change_cents: payment.change_cents,
                })
                .collect();
            let vat_breakdown = load_sale_vat(&conn, header.id)?;
            let reversed_by_sale_id = reversed_by.get(&header.id).copied();
            records.push(SaleRecord {
                is_reversed: reversed_by_sale_id.is_some(),
                reversed_by_sale_id,
                sale_id: header.id,
                request_id: header.request_id,
                created_at: header.created_at,
                is_demo_bar_sale: header.is_demo_bar_sale,
                note: header.note,
                discount_cents: header.discount_cents,
                total_cents: header.total_cents,
                change_cents: header.change_cents,
                parked_order_id: header.parked_order_id,
                is_reversal: header.is_reversal,
                reversal_of_sale_id: header.reversal_of_sale_id,
                reversal_reason: header.reversal_reason,
                lines,
                payments,
                vat_breakdown,
            });
        }
        Ok(records)
    }

    /// Bucht einen Verkauf einmalig und nachvollziehbar als Storno zurück.
    pub fn reverse_sale(&self, request: &ReverseSaleRequest) -> Result<SaleResult, String> {
        validate_request_id(&request.request_id)?;
        let reason = request.reason.trim();
        if reason.is_empty() {
            return Err("Storno-Grund darf nicht leer sein.".into());
        }
        if reason.encode_utf16().count() > MAX_REASON_LEN {
            return Err(format!(
                "Storno-Grund darf höchstens {MAX_REASON_LEN} Zeichen lang sein."
            ));
        }
        validate_note(reason, MAX_REASON_LEN, "Stornogrund")?;
        if request.sale_id <= 0 {
            return Err("Ungültiger Verkauf.".into());
        }

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Transaktion konnte nicht gestartet werden: {e}"))?;

        let existing: Option<(i64, i64, Option<i64>, Option<String>)> = tx
            .query_row(
                "SELECT id, total_cents, reversal_of_sale_id, reversal_reason \
                 FROM sales WHERE request_id = ?1",
                params![request.request_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| format!("Buchungs-ID konnte nicht geprüft werden: {e}"))?;
        if let Some((sale_id, total_cents, reversal_of, stored_reason)) = existing {
            if reversal_of == Some(request.sale_id) && stored_reason.as_deref() == Some(reason) {
                let change_cents: i64 = tx
                    .query_row(
                        "SELECT change_cents FROM sales WHERE id = ?1",
                        params![sale_id],
                        |row| row.get(0),
                    )
                    .map_err(|e| format!("Storno konnte nicht gelesen werden: {e}"))?;
                return Ok(SaleResult {
                    request_id: request.request_id.clone(),
                    sale_id,
                    total_cents,
                    change_cents,
                });
            }
            return Err("Diese Buchungs-ID gehört zu einem anderen Vorgang.".into());
        }

        let original: Option<(i64, i64, i64, bool)> = tx
            .query_row(
                "SELECT total_cents, change_cents, discount_cents, is_reversal \
                 FROM sales WHERE id = ?1",
                params![request.sale_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get::<_, i64>(3)? != 0,
                    ))
                },
            )
            .optional()
            .map_err(|e| format!("Verkauf konnte nicht geprüft werden: {e}"))?;
        let Some((total_cents, change_cents, discount_cents, is_reversal)) = original else {
            return Err("Verkauf nicht gefunden.".into());
        };
        if is_reversal {
            return Err("Ein Storno kann nicht storniert werden.".into());
        }
        let already_reversed: Option<i64> = tx
            .query_row(
                "SELECT id FROM sales WHERE reversal_of_sale_id = ?1",
                params![request.sale_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Stornostatus konnte nicht geprüft werden: {e}"))?;
        if already_reversed.is_some() {
            return Err("Dieser Verkauf wurde bereits storniert.".into());
        }

        let lines = load_sale_lines(&tx, request.sale_id)?;
        let payments = load_sale_payments(&tx, request.sale_id)?;
        let vat = load_sale_vat(&tx, request.sale_id)?;

        let neg = |value: i64| -> Result<i64, String> {
            value
                .checked_neg()
                .ok_or_else(|| "Stornobetrag läuft über.".to_string())
        };
        let neg_total = neg(total_cents)?;
        let neg_change = neg(change_cents)?;
        let neg_discount = neg(discount_cents)?;

        tx.execute(
            "INSERT INTO sales \
             (request_id, created_at, is_demo_bar_sale, total_cents, note, discount_cents, \
              change_cents, parked_order_id, is_reversal, reversal_of_sale_id, reversal_reason) \
             VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 0, ?2, '', ?3, ?4, NULL, 1, ?5, ?6)",
            params![
                request.request_id,
                neg_total,
                neg_discount,
                neg_change,
                request.sale_id,
                reason
            ],
        )
        .map_err(|e| format!("Storno konnte nicht gespeichert werden: {e}"))?;
        let reversal_id = tx.last_insert_rowid();

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_lines \
                     (sale_id, line_index, line_id, product_id, name, unit_price_cents, quantity, \
                      extras_json, note, vat_rate, line_total_cents, discount_cents, discounted_gross_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                )
                .map_err(|e| format!("Stornopositionen konnten nicht vorbereitet werden: {e}"))?;
            for (index, stored) in lines.iter().enumerate() {
                let extras_json = serde_json::to_string(&stored.line.extras)
                    .map_err(|_| "Extras konnten nicht gespeichert werden.".to_string())?;
                stmt.execute(params![
                    reversal_id,
                    index as i64,
                    stored.line.line_id,
                    stored.line.product_id,
                    stored.line.name,
                    stored.line.unit_price_cents,
                    stored.line.quantity,
                    extras_json,
                    stored.line.note,
                    stored.line.vat_rate,
                    neg(stored.gross_cents)?,
                    neg(stored.discount_cents)?,
                    neg(stored.discounted_gross_cents)?,
                ])
                .map_err(|e| format!("Stornoposition konnte nicht gespeichert werden: {e}"))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO payments \
                     (sale_id, payment_index, method, amount_cents, tendered_cents, confirmed, change_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(|e| format!("Stornozahlungen konnten nicht vorbereitet werden: {e}"))?;
            for (index, payment) in payments.iter().enumerate() {
                stmt.execute(params![
                    reversal_id,
                    index as i64,
                    payment.method.as_str(),
                    neg(payment.amount_cents)?,
                    neg(payment.tendered_cents)?,
                    if payment.confirmed { 1 } else { 0 },
                    neg(payment.change_cents)?,
                ])
                .map_err(|e| format!("Stornozahlung konnte nicht gespeichert werden: {e}"))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_vat (sale_id, vat_rate, gross_cents, net_cents, vat_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(|e| format!("Storno-USt konnte nicht vorbereitet werden: {e}"))?;
            for vat_row in &vat {
                stmt.execute(params![
                    reversal_id,
                    vat_row.vat_rate,
                    neg(vat_row.gross_cents)?,
                    neg(vat_row.net_cents)?,
                    neg(vat_row.vat_cents)?,
                ])
                .map_err(|e| format!("Storno-USt konnte nicht gespeichert werden: {e}"))?;
            }
        }

        tx.commit()
            .map_err(|e| format!("Transaktion konnte nicht abgeschlossen werden: {e}"))?;
        Ok(SaleResult {
            request_id: request.request_id.clone(),
            sale_id: reversal_id,
            total_cents: neg_total,
            change_cents: neg_change,
        })
    }
}

struct SaleHeader {
    id: i64,
    request_id: String,
    created_at: String,
    is_demo_bar_sale: bool,
    total_cents: i64,
    note: String,
    discount_cents: i64,
    change_cents: i64,
    parked_order_id: Option<String>,
    is_reversal: bool,
    reversal_of_sale_id: Option<i64>,
    reversal_reason: Option<String>,
}

impl SaleHeader {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(SaleHeader {
            id: row.get(0)?,
            request_id: row.get(1)?,
            created_at: row.get(2)?,
            is_demo_bar_sale: row.get::<_, i64>(3)? != 0,
            total_cents: row.get(4)?,
            note: row.get(5)?,
            discount_cents: row.get(6)?,
            change_cents: row.get(7)?,
            parked_order_id: row.get(8)?,
            is_reversal: row.get::<_, i64>(9)? != 0,
            reversal_of_sale_id: row.get(10)?,
            reversal_reason: row.get(11)?,
        })
    }
}

struct StoredSaleLine {
    line: SaleLine,
    gross_cents: i64,
    discount_cents: i64,
    discounted_gross_cents: i64,
}

struct StoredPayment {
    method: PaymentMethod,
    amount_cents: i64,
    tendered_cents: i64,
    confirmed: bool,
    change_cents: i64,
}

fn load_sale_lines(conn: &Connection, sale_id: i64) -> Result<Vec<StoredSaleLine>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT line_id, product_id, name, unit_price_cents, quantity, extras_json, note, \
             vat_rate, line_total_cents, discount_cents, discounted_gross_cents \
             FROM sale_lines WHERE sale_id = ?1 ORDER BY line_index ASC",
        )
        .map_err(|e| format!("Positionen konnten nicht gelesen werden: {e}"))?;
    let rows = stmt
        .query_map(params![sale_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, i64>(9)?,
                row.get::<_, i64>(10)?,
            ))
        })
        .map_err(|e| format!("Positionen konnten nicht gelesen werden: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Positionen konnten nicht gelesen werden: {e}"))?;
    let mut lines = Vec::with_capacity(rows.len());
    for (
        line_id,
        product_id,
        name,
        unit_price_cents,
        quantity,
        extras_json,
        note,
        vat_rate,
        gross_cents,
        discount_cents,
        discounted_gross_cents,
    ) in rows
    {
        let extras: Vec<LineExtra> = serde_json::from_str(&extras_json)
            .map_err(|_| "Gespeicherte Extras sind ungültig.".to_string())?;
        lines.push(StoredSaleLine {
            line: SaleLine {
                product_id,
                name,
                unit_price_cents,
                quantity,
                line_id,
                extras,
                note,
                vat_rate,
            },
            gross_cents,
            discount_cents,
            discounted_gross_cents,
        });
    }
    Ok(lines)
}

fn load_sale_payments(conn: &Connection, sale_id: i64) -> Result<Vec<StoredPayment>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT method, amount_cents, tendered_cents, confirmed, change_cents \
             FROM payments WHERE sale_id = ?1 ORDER BY payment_index ASC",
        )
        .map_err(|e| format!("Zahlungen konnten nicht gelesen werden: {e}"))?;
    let rows = stmt
        .query_map(params![sale_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })
        .map_err(|e| format!("Zahlungen konnten nicht gelesen werden: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Zahlungen konnten nicht gelesen werden: {e}"))?;
    let mut payments = Vec::with_capacity(rows.len());
    for (method, amount_cents, tendered_cents, confirmed, change_cents) in rows {
        payments.push(StoredPayment {
            method: PaymentMethod::from_db(&method)?,
            amount_cents,
            tendered_cents,
            confirmed: confirmed != 0,
            change_cents,
        });
    }
    Ok(payments)
}

fn load_sale_vat(conn: &Connection, sale_id: i64) -> Result<Vec<VatBreakdown>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT vat_rate, gross_cents, net_cents, vat_cents \
             FROM sale_vat WHERE sale_id = ?1 ORDER BY vat_rate ASC",
        )
        .map_err(|e| format!("USt-Aufschlüsselung konnte nicht gelesen werden: {e}"))?;
    let rows = stmt
        .query_map(params![sale_id], |row| {
            Ok(VatBreakdown {
                vat_rate: row.get(0)?,
                gross_cents: row.get(1)?,
                net_cents: row.get(2)?,
                vat_cents: row.get(3)?,
            })
        })
        .map_err(|e| format!("USt-Aufschlüsselung konnte nicht gelesen werden: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("USt-Aufschlüsselung konnte nicht gelesen werden: {e}"))?;
    Ok(rows)
}

fn load_parked_lines(conn: &Connection, parked_id: &str) -> Result<Vec<SaleLine>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT line_id, product_id, name, unit_price_cents, quantity, extras_json, note, vat_rate \
             FROM parked_order_lines WHERE parked_id = ?1 ORDER BY line_index ASC",
        )
        .map_err(|e| format!("Parkpositionen konnten nicht gelesen werden: {e}"))?;
    let rows = stmt
        .query_map(params![parked_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, i64>(7)?,
            ))
        })
        .map_err(|e| format!("Parkpositionen konnten nicht gelesen werden: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Parkpositionen konnten nicht gelesen werden: {e}"))?;
    let mut lines = Vec::with_capacity(rows.len());
    for (line_id, product_id, name, unit_price_cents, quantity, extras_json, note, vat_rate) in rows
    {
        let extras: Vec<LineExtra> = serde_json::from_str(&extras_json)
            .map_err(|_| "Gespeicherte Extras sind ungültig.".to_string())?;
        lines.push(SaleLine {
            product_id,
            name,
            unit_price_cents,
            quantity,
            line_id,
            extras,
            note,
            vat_rate,
        });
    }
    Ok(lines)
}

fn load_parked_order(conn: &Connection, id: &str) -> Result<Option<ParkedOrder>, String> {
    let header: Option<(String, String, i64)> = conn
        .query_row(
            "SELECT name, note, discount_cents FROM parked_orders WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| format!("Parkbestellung konnte nicht gelesen werden: {e}"))?;
    let Some((name, note, discount_cents)) = header else {
        return Ok(None);
    };
    Ok(Some(ParkedOrder {
        id: id.to_string(),
        name,
        lines: load_parked_lines(conn, id)?,
        note,
        discount_cents,
    }))
}

/// Liest eine Journalanfrage. Alte Phase-1-Anfragen ohne Zahlungen, Zeilen-IDs
/// und Steuersätze werden verlustfrei in das neue Format überführt.
pub fn parse_journal_request(json: &str) -> Result<SaleRequest, String> {
    let raw: serde_json::Value = serde_json::from_str(json)
        .map_err(|_| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
    let object = raw
        .as_object()
        .ok_or_else(|| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
    let legacy = !object.contains_key("payments");
    let raw_lines = raw
        .get("lines")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let mut request: SaleRequest = serde_json::from_value(raw)
        .map_err(|_| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
    if !legacy {
        return Ok(request);
    }

    let mut total_cents: i64 = 0;
    for (index, line) in request.lines.iter_mut().enumerate() {
        let raw_line = raw_lines.get(index);
        if raw_line.and_then(|value| value.get("lineId")).is_none() || line.line_id.is_empty() {
            line.line_id = format!("legacy-{index}");
        }
        if raw_line.and_then(|value| value.get("vatRate")).is_none() {
            line.vat_rate =
                catalog::product_vat_rate(&line.product_id).unwrap_or(catalog::DEFAULT_VAT_RATE);
        }
        let extras_sum = line.extras.iter().try_fold(0i64, |sum, extra| {
            sum.checked_add(extra.price_cents)
                .ok_or_else(|| "Gespeicherte Journalanfrage ist ungültig.".to_string())
        })?;
        let unit_gross = line
            .unit_price_cents
            .checked_add(extras_sum)
            .ok_or_else(|| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
        let line_gross = unit_gross
            .checked_mul(line.quantity)
            .ok_or_else(|| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
        total_cents = total_cents
            .checked_add(line_gross)
            .ok_or_else(|| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
    }
    if request.discount_cents != 0 {
        total_cents = total_cents
            .checked_sub(request.discount_cents)
            .ok_or_else(|| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
    }
    request.payments = vec![Payment {
        method: PaymentMethod::Cash,
        amount_cents: total_cents,
        tendered_cents: total_cents,
        confirmed: true,
    }];
    Ok(request)
}

fn table_has_column(conn: &Connection, table: &str, column: &str) -> Result<bool, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| format!("Schema konnte nicht geprüft werden: {e}"))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("Schema konnte nicht geprüft werden: {e}"))?;
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Schema konnte nicht geprüft werden: {e}"))?
    {
        let name: String = row
            .get(1)
            .map_err(|e| format!("Schema konnte nicht geprüft werden: {e}"))?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn migrate_database(conn: &mut Connection) -> Result<(), String> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| format!("Schemaversion konnte nicht gelesen werden: {e}"))?;
    if version >= 2 {
        return Ok(());
    }

    conn.pragma_update(None, "foreign_keys", "OFF")
        .map_err(|e| format!("foreign_keys konnten nicht umgeschaltet werden: {e}"))?;
    let result = (|| -> Result<(), String> {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Migration konnte nicht gestartet werden: {e}"))?;
        if !table_has_column(&tx, "sales", "is_reversal")? {
            tx.execute_batch(MIGRATION_0002)
                .map_err(|e| format!("Datenbankmigration konnte nicht angewendet werden: {e}"))?;
            backfill_legacy_sales(&tx)?;
        }
        tx.execute_batch("PRAGMA user_version = 2;")
            .map_err(|e| format!("Schemaversion konnte nicht gespeichert werden: {e}"))?;
        tx.commit()
            .map_err(|e| format!("Migration konnte nicht abgeschlossen werden: {e}"))
    })();
    let restore = conn.pragma_update(None, "foreign_keys", "ON");
    result?;
    restore.map_err(|e| format!("foreign_keys konnten nicht aktiviert werden: {e}"))?;
    Ok(())
}

fn backfill_legacy_sales(tx: &Transaction<'_>) -> Result<(), String> {
    let sales: Vec<(i64, i64)> = {
        let mut stmt = tx
            .prepare("SELECT id, total_cents FROM sales ORDER BY id ASC")
            .map_err(|e| format!("Altverkäufe konnten nicht gelesen werden: {e}"))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| format!("Altverkäufe konnten nicht gelesen werden: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Altverkäufe konnten nicht gelesen werden: {e}"))?;
        rows
    };
    for (sale_id, total_cents) in sales {
        let lines: Vec<(i64, String, i64)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id, product_id, line_total_cents FROM sale_lines \
                     WHERE sale_id = ?1 ORDER BY line_index ASC",
                )
                .map_err(|e| format!("Altpositionen konnten nicht gelesen werden: {e}"))?;
            let rows = stmt
                .query_map(params![sale_id], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .map_err(|e| format!("Altpositionen konnten nicht gelesen werden: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Altpositionen konnten nicht gelesen werden: {e}"))?;
            rows
        };
        let mut by_rate: BTreeMap<i64, i64> = BTreeMap::new();
        for (line_id, product_id, gross_cents) in lines {
            let rate = catalog::product_vat_rate(&product_id).unwrap_or(catalog::DEFAULT_VAT_RATE);
            tx.execute(
                "UPDATE sale_lines SET vat_rate = ?1 WHERE id = ?2",
                params![rate, line_id],
            )
            .map_err(|e| format!("Altposition konnte nicht migriert werden: {e}"))?;
            let entry = by_rate.entry(rate).or_insert(0);
            *entry = entry
                .checked_add(gross_cents)
                .ok_or_else(|| "Altverkauf läuft über.".to_string())?;
        }
        for vat in vat_breakdown_from_gross(&by_rate)? {
            tx.execute(
                "INSERT INTO sale_vat (sale_id, vat_rate, gross_cents, net_cents, vat_cents) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    sale_id,
                    vat.vat_rate,
                    vat.gross_cents,
                    vat.net_cents,
                    vat.vat_cents
                ],
            )
            .map_err(|e| format!("Alt-USt konnte nicht migriert werden: {e}"))?;
        }
        tx.execute(
            "INSERT INTO payments \
             (sale_id, payment_index, method, amount_cents, tendered_cents, confirmed, change_cents) \
             VALUES (?1, 0, 'cash', ?2, ?2, 1, 0)",
            params![sale_id, total_cents],
        )
        .map_err(|e| format!("Alt-Zahlung konnte nicht migriert werden: {e}"))?;
    }
    Ok(())
}

struct ValidatedLine {
    line: SaleLine,
    gross_cents: i64,
    discount_cents: i64,
    discounted_gross_cents: i64,
}

struct ValidatedOrder {
    lines: Vec<ValidatedLine>,
    note: String,
    discount_cents: i64,
    total_cents: i64,
    vat_breakdown: Vec<VatBreakdown>,
}

struct ValidatedSale {
    request_id: String,
    order: ValidatedOrder,
    payments: Vec<Payment>,
    change_cents: i64,
    parked_order_id: Option<String>,
}

fn validate_request_id(request_id: &str) -> Result<(), String> {
    if request_id.trim().is_empty() {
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
    if request_id.trim() != request_id {
        return Err(
            "requestId darf keine führenden oder nachgestellten Leerzeichen enthalten".to_string(),
        );
    }
    Ok(())
}

fn validate_note(note: &str, max_len: usize, label: &str) -> Result<(), String> {
    if note.encode_utf16().count() > max_len {
        return Err(format!(
            "{label} darf höchstens {max_len} Zeichen lang sein"
        ));
    }
    if note
        .chars()
        .any(|c| c == '\0' || (c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
    {
        return Err(format!("{label} enthält ungültige Zeichen"));
    }
    Ok(())
}

fn validate_line_basic(line: &SaleLine, position: usize) -> Result<(), String> {
    if line.line_id.trim().is_empty() {
        return Err(format!("Position {position}: lineId darf nicht leer sein"));
    }
    if line.line_id.trim() != line.line_id || line.line_id.len() > MAX_ID_LEN {
        return Err(format!("Position {position}: lineId ist ungültig"));
    }
    if line.line_id.chars().any(char::is_control) {
        return Err(format!("Position {position}: lineId ist ungültig"));
    }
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
    if line.vat_rate < 0 || line.vat_rate > 100 {
        return Err(format!("Position {position}: vatRate ist ungültig"));
    }
    validate_note(
        &line.note,
        MAX_LINE_NOTE_LEN,
        &format!("Position {position}: Notiz"),
    )?;
    if line.extras.len() > MAX_EXTRAS_PER_LINE {
        return Err(format!(
            "Position {position}: höchstens {MAX_EXTRAS_PER_LINE} Extras erlaubt"
        ));
    }
    let mut seen_extras = HashSet::new();
    for extra in &line.extras {
        if extra.id.trim().is_empty()
            || extra.id.trim() != extra.id
            || extra.id.len() > MAX_ID_LEN
            || extra.id.chars().any(char::is_control)
        {
            return Err(format!("Position {position}: Extra-ID ist ungültig"));
        }
        if !seen_extras.insert(extra.id.as_str()) {
            return Err(format!("Position {position}: Extra ist doppelt"));
        }
        if extra.name.trim().is_empty()
            || extra.name.trim() != extra.name
            || extra.name.len() > MAX_NAME_LEN
            || extra.name.chars().any(char::is_control)
        {
            return Err(format!("Position {position}: Extra-Name ist ungültig"));
        }
        if extra.price_cents < 0 || extra.price_cents > MAX_UNIT_PRICE_CENTS {
            return Err(format!(
                "Position {position}: Extra-Preis muss zwischen 0 und {MAX_UNIT_PRICE_CENTS} liegen"
            ));
        }
    }
    Ok(())
}

fn contained_vat(gross_cents: i64, vat_rate: i64) -> Result<i64, String> {
    if gross_cents < 0 || !(0..=100).contains(&vat_rate) {
        return Err("USt-Betrag ist ungültig.".into());
    }
    if vat_rate == 0 || gross_cents == 0 {
        return Ok(0);
    }
    // Kaufmännische Rundung: floor((2 * brutto * satz + nenner) / (2 * nenner)).
    let numerator = (gross_cents as i128) * (vat_rate as i128);
    let denominator = 100i128 + (vat_rate as i128);
    let rounded = (numerator * 2 + denominator) / (denominator * 2);
    i64::try_from(rounded).map_err(|_| "USt-Betrag läuft über.".into())
}

fn vat_breakdown_from_gross(by_rate: &BTreeMap<i64, i64>) -> Result<Vec<VatBreakdown>, String> {
    let mut breakdown = Vec::with_capacity(by_rate.len());
    for (&vat_rate, &gross_cents) in by_rate {
        let vat_cents = contained_vat(gross_cents, vat_rate)?;
        let net_cents = gross_cents
            .checked_sub(vat_cents)
            .ok_or_else(|| "USt-Betrag läuft über.".to_string())?;
        breakdown.push(VatBreakdown {
            vat_rate,
            gross_cents,
            net_cents,
            vat_cents,
        });
    }
    Ok(breakdown)
}

fn validate_order(
    lines: &[SaleLine],
    note: &str,
    discount_cents: i64,
) -> Result<ValidatedOrder, String> {
    catalog::check_lines(lines)?;
    calculate_order(lines, note, discount_cents)
}

fn calculate_order(
    lines: &[SaleLine],
    note: &str,
    discount_cents: i64,
) -> Result<ValidatedOrder, String> {
    if lines.is_empty() {
        return Err("Bestellung enthält keine Positionen".to_string());
    }
    if lines.len() > MAX_LINES_PER_SALE {
        return Err(format!(
            "Bestellung darf höchstens {MAX_LINES_PER_SALE} Positionen enthalten"
        ));
    }
    validate_note(note, MAX_NOTE_LEN, "Bestellnotiz")?;

    let mut seen_line_ids = HashSet::new();
    let mut gross_values = Vec::with_capacity(lines.len());
    let mut total_before: i64 = 0;
    for (index, line) in lines.iter().enumerate() {
        let position = index + 1;
        validate_line_basic(line, position)?;
        if !seen_line_ids.insert(line.line_id.as_str()) {
            return Err(format!("Position {position}: lineId kommt mehrfach vor"));
        }
        let extras_sum = line.extras.iter().try_fold(0i64, |sum, extra| {
            sum.checked_add(extra.price_cents)
                .ok_or_else(|| format!("Position {position}: Extrasumme läuft über"))
        })?;
        let unit_gross = line
            .unit_price_cents
            .checked_add(extras_sum)
            .ok_or_else(|| format!("Position {position}: Einzelpreis läuft über"))?;
        let gross = unit_gross
            .checked_mul(line.quantity)
            .ok_or_else(|| format!("Position {position}: Summe läuft über"))?;
        if gross <= 0 || gross > MAX_TOTAL_CENTS {
            return Err(format!("Position {position}: Summe ist ungültig"));
        }
        total_before = total_before
            .checked_add(gross)
            .ok_or_else(|| "Gesamtsumme läuft über".to_string())?;
        if total_before > MAX_TOTAL_CENTS {
            return Err("Gesamtsumme ist zu groß.".into());
        }
        gross_values.push(gross);
    }

    if discount_cents < 0 {
        return Err("discountCents darf nicht negativ sein".to_string());
    }
    if discount_cents >= total_before {
        return Err("discountCents muss kleiner als der Bestellwert sein.".to_string());
    }

    let discounts = if discount_cents == 0 {
        vec![0i64; lines.len()]
    } else {
        allocate_discount(&gross_values, total_before, discount_cents)?
    };

    let mut validated_lines = Vec::with_capacity(lines.len());
    let mut by_rate: BTreeMap<i64, i64> = BTreeMap::new();
    for ((line, gross_cents), discount) in lines.iter().zip(gross_values).zip(discounts) {
        let discounted_gross_cents = gross_cents
            .checked_sub(discount)
            .ok_or_else(|| "Positionssumme läuft über".to_string())?;
        let entry = by_rate.entry(line.vat_rate).or_insert(0);
        *entry = entry
            .checked_add(discounted_gross_cents)
            .ok_or_else(|| "Gesamtsumme läuft über".to_string())?;
        validated_lines.push(ValidatedLine {
            line: line.clone(),
            gross_cents,
            discount_cents: discount,
            discounted_gross_cents,
        });
    }
    let vat_breakdown = vat_breakdown_from_gross(&by_rate)?;
    let total_cents = total_before
        .checked_sub(discount_cents)
        .ok_or_else(|| "Gesamtsumme läuft über".to_string())?;
    let breakdown_total = vat_breakdown.iter().try_fold(0i64, |sum, row| {
        sum.checked_add(row.gross_cents)
            .ok_or_else(|| "Gesamtsumme läuft über".to_string())
    })?;
    if breakdown_total != total_cents {
        return Err("Gesamtsumme ist inkonsistent.".into());
    }

    Ok(ValidatedOrder {
        lines: validated_lines,
        note: note.to_string(),
        discount_cents,
        total_cents,
        vat_breakdown,
    })
}

fn allocate_discount(
    gross_values: &[i64],
    total_before: i64,
    discount_cents: i64,
) -> Result<Vec<i64>, String> {
    let total_i = total_before as i128;
    let discount_i = discount_cents as i128;
    let mut floors = Vec::with_capacity(gross_values.len());
    let mut remainders = Vec::with_capacity(gross_values.len());
    let mut assigned: i128 = 0;
    for gross in gross_values {
        let numerator = discount_i
            .checked_mul(*gross as i128)
            .ok_or_else(|| "Rabattberechnung läuft über".to_string())?;
        let floor = numerator / total_i;
        let remainder = numerator % total_i;
        assigned += floor;
        floors.push(floor);
        remainders.push(remainder);
    }
    let leftover = discount_i
        .checked_sub(assigned)
        .ok_or_else(|| "Rabattberechnung läuft über".to_string())?;
    let mut indices: Vec<usize> = (0..gross_values.len()).collect();
    indices.sort_by(|&a, &b| remainders[b].cmp(&remainders[a]).then_with(|| a.cmp(&b)));
    let extra_count =
        usize::try_from(leftover).map_err(|_| "Rabattberechnung läuft über".to_string())?;
    if extra_count > indices.len() {
        return Err("Rabattberechnung ist inkonsistent.".into());
    }
    for index in indices.into_iter().take(extra_count) {
        floors[index] += 1;
    }
    floors
        .into_iter()
        .map(|value| i64::try_from(value).map_err(|_| "Rabatt läuft über".to_string()))
        .collect()
}

fn validate_parked_order(order: &ParkedOrder) -> Result<(), String> {
    if order.id.trim().is_empty() {
        return Err("Park-ID darf nicht leer sein".into());
    }
    if order.id.len() > MAX_ID_LEN || order.id.chars().any(char::is_control) {
        return Err("Park-ID ist ungültig".into());
    }
    if order.name.trim().is_empty() {
        return Err("Name der Parkbestellung darf nicht leer sein".into());
    }
    if order.name.encode_utf16().count() > MAX_PARKED_NAME_LEN
        || order.name.chars().any(char::is_control)
    {
        return Err("Name der Parkbestellung ist ungültig".into());
    }
    let draft = OrderDraft {
        lines: order.lines.clone(),
        note: order.note.clone(),
        discount_cents: order.discount_cents,
    };
    validate_order(&draft.lines, &draft.note, draft.discount_cents)?;
    Ok(())
}

fn validate_sale(request: &SaleRequest) -> Result<ValidatedSale, String> {
    validate_request_id(&request.request_id)?;
    let order = validate_order(&request.lines, &request.note, request.discount_cents)?;
    let parked_order_id = match &request.parked_order_id {
        Some(id) => {
            if id.trim().is_empty() || id.len() > MAX_ID_LEN || id.chars().any(char::is_control) {
                return Err("parkedOrderId ist ungültig.".into());
            }
            Some(id.clone())
        }
        None => None,
    };
    let (payments, change_cents) = validate_payments(&request.payments, order.total_cents)?;
    Ok(ValidatedSale {
        request_id: request.request_id.clone(),
        order,
        payments,
        change_cents,
        parked_order_id,
    })
}

fn validate_payments(
    payments: &[Payment],
    total_cents: i64,
) -> Result<(Vec<Payment>, i64), String> {
    if payments.is_empty() {
        return Err("Bestellung enthält keine Zahlung.".into());
    }
    if payments.len() > 2 {
        return Err("Höchstens ein Bar- und ein Kartenanteil sind erlaubt.".into());
    }
    let mut seen_cash = false;
    let mut seen_card = false;
    let mut sum: i64 = 0;
    let mut change: i64 = 0;
    let mut normalized = Vec::with_capacity(payments.len());
    for payment in payments {
        if payment.amount_cents <= 0 || payment.amount_cents > MAX_TOTAL_CENTS {
            return Err("Zahlungsanteil muss ein positiver Cent-Betrag sein.".into());
        }
        match payment.method {
            PaymentMethod::Cash => {
                if seen_cash {
                    return Err("Es ist höchstens ein Baranteil erlaubt.".into());
                }
                seen_cash = true;
                if payment.tendered_cents < payment.amount_cents
                    || payment.tendered_cents > MAX_TOTAL_CENTS
                {
                    return Err(
                        "Gegebenes Bargeld muss mindestens dem Baranteil entsprechen.".into(),
                    );
                }
                let diff = payment
                    .tendered_cents
                    .checked_sub(payment.amount_cents)
                    .ok_or_else(|| "Wechselgeld läuft über.".to_string())?;
                change = change
                    .checked_add(diff)
                    .ok_or_else(|| "Wechselgeld läuft über.".to_string())?;
            }
            PaymentMethod::Card => {
                if seen_card {
                    return Err("Es ist höchstens ein Kartenanteil erlaubt.".into());
                }
                seen_card = true;
                if !payment.confirmed {
                    return Err("Kartenzahlung muss bestätigt sein.".into());
                }
                if payment.tendered_cents != payment.amount_cents {
                    return Err("Kartenzahlung muss genau dem Kartenanteil entsprechen.".into());
                }
            }
        }
        sum = sum
            .checked_add(payment.amount_cents)
            .ok_or_else(|| "Zahlungssumme läuft über.".to_string())?;
        normalized.push(payment.clone());
    }
    if sum != total_cents {
        return Err("Zahlungssumme entspricht nicht dem Gesamtbetrag.".into());
    }
    Ok((normalized, change))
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

    fn product_line(product_id: &str, line_id: &str, quantity: i64) -> SaleLine {
        let product = catalog::product(product_id).expect("Testprodukt fehlt im Katalog");
        SaleLine {
            product_id: product.product_id,
            name: product.name,
            unit_price_cents: product.unit_price_cents,
            quantity,
            line_id: line_id.to_string(),
            extras: Vec::new(),
            note: String::new(),
            vat_rate: product.vat_rate,
        }
    }

    fn cash(amount_cents: i64, tendered_cents: i64) -> Payment {
        Payment {
            method: PaymentMethod::Cash,
            amount_cents,
            tendered_cents,
            confirmed: true,
        }
    }

    fn card(amount_cents: i64) -> Payment {
        Payment {
            method: PaymentMethod::Card,
            amount_cents,
            tendered_cents: amount_cents,
            confirmed: true,
        }
    }

    fn request(request_id: &str, lines: Vec<SaleLine>) -> SaleRequest {
        SaleRequest {
            request_id: request_id.to_string(),
            lines,
            note: String::new(),
            discount_cents: 0,
            payments: Vec::new(),
            parked_order_id: None,
        }
    }

    fn payable_request(request_id: &str, lines: Vec<SaleLine>) -> SaleRequest {
        let total: i64 = lines
            .iter()
            .map(|line| {
                (line.unit_price_cents + line.extras.iter().map(|e| e.price_cents).sum::<i64>())
                    * line.quantity
            })
            .sum();
        let mut request = request(request_id, lines);
        request.payments = vec![cash(total, total)];
        request
    }

    fn sample_request(request_id: &str) -> SaleRequest {
        payable_request(
            request_id,
            vec![
                product_line("kaesekrainer", "l1", 2),
                product_line("radler", "l2", 1),
            ],
        )
    }

    fn sample_total() -> i64 {
        let p1 = catalog::product("kaesekrainer").unwrap();
        let p2 = catalog::product("radler").unwrap();
        p1.unit_price_cents * 2 + p2.unit_price_cents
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
        assert!(json.contains("\"unitPriceCents\":"));
        assert!(json.contains("\"productId\":\"kaesekrainer\""));
        assert!(json.contains("\"lineId\":\"l1\""));
        assert!(json.contains("\"discountCents\":0"));
        assert!(json.contains("\"method\":\"cash\""));

        let parked = ParkedOrder {
            id: "p1".into(),
            name: "Tisch 1".into(),
            lines: vec![product_line("bosna", "b1", 1)],
            note: "ohne Zwiebel".into(),
            discount_cents: 0,
        };
        let parked_json = serde_json::to_string(&parked).unwrap();
        assert!(parked_json.contains("\"name\":\"Tisch 1\""));
        assert!(parked_json.contains("\"discountCents\":0"));

        let draft = OrderDraft {
            lines: parked.lines.clone(),
            note: "Notiz".into(),
            discount_cents: 10,
        };
        let draft_json = serde_json::to_string(&draft).unwrap();
        assert!(draft_json.contains("\"discountCents\":10"));

        let result = SaleResult {
            request_id: "req".into(),
            sale_id: 7,
            total_cents: 300,
            change_cents: 50,
        };
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"requestId":"req","saleId":7,"totalCents":300,"changeCents":50}"#
        );
    }

    #[test]
    fn saves_sale_with_cash_change_and_vat_breakdown() {
        let db = TempDb::new("total");
        let store = Store::open(&db.path).unwrap();

        let mut req = sample_request("req-1");
        let total = req.payments[0].amount_cents;
        req.payments = vec![cash(total, total + 200)];
        let result = store.save_demo_sale(req).unwrap();
        assert_eq!(result.sale_id, 1);
        assert_eq!(result.total_cents, sample_total());
        assert_eq!(result.change_cents, 200);

        let conn = Connection::open(&db.path).unwrap();
        let (total, is_demo, created_at, lines): (i64, i64, String, i64) = conn
            .query_row(
                "SELECT total_cents, is_demo_bar_sale, created_at, \
                 (SELECT COUNT(*) FROM sale_lines WHERE sale_id = sales.id) FROM sales WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(total, sample_total());
        assert_eq!(is_demo, 1);
        assert!(!created_at.is_empty());
        assert_eq!(lines, 2);

        let line_sum: i64 = conn
            .query_row(
                "SELECT SUM(discounted_gross_cents) FROM sale_lines WHERE sale_id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(line_sum, sample_total());
        let payment: (String, i64, i64, i64) = conn
            .query_row(
                "SELECT method, amount_cents, tendered_cents, change_cents FROM payments WHERE sale_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            payment,
            ("cash".into(), sample_total(), sample_total() + 200, 200)
        );
    }

    #[test]
    fn rejects_empty_and_invalid_requests() {
        let db = TempDb::new("invalid");
        let store = Store::open(&db.path).unwrap();

        assert!(store
            .save_demo_sale(request("", vec![product_line("bosna", "a", 1)]))
            .is_err());
        assert!(store
            .save_demo_sale(request("   ", vec![product_line("bosna", "a", 1)]))
            .is_err());
        assert!(store.save_demo_sale(request("req", vec![])).is_err());

        let mut bad_line = product_line("bosna", "a", 1);
        bad_line.line_id = "".into();
        assert!(store
            .save_demo_sale(request("req", vec![bad_line]))
            .is_err());

        let mut duplicate_line_id = product_line("bosna", "a", 1);
        duplicate_line_id.product_id = "bosna".into();
        let mut second = product_line("bosna", "a", 1);
        second.product_id = "bosna".into();
        assert!(store
            .save_demo_sale(request("req", vec![duplicate_line_id, second]))
            .is_err());

        let mut bad_catalog = product_line("bosna", "a", 1);
        bad_catalog.unit_price_cents += 1;
        assert!(store
            .save_demo_sale(request("req", vec![bad_catalog]))
            .is_err());

        let mut bad_extra = product_line("bosna", "a", 1);
        bad_extra.extras.push(LineExtra {
            id: "nicht-erlaubt".into(),
            name: "Nicht erlaubt".into(),
            price_cents: 100,
        });
        assert!(store
            .save_demo_sale(request("req", vec![bad_extra]))
            .is_err());

        let mut bad_vat = product_line("bosna", "a", 1);
        bad_vat.vat_rate += 1;
        assert!(store.save_demo_sale(request("req", vec![bad_vat])).is_err());

        // Ohne Zahlung ist ein neuer Verkauf ungültig.
        assert!(store
            .save_demo_sale(request("req", vec![product_line("bosna", "a", 1)]))
            .is_err());

        let mut zero_qty = product_line("bosna", "a", 1);
        zero_qty.quantity = 0;
        assert!(store
            .save_demo_sale(request("req", vec![zero_qty]))
            .is_err());

        let mut negative_qty = product_line("bosna", "a", 1);
        negative_qty.quantity = -2;
        assert!(store
            .save_demo_sale(request("req", vec![negative_qty]))
            .is_err());

        // Überlauf der Positions- und Gesamtsumme.
        let mut expensive = product_line("bosna", "a", MAX_QUANTITY);
        expensive.unit_price_cents = i64::MAX / 2;
        assert!(store
            .save_demo_sale(request("overflow-line", vec![expensive]))
            .is_err());
        let huge1 = SaleLine {
            product_id: "bosna".into(),
            name: "Bosna".into(),
            unit_price_cents: i64::MAX / 2,
            quantity: 1,
            line_id: "a".into(),
            extras: vec![],
            note: String::new(),
            vat_rate: 20,
        };
        let mut huge2 = huge1.clone();
        huge2.line_id = "b".into();
        assert!(store
            .save_demo_sale(request("overflow-total", vec![huge1, huge2]))
            .is_err());

        // Zu lange oder mit Leerzeichen umgebene Kennungen.
        assert!(store
            .save_demo_sale(request(
                &"x".repeat(MAX_REQUEST_ID_LEN + 1),
                vec![product_line("bosna", "a", 1)]
            ))
            .is_err());
        assert!(store
            .save_demo_sale(request(" req ", vec![product_line("bosna", "a", 1)]))
            .is_err());

        // Nichts davon darf gespeichert worden sein.
        let conn = Connection::open(&db.path).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn validates_discount_and_payments_strictly() {
        let db = TempDb::new("payments");
        let store = Store::open(&db.path).unwrap();

        let mut base = payable_request("req-discount", vec![product_line("bosna", "a", 1)]);
        let total = base.payments[0].amount_cents;

        let mut too_large = base.clone();
        too_large.request_id = "discount-too-large".into();
        too_large.discount_cents = total;
        too_large.payments = vec![cash(0, 0)];
        assert!(store.save_demo_sale(too_large).is_err());

        let mut negative_discount = base.clone();
        negative_discount.request_id = "discount-negative".into();
        negative_discount.discount_cents = -1;
        assert!(store.save_demo_sale(negative_discount).is_err());

        let invalid_payments = vec![
            ("no-payment", vec![]),
            (
                "card-unconfirmed",
                vec![Payment {
                    method: PaymentMethod::Card,
                    amount_cents: total,
                    tendered_cents: total,
                    confirmed: false,
                }],
            ),
            (
                "card-tendered-too-high",
                vec![Payment {
                    method: PaymentMethod::Card,
                    amount_cents: total,
                    tendered_cents: total + 1,
                    confirmed: true,
                }],
            ),
            ("cash-under-tendered", vec![cash(total, total - 1)]),
            ("zero-amount", vec![cash(0, 100)]),
            ("negative-amount", vec![cash(-1, 100)]),
            ("sum-too-high", vec![cash(total + 1, total + 1)]),
            ("sum-too-low", vec![cash(total - 1, total)]),
            (
                "two-cash",
                vec![cash(total / 2, total), cash(total - total / 2, total)],
            ),
            ("two-card", vec![card(total / 2), card(total - total / 2)]),
        ];
        for (id, payments) in invalid_payments {
            let mut req = base.clone();
            req.request_id = id.into();
            req.payments = payments;
            assert!(store.save_demo_sale(req).is_err(), "{id}");
        }
        let conn = Connection::open(&db.path).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);

        // Splitzahlung: Baranteil plus bestätigter Kartenanteil.
        let mut split = base.clone();
        split.request_id = "split".into();
        let cash_part = total / 2;
        let card_part = total - cash_part;
        split.payments = vec![cash(cash_part, cash_part + 150), card(card_part)];
        let result = store.save_demo_sale(split).unwrap();
        assert_eq!(result.total_cents, total);
        assert_eq!(result.change_cents, 150);
        let sales = store.list_sales().unwrap();
        assert_eq!(sales.len(), 1);
        assert_eq!(sales[0].payments.len(), 2);
        assert_eq!(sales[0].payments[0].method, PaymentMethod::Cash);
        assert_eq!(sales[0].payments[1].method, PaymentMethod::Card);
        assert_eq!(sales[0].change_cents, 150);

        // Eine reine bestätigte Kartenzahlung ist ebenfalls gültig.
        base.request_id = "card-only".into();
        base.payments = vec![card(total)];
        let card_sale = store.save_demo_sale(base).unwrap();
        assert_eq!(card_sale.change_cents, 0);
    }

    #[test]
    fn duplicate_request_is_idempotent_and_conflicts_are_rejected() {
        let db = TempDb::new("duplicate");
        let store = Store::open(&db.path).unwrap();

        let first = store.save_demo_sale(sample_request("req-dup")).unwrap();
        let second = store.save_demo_sale(sample_request("req-dup")).unwrap();
        assert_eq!(first, second);

        // Abweichende Positionen mit identischer request_id.
        let other_lines = payable_request("req-dup", vec![product_line("kaesekrainer", "l1", 1)]);
        let error = store.save_demo_sale(other_lines).unwrap_err();
        assert!(error.contains("anderen Bestellung") || error.contains("Zahlungssumme"));
        let malicious = sample_request("id\ngefälschter Eintrag");
        let error = store.save_demo_sale(malicious).unwrap_err();
        if !error.contains("Buchungs-ID") {
            assert!(!error.contains("gefälschter"));
        }

        // Abweichende Zahlungsart/Wechselgeld bei gleicher Bestellung.
        let mut other_payment = sample_request("req-dup");
        let total = other_payment.payments[0].amount_cents;
        other_payment.payments = vec![card(total)];
        assert!(store.save_demo_sale(other_payment).is_err());

        // Abweichende Notiz.
        let mut other_note = sample_request("req-dup");
        other_note.note = "anders".into();
        assert!(store.save_demo_sale(other_note).is_err());

        // Abweichender Name.
        let mut other_name = sample_request("req-dup");
        other_name.lines[0].name = "Käsekrainer Spezial".into();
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
        assert_eq!(retried.total_cents, sample_total());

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
            let second_req = payable_request(
                "req-persist-2",
                vec![product_line("leberkaes-semmel", "l1", 3)],
            );
            let second = store.save_demo_sale(second_req).unwrap();
            assert_eq!(first.sale_id, 1);
            assert_eq!(second.sale_id, 2);
            first
        };

        let store = Store::open(&db.path).unwrap();
        let replay = store
            .save_demo_sale(sample_request("req-persist-1"))
            .unwrap();
        assert_eq!(replay, saved_first);

        // Abweichende Daten auch nach Neustart abgelehnt.
        let mut changed = payable_request(
            "req-persist-2",
            vec![product_line("leberkaes-semmel", "l1", 4)],
        );
        changed.note = "geändert".into();
        assert!(store.save_demo_sale(changed).is_err());

        let conn = Connection::open(&db.path).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
        let payments: i64 = conn
            .query_row("SELECT COUNT(*) FROM payments", [], |r| r.get(0))
            .unwrap();
        assert_eq!(payments, 2);
        let vat_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM sale_vat", [], |r| r.get(0))
            .unwrap();
        assert!(vat_rows >= 1);
    }

    #[test]
    fn open_creates_missing_parent_directories() {
        let db = TempDb::new("nested");
        let nested_dir = db.path.with_extension("dir").join("sub");
        let nested_path = nested_dir.join("kasse.sqlite3");

        let store = Store::open(&nested_path).unwrap();
        let result = store.save_demo_sale(sample_request("req-nested")).unwrap();
        assert_eq!(result.total_cents, sample_total());

        let _ = fs::remove_dir_all(db.path.with_extension("dir"));
    }

    #[test]
    fn migrates_phase_one_database_losslessly_and_idempotently() {
        let db = TempDb::new("migration");
        let food = catalog::product("kaesekrainer").unwrap();
        let drink = catalog::product("radler").unwrap();
        let legacy_total = food.unit_price_cents * 2 + drink.unit_price_cents;
        {
            let conn = Connection::open(&db.path).unwrap();
            conn.execute_batch(MIGRATION_0001).unwrap();
            conn.execute(
                "INSERT INTO sales (request_id, created_at, is_demo_bar_sale, total_cents) \
                 VALUES ('legacy-req', '2026-01-01T10:00:00.000Z', 1, ?1)",
                params![legacy_total],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sale_lines \
                 (sale_id, line_index, product_id, name, unit_price_cents, quantity, line_total_cents) \
                 VALUES (1, 0, ?1, ?2, ?3, 2, ?4)",
                params![
                    food.product_id,
                    food.name,
                    food.unit_price_cents,
                    food.unit_price_cents * 2
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sale_lines \
                 (sale_id, line_index, product_id, name, unit_price_cents, quantity, line_total_cents) \
                 VALUES (1, 1, ?1, ?2, ?3, 1, ?3)",
                params![drink.product_id, drink.name, drink.unit_price_cents],
            )
            .unwrap();
        }
        let store = Store::open(&db.path).unwrap();
        let sales = store.list_sales().unwrap();
        assert_eq!(sales.len(), 1);
        assert_eq!(sales[0].request_id, "legacy-req");
        assert_eq!(sales[0].total_cents, legacy_total);
        assert_eq!(sales[0].lines.len(), 2);
        assert_eq!(sales[0].lines[0].line_id, "legacy-0");
        assert_eq!(sales[0].payments.len(), 1);
        assert_eq!(sales[0].payments[0].method, PaymentMethod::Cash);
        assert_eq!(sales[0].payments[0].amount_cents, legacy_total);
        assert_eq!(
            sales[0]
                .vat_breakdown
                .iter()
                .map(|row| row.gross_cents)
                .sum::<i64>(),
            legacy_total
        );
        assert_eq!(sales[0].vat_breakdown.len(), 2);
        drop(store);

        // Wiederholtes Öffnen darf weder Daten noch Zahlungen duplizieren.
        let store = Store::open(&db.path).unwrap();
        let sales = store.list_sales().unwrap();
        assert_eq!(sales.len(), 1);
        assert_eq!(sales[0].payments.len(), 1);
        // Neuer Verkauf setzt die Autoincrement-Reihenfolge fort.
        let next = store
            .save_demo_sale(sample_request("after-migration"))
            .unwrap();
        assert!(next.sale_id > 1);
        // Alter Journalrequest wird mit der migrierten Buchung abgeglichen.
        let legacy_json = serde_json::json!({
            "requestId": "legacy-req",
            "lines": [
                {
                    "productId": food.product_id,
                    "name": food.name,
                    "unitPriceCents": food.unit_price_cents,
                    "quantity": 2
                },
                {
                    "productId": drink.product_id,
                    "name": drink.name,
                    "unitPriceCents": drink.unit_price_cents,
                    "quantity": 1
                }
            ]
        });
        let legacy = parse_journal_request(&legacy_json.to_string()).unwrap();
        let result = store.status(&legacy).unwrap().unwrap();
        assert_eq!(result.sale_id, 1);
        assert_eq!(result.total_cents, legacy_total);
        assert_eq!(result.change_cents, 0);
    }

    #[test]
    fn parks_multiple_named_orders_and_resumes_after_restart() {
        let db = TempDb::new("parked");
        let extra_product = catalog::product("bosna").unwrap();
        let mut extra_line = SaleLine {
            product_id: extra_product.product_id,
            name: extra_product.name,
            unit_price_cents: extra_product.unit_price_cents,
            quantity: 1,
            line_id: "bosna-1".into(),
            extras: Vec::new(),
            note: "mit extra scharf".into(),
            vat_rate: extra_product.vat_rate,
        };
        // Ein konfiguriertes Extra verwenden, falls der Katalog eines enthält.
        if let Some(extra) = extra_product.extras.first() {
            extra_line.extras.push(extra.clone());
        }
        let first = ParkedOrder {
            id: "park-1".into(),
            name: "Tisch Fenster".into(),
            lines: vec![product_line("kaesekrainer", "k1", 2)],
            note: "ohne Senf".into(),
            discount_cents: 50,
        };
        let second = ParkedOrder {
            id: "park-2".into(),
            name: "Mitnahme".into(),
            lines: vec![extra_line.clone()],
            note: String::new(),
            discount_cents: 0,
        };
        {
            let store = Store::open(&db.path).unwrap();
            store.park_order(&first).unwrap();
            store.park_order(&second).unwrap();
            // Laden löscht nicht.
            assert_eq!(
                store.get_parked_order("park-1").unwrap(),
                Some(first.clone())
            );
            assert_eq!(store.list_parked_orders().unwrap().len(), 2);
        }

        let store = Store::open(&db.path).unwrap();
        assert_eq!(store.list_parked_orders().unwrap().len(), 2);
        let loaded = store.get_parked_order("park-2").unwrap().unwrap();
        assert_eq!(loaded, second);
        assert_eq!(loaded.lines[0].note, "mit extra scharf");
        assert_eq!(loaded.lines[0].extras, extra_line.extras);

        // Aktualisierung derselben Park-ID ersetzt die Details.
        let mut updated = first.clone();
        updated.name = "Tisch Fenster neu".into();
        updated.note = "mit Ketchup".into();
        updated.lines[0].quantity = 3;
        store.park_order(&updated).unwrap();
        assert_eq!(store.get_parked_order("park-1").unwrap().unwrap(), updated);
        assert_eq!(store.list_parked_orders().unwrap().len(), 2);

        // Verkauf mit Park-ID entfernt sie erst mit erfolgreichem Verkauf.
        let total = (updated.lines[0].unit_price_cents * updated.lines[0].quantity)
            - updated.discount_cents;
        let mut req = request("sale-from-park", updated.lines.clone());
        req.note = updated.note.clone();
        req.discount_cents = updated.discount_cents;
        req.parked_order_id = Some("park-1".into());
        req.payments = vec![cash(total, total)];

        // Fehlerhafte Zahlung lässt die Parkbestellung bestehen.
        let mut broken = req.clone();
        broken.request_id = "sale-from-park-bad".into();
        broken.payments = vec![cash(total - 1, total)];
        assert!(store.save_demo_sale(broken).is_err());
        assert!(store.get_parked_order("park-1").unwrap().is_some());

        let sold = store.save_demo_sale(req.clone()).unwrap();
        assert!(store.get_parked_order("park-1").unwrap().is_none());
        assert_eq!(sold.total_cents, total);

        // Identischer Wiederholungsversuch ist idempotent.
        assert_eq!(store.save_demo_sale(req).unwrap(), sold);

        // Eine neue Buchung mit derselben Park-ID wird abgelehnt.
        let mut again = store
            .get_parked_order("park-2")
            .unwrap()
            .map(|order| {
                let line = &order.lines[0];
                let total = (line.unit_price_cents
                    + line
                        .extras
                        .iter()
                        .map(|extra| extra.price_cents)
                        .sum::<i64>())
                    * line.quantity
                    - order.discount_cents;
                let mut r = request("sale-from-park-2", order.lines.clone());
                r.note = order.note.clone();
                r.discount_cents = order.discount_cents;
                r.parked_order_id = Some("park-2".into());
                r.payments = vec![cash(total, total)];
                r
            })
            .unwrap();
        store.save_demo_sale(again.clone()).unwrap();
        again.request_id = "sale-from-park-2-again".into();
        again.parked_order_id = Some("park-2".into());
        assert!(store.save_demo_sale(again).is_err());

        // Auch eine neu angelegte Park-ID mit bereits verkaufter Kennung bleibt gesperrt.
        let mut repeated = updated;
        repeated.id = "park-1".into();
        assert!(store.park_order(&repeated).is_err());
        assert!(store.get_parked_order("park-1").unwrap().is_none());
        let mut retry = request("sale-from-park-reused", repeated.lines.clone());
        retry.note = repeated.note.clone();
        retry.discount_cents = repeated.discount_cents;
        retry.parked_order_id = Some("park-1".into());
        let total = (repeated.lines[0].unit_price_cents * repeated.lines[0].quantity)
            - repeated.discount_cents;
        retry.payments = vec![cash(total, total)];
        assert!(store.save_demo_sale(retry).is_err());
    }

    #[test]
    fn mixed_vat_and_discount_remainder_are_cent_accurate() {
        // Reine Rechenprüfung unabhängig vom aktuellen Kataloginhalt.
        let lines = vec![
            SaleLine {
                product_id: "a".into(),
                name: "A".into(),
                unit_price_cents: 100,
                quantity: 1,
                line_id: "a".into(),
                extras: vec![],
                note: String::new(),
                vat_rate: 10,
            },
            SaleLine {
                product_id: "b".into(),
                name: "B".into(),
                unit_price_cents: 100,
                quantity: 1,
                line_id: "b".into(),
                extras: vec![],
                note: String::new(),
                vat_rate: 20,
            },
            SaleLine {
                product_id: "c".into(),
                name: "C".into(),
                unit_price_cents: 100,
                quantity: 1,
                line_id: "c".into(),
                extras: vec![],
                note: String::new(),
                vat_rate: 20,
            },
        ];
        // 1 Cent Rabatt auf drei gleiche Positionen: Restcent trifft Index 0.
        let discounts = allocate_discount(&[100, 100, 100], 300, 1).unwrap();
        assert_eq!(discounts, vec![1, 0, 0]);

        // 2 Cent auf 100/100/100: Restcents treffen Index 0 und 1.
        let discounts = allocate_discount(&[100, 100, 100], 300, 2).unwrap();
        assert_eq!(discounts, vec![1, 1, 0]);

        // Unterschiedliche Reste: 5 Cent auf 200/100 (Rest 2/3 vs 1/3).
        let discounts = allocate_discount(&[200, 100], 300, 5).unwrap();
        // floor: 3 (Rest 1/3), 1 (Rest 2/3) -> Restcent an Index 1.
        assert_eq!(discounts, vec![3, 2]);

        // Gemischte Sätze mit Rabatt und kaufmännischer Rundung.
        let validated = calculate_order(&lines, "Test", 7).unwrap();
        assert_eq!(
            validated
                .lines
                .iter()
                .map(|l| l.discount_cents)
                .sum::<i64>(),
            7
        );
        assert_eq!(validated.total_cents, 293);
        let by_rate: Vec<(i64, i64, i64, i64)> = validated
            .vat_breakdown
            .iter()
            .map(|row| (row.vat_rate, row.gross_cents, row.net_cents, row.vat_cents))
            .collect();
        // Rabatt 7 auf 100/100/100: 3 (Index 0), 2 (Index 1), 2 (Index 2).
        // 10 %: Brutto 97 -> USt 97*10/110 = 8,818 -> 9, Netto 88.
        // 20 %: Brutto 196 -> USt 196*20/120 = 32,666 -> 33, Netto 163.
        assert_eq!(by_rate, vec![(10, 97, 88, 9), (20, 196, 163, 33)]);
        assert_eq!(contained_vat(100, 10).unwrap(), 9);
        assert_eq!(contained_vat(100, 20).unwrap(), 17);
        // Kaufmännische Rundung exakt bei 0,5 Cent: 55 * 10 / 110 = 5,0.
        assert_eq!(contained_vat(55, 10).unwrap(), 5);
        // 45 Cent * 10 / 110 = 4,0909 -> 4.
        assert_eq!(contained_vat(45, 10).unwrap(), 4);

        // End-to-End mit zwei unterschiedlichen Katalogprodukten, sofern der
        // Katalog gemischte Steuersätze enthält.
        let db = TempDb::new("mixed-vat");
        let store = Store::open(&db.path).unwrap();
        let mut food = product_line("kaesekrainer", "f", 2);
        let mut drink = product_line("radler", "d", 1);
        if let Some(extras) = catalog::product("kaesekrainer").map(|p| p.extras) {
            if let Some(extra) = extras.first() {
                food.extras.push(extra.clone());
            }
        }
        if let Some(extras) = catalog::product("radler").map(|p| p.extras) {
            if let Some(extra) = extras.first() {
                drink.extras.push(extra.clone());
            }
        }
        let gross = (food.unit_price_cents
            + food.extras.iter().map(|e| e.price_cents).sum::<i64>())
            * food.quantity
            + (drink.unit_price_cents + drink.extras.iter().map(|e| e.price_cents).sum::<i64>())
                * drink.quantity;
        let discount = 7.min(gross - 1);
        let expected_total = gross - discount;
        let mut req = request("mixed", vec![food, drink]);
        req.discount_cents = discount;
        req.payments = vec![cash(expected_total, expected_total)];
        let result = store.save_demo_sale(req).unwrap();
        assert_eq!(result.total_cents, expected_total);
        let sales = store.list_sales().unwrap();
        assert_eq!(
            sales[0]
                .vat_breakdown
                .iter()
                .map(|row| row.gross_cents)
                .sum::<i64>(),
            expected_total
        );
        assert_eq!(
            sales[0].lines.iter().map(|l| l.discount_cents).sum::<i64>(),
            discount
        );
    }

    #[test]
    fn reversal_creates_linked_negative_booking_and_preserves_original() {
        let db = TempDb::new("reversal");
        let store = Store::open(&db.path).unwrap();
        let mut req = payable_request(
            "sale-1",
            vec![
                product_line("kaesekrainer", "l1", 2),
                product_line("radler", "l2", 1),
            ],
        );
        let gross: i64 = req
            .lines
            .iter()
            .map(|l| l.unit_price_cents * l.quantity)
            .sum();
        let discount = 50;
        let total = gross - discount;
        req.discount_cents = discount;
        req.note = "mit alles".into();
        req.lines[0].note = "gut".into();
        let cash_part = total / 2;
        let card_part = total - cash_part;
        req.payments = vec![cash(cash_part, cash_part + 300), card(card_part)];
        let sale = store.save_demo_sale(req.clone()).unwrap();
        assert_eq!(sale.total_cents, total);
        assert_eq!(sale.change_cents, 300);

        let before = store.list_sales().unwrap();
        let original = &before[0];

        let reverse_request = ReverseSaleRequest {
            request_id: "rev-1".into(),
            sale_id: sale.sale_id,
            reason: "Kunde hat reklamiert".into(),
        };
        let reversal = store.reverse_sale(&reverse_request).unwrap();
        assert_eq!(reversal.sale_id, sale.sale_id + 1);
        assert_eq!(reversal.total_cents, -total);
        assert_eq!(reversal.change_cents, -300);

        let after = store.list_sales().unwrap();
        assert_eq!(after.len(), 2);
        let original_after = &after[0];
        assert_eq!(original_after.total_cents, original.total_cents);
        assert_eq!(original_after.lines, original.lines);
        assert_eq!(original_after.payments, original.payments);
        assert_eq!(original_after.vat_breakdown, original.vat_breakdown);
        assert!(original_after.is_reversed);
        assert_eq!(original_after.reversed_by_sale_id, Some(reversal.sale_id));

        let storno = &after[1];
        assert!(storno.is_reversal);
        assert_eq!(storno.reversal_of_sale_id, Some(sale.sale_id));
        assert_eq!(
            storno.reversal_reason.as_deref(),
            Some("Kunde hat reklamiert")
        );
        assert_eq!(storno.total_cents, -total);
        assert_eq!(storno.discount_cents, -discount);
        assert_eq!(storno.change_cents, -300);
        assert!(!storno.is_reversed);
        assert_eq!(storno.lines.len(), 2);
        assert!(storno
            .lines
            .iter()
            .all(|l| l.gross_cents < 0 && l.discounted_gross_cents < 0));
        assert_eq!(
            storno
                .lines
                .iter()
                .map(|l| l.discounted_gross_cents)
                .sum::<i64>(),
            -total
        );
        assert_eq!(storno.payments.len(), 2);
        assert_eq!(storno.payments[0].amount_cents, -cash_part);
        assert_eq!(storno.payments[0].tendered_cents, -(cash_part + 300));
        assert_eq!(storno.payments[1].amount_cents, -card_part);
        assert_eq!(
            storno
                .vat_breakdown
                .iter()
                .map(|v| v.gross_cents)
                .sum::<i64>(),
            -total
        );

        // Wiederholung mit derselben Buchungs-ID ist idempotent.
        assert_eq!(store.reverse_sale(&reverse_request).unwrap(), reversal);
        // Andere Buchungs-ID für denselben Verkauf wird abgelehnt.
        let second = ReverseSaleRequest {
            request_id: "rev-2".into(),
            sale_id: sale.sale_id,
            reason: "nochmal".into(),
        };
        assert!(store.reverse_sale(&second).is_err());
        // Ein Storno kann nicht storniert werden.
        let reverse_reversal = ReverseSaleRequest {
            request_id: "rev-3".into(),
            sale_id: reversal.sale_id,
            reason: "falsch".into(),
        };
        assert!(store.reverse_sale(&reverse_reversal).is_err());
        // Fremde Buchungs-ID darf nicht als Storno wiederverwendet werden.
        let conflicting = ReverseSaleRequest {
            request_id: "sale-1".into(),
            sale_id: sale.sale_id,
            reason: "anderer Grund".into(),
        };
        assert!(store.reverse_sale(&conflicting).is_err());
        // Unbekannter Verkauf und leere Begründung werden abgelehnt.
        assert!(store
            .reverse_sale(&ReverseSaleRequest {
                request_id: "rev-unknown".into(),
                sale_id: 999,
                reason: "test".into(),
            })
            .is_err());
        assert!(store
            .reverse_sale(&ReverseSaleRequest {
                request_id: "rev-empty".into(),
                sale_id: sale.sale_id,
                reason: "   ".into(),
            })
            .is_err());

        // Genau zwei Verkäufe (Original + Storno) bleiben gespeichert.
        let conn = Connection::open(&db.path).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }
}
