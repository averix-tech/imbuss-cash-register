//! Lokale, offline nutzbare SQLite-Verkaufsablage für Imbuss.
//!
//! Speichert Verkäufe, Zahlungen, USt-Aufschlüsselung, Parkbestellungen und
//! Stornierungen atomar. Jede Buchung trägt eine eindeutige `request_id`; ein
//! erneuter Aufruf mit identischen vollständigen Daten liefert dasselbe
//! Ergebnis, ein abweichender Aufruf mit derselben `request_id` wird abgelehnt.

use crate::catalog;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::collections::HashMap;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

const MIGRATION_0001: &str = include_str!("../migrations/0001_init.sql");
const MIGRATION_0002: &str = include_str!("../migrations/0002_orders_payments.sql");
const MIGRATION_0003: &str = include_str!("../migrations/0003_integrity.sql");
const MIGRATION_0005: &str = include_str!("../migrations/0005_catalog.sql");
const MIGRATION_0006: &str = include_str!("../migrations/0006_integrity.sql");
const MIGRATION_0007: &str = include_str!("../migrations/0007_operations.sql");
const MIGRATION_0010: &str = include_str!("../migrations/0010_button_art.sql");
/// Aktuelle Schemaversion (`PRAGMA user_version`).
pub const SCHEMA_VERSION: i64 = 18;

mod fiscal;
pub(crate) use fiscal::CardPinStatus;
#[cfg(test)]
pub(crate) use fiscal::{test_card, test_card_activity, test_time, test_without_pin};
mod operations;
pub mod staff;
pub mod time;
pub(crate) use operations::check_journal_complete;
#[cfg(test)]
pub use operations::CashMovementKind;
use operations::JournalKind;
pub use operations::{
    vienna_day_bounds, CashMovementRequest, CloseShiftRequest, DailyReport, OpenShiftRequest,
    ReceiptBusiness, SalesQuery, Settings, Shift, ShiftsPage, NO_OPEN_SHIFT,
};

/// Meldung für Datenbanken einer neueren Programmversion. Solche Dateien
/// werden weder migriert noch beschrieben, damit unbekannte Daten erhalten bleiben.
pub const NEWER_SCHEMA: &str = "Die Verkaufsdaten stammen von einer neueren Programmversion. \
Bitte die neuere Version der Kasse verwenden; die Daten bleiben unverändert.";

/// Lehnt unbekannte höhere Schemaversionen vor jedem Schreibzugriff ab.
pub(crate) fn ensure_known_schema(conn: &Connection) -> Result<i64, String> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| format!("Schemaversion konnte nicht gelesen werden: {e}"))?;
    if version > SCHEMA_VERSION
        || (version >= 9
            && (!table_has_column(conn, "ledger_generation", "generation")?
                || !table_has_column(conn, "receipt_profiles", "first_sale_id")?
                || !table_has_column(conn, "journal_entries", "tip_cents")?
                || !table_has_column(conn, "pending_movement", "payload")?
                || !table_has_column(conn, "fiscal_state", "config")?
                || !table_has_column(conn, "fiscal_receipts", "receipt")?
                || !table_has_column(conn, "fiscal_events", "event")?
                || !table_has_column(conn, "payments", "tip_cents")?))
        || (version >= 18 && !table_has_column(conn, "payments", "currency")?)
        || (version >= 17 && !table_has_column(conn, "sale_lines", "bundle_instance")?)
        || (version >= 16 && !table_has_column(conn, "shift_cash_counts", "quantity")?)
        || (version >= 15 && !table_has_column(conn, "sale_lines", "category_label")?)
        || (version >= 14 && !table_has_column(conn, "drawer_openings", "outcome")?)
        || (version >= 13 && !table_has_column(conn, "time_entries", "at")?)
        || (version >= 12 && !table_has_column(conn, "sales", "employee_id")?)
        || (version >= 11 && !table_has_column(conn, "settings", "value")?)
        || (version >= 10 && !table_has_column(conn, "catalog_products", "button_art")?)
    {
        return Err(NEWER_SCHEMA.into());
    }
    Ok(version)
}

/// Erhöht den Generationszähler innerhalb der laufenden Schreibtransaktion.
fn bump_generation(tx: &Connection) -> Result<(), String> {
    let updated = tx
        .execute(
            "UPDATE ledger_generation SET generation = generation + 1 WHERE slot = 1",
            [],
        )
        .map_err(|e| format!("Datenstand konnte nicht fortgeschrieben werden: {e}"))?;
    if updated != 1 {
        return Err("Datenstand der Verkaufsdatei fehlt.".into());
    }
    Ok(())
}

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
/// Höchstanzahl Originalverkäufe je Verlaufsseite.
pub const SALES_PAGE_SIZE: usize = 30;

/// Erstattungsstatus einer Zahlung: keine Erstattung (Verkauf oder Bar-Storno).
const REFUND_NONE: &str = "none";
/// Kartenerstattung gebucht, Terminalerstattung noch nicht bestätigt.
const REFUND_OPEN: &str = "open";
/// Migrierte Kartenerstattung, deren Terminalstatus ungeklärt ist.
const REFUND_UNKNOWN: &str = "unknown";
/// Kartenerstattung am Terminal bestätigt; Zeitpunkt ist gespeichert.
const REFUND_CONFIRMED: &str = "confirmed";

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_name: Option<String>,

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
    #[serde(with = "catalog::rate")]
    pub vat_rate: i64,
}

/// Gemeinsamer Bestellentwurf für Parken und Kassieren.
#[cfg(test)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign: Option<operations::ForeignCash>,
    pub method: PaymentMethod,
    pub amount_cents: i64,
    pub tendered_cents: i64,
    #[serde(default)]
    pub tip_cents: i64,
    pub confirmed: bool,
}

/// Anfrage zum Speichern eines Verkaufs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_id: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_id: Option<String>,
    pub request_id: String,
    pub sale_id: i64,
    pub reason: String,
}

/// Aufschlüsselung der enthaltenen Umsatzsteuer je Steuersatz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatBreakdown {
    #[serde(with = "catalog::rate")]
    pub vat_rate: i64,
    pub gross_cents: i64,
    pub net_cents: i64,
    pub vat_cents: i64,
}

/// Gespeicherte Position inklusive Preis-, Rabatt- und Bruttobetrag nach Rabatt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleLineRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_name: Option<String>,

    pub line_id: String,
    pub product_id: String,
    pub name: String,
    pub unit_price_cents: i64,
    pub quantity: i64,
    pub extras: Vec<LineExtra>,
    pub note: String,
    #[serde(with = "catalog::rate")]
    pub vat_rate: i64,
    pub gross_cents: i64,
    pub discount_cents: i64,
    pub discounted_gross_cents: i64,
}

/// Gespeicherter Zahlungsanteil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign: Option<operations::ForeignCash>,
    pub method: PaymentMethod,
    pub amount_cents: i64,
    pub tendered_cents: i64,
    #[serde(default)]
    pub tip_cents: i64,
    pub confirmed: bool,
    pub change_cents: i64,
}

/// Gegenbuchung eines Originals für die Anzeige unabhängig von der Seite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReversalInfo {
    pub fiscal_number: Option<String>,
    pub sale_id: i64,
    pub created_at: String,
    pub total_cents: i64,
    pub reason: String,
    pub card_refund_cents: i64,
    pub card_refund_confirmed: bool,
}

/// Seitenweise Verkaufsliste mit stabiler ID-Paginierung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesPage {
    pub sales: Vec<SaleRecord>,
    pub has_more: bool,
}

/// Vollständiger Verkaufsdatensatz für die Oberfläche.
///
/// `is_demo_bar_sale` kennzeichnet den steuerlichen Barumsatz (alle positiven
/// Verkäufe inklusive Karte und Split), nicht die Zahlungsart oder den
/// tatsächlichen Bargeldfluss. Diese stehen in `payments`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleRecord {
    pub employee_id: Option<String>,
    pub employee_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<crate::payments::State>,
    pub fiscal: Option<serde_json::Value>,
    pub business: ReceiptBusiness,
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
    pub reversal: Option<ReversalInfo>,
    pub lines: Vec<SaleLineRecord>,
    pub payments: Vec<PaymentRecord>,
    pub vat_breakdown: Vec<VatBreakdown>,
}

/// Thread-sichere Verkaufsablage auf Basis einer lokalen SQLite-Datei.
pub struct Store {
    conn: Mutex<Connection>,
    /// Stornos nur in offener Schicht (Kassenbetrieb). Direkte Ablagezugriffe
    /// in Werkzeugen und Tests dürfen ohne Schicht buchen.
    shifts_required: bool,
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
        // Vor jedem schreibenden Schritt (WAL, Schema, Migration) prüfen.
        ensure_known_schema(&conn)?;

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
        operations::check_journal_complete(&conn)?;
        fiscal::verify(&conn)?;

        Ok(Store {
            conn: Mutex::new(conn),
            shifts_required: false,
        })
    }

    /// Verlangt ab jetzt eine offene Schicht für Stornos (Kassenbetrieb).
    pub fn require_shifts(&mut self) {
        self.shifts_required = true;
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
        operations::ensure_request_unused(&conn, &validated.request_id)?;
        Self::check_catalog(&conn, &validated)?;
        Self::check_parked_available(&conn, &validated)?;
        Ok(None)
    }

    /// Sucht eine bereits gespeicherte Buchung zur `request_id`. Vor einer
    /// Bestätigung werden alle gespeicherten abgeleiteten Werte aus dem
    /// Verkaufssnapshot neu berechnet; Abweichungen sperren die Buchung.
    fn lookup(conn: &Connection, validated: &ValidatedSale) -> Result<Option<SaleResult>, String> {
        let Some(stored) = load_sale_header_by_request(conn, &validated.request_id)? else {
            return Ok(None);
        };
        if stored.is_reversal {
            return Err("Diese Buchungs-ID gehört zu einem anderen Vorgang.".into());
        }
        let verified = verify_original_sale(conn, &stored)?;

        let lines_match = verified.lines.len() == validated.order.lines.len()
            && verified
                .lines
                .iter()
                .zip(&validated.order.lines)
                .all(|(stored, current)| {
                    stored.line == current.line
                        && stored.gross_cents == current.gross_cents
                        && stored.discount_cents == current.discount_cents
                        && stored.discounted_gross_cents == current.discounted_gross_cents
                });
        let payments_match = verified.payments.len() == validated.payments.len()
            && verified
                .payments
                .iter()
                .zip(&validated.payments)
                .all(|(stored, current)| {
                    stored.foreign == current.foreign
                        && stored.method == current.method
                        && stored.amount_cents == current.amount_cents
                        && stored.tendered_cents == current.tendered_cents
                        && stored.tip_cents == current.tip_cents
                        && stored.confirmed == current.confirmed
                });

        if staff::sale_employee(conn, stored.id)?.0 == validated.employee_id
            && lines_match
            && payments_match
            && verified.vat == validated.order.vat_breakdown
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

    /// Neue Positionen müssen dem aktiven Katalog entsprechen. Unveränderte
    /// Positionen der tatsächlich gespeicherten Parkbestellung behalten ihre
    /// ursprünglichen Konditionen. Bereits gebuchte Verkäufe werden vorher
    /// über [`Store::lookup`] unabhängig vom Katalog erkannt.
    fn check_catalog(conn: &Connection, validated: &ValidatedSale) -> Result<(), String> {
        operations::check_currency_settings(conn, &validated.payments)?;
        let snapshot = match &validated.parked_order_id {
            Some(id) => load_parked_lines(conn, id)?,
            None => Vec::new(),
        };
        let lines: Vec<SaleLine> = validated
            .order
            .lines
            .iter()
            .map(|line| line.line.clone())
            .collect();
        catalog::check_lines(conn, &lines, &snapshot)
    }

    /// Gibt an, ob bereits Verkäufe, Parkbestellungen oder Katalogänderungen
    /// gespeichert sind. Leere Reste eines abgebrochenen Erststarts zählen nicht.
    pub fn has_records(&self) -> Result<bool, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sales) OR EXISTS(SELECT 1 FROM parked_orders) \
             OR EXISTS(SELECT 1 FROM catalog_meta WHERE revision > 1) OR EXISTS(SELECT 1 FROM ledger_generation WHERE generation > 0)",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("Datenbestand konnte nicht geprüft werden: {e}"))
    }

    /// Liefert den gespeicherten Artikelkatalog.
    pub fn get_catalog(&self) -> Result<catalog::Catalog, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        catalog::load(&conn)
    }

    /// Speichert den vollständigen Katalog atomar mit Revisionsprüfung.
    /// Verkäufe, Zahlungen und Parkbestellungen bleiben unverändert.
    #[cfg(test)]
    pub fn save_catalog(&self, catalog: catalog::Catalog) -> Result<catalog::Catalog, String> {
        self.save_catalog_once(&uuid::Uuid::new_v4().to_string(), catalog)
    }

    fn catalog_replay(
        db: &Connection,
        id: &str,
        payload: &str,
    ) -> Result<Option<catalog::Catalog>, String> {
        validate_request_id(id)?;
        let stored: Option<(String, String)> = db
            .query_row(
                "SELECT payload,result FROM catalog_requests WHERE request_id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("Sortimentsanfrage konnte nicht geprüft werden: {e}"))?;
        match stored {
            None => Ok(None),
            Some((original, result)) if original == payload => serde_json::from_str(&result)
                .map(Some)
                .map_err(|_| "Gespeicherte Sortimentsbestätigung ist ungültig.".into()),
            Some(_) => Err("Buchungs-ID bereits vergeben.".into()),
        }
    }

    pub fn replayed_catalog(
        &self,
        id: &str,
        catalog: &catalog::Catalog,
    ) -> Result<Option<catalog::Catalog>, String> {
        let db = self.lock()?;
        Self::catalog_replay(
            &db,
            id,
            &serde_json::to_string(catalog).map_err(|e| e.to_string())?,
        )
    }

    pub fn save_catalog_once(
        &self,
        id: &str,
        catalog: catalog::Catalog,
    ) -> Result<catalog::Catalog, String> {
        let payload = serde_json::to_string(&catalog).map_err(|e| e.to_string())?;
        self.write_once(
            |tx| Self::catalog_replay(tx, id, &payload),
            |tx| {
                operations::ensure_request_unused(tx, id)?;
                Self::check_catalog_columns(tx)?;
                let saved = catalog::replace(tx, catalog)?;
                let result = serde_json::to_string(&saved).map_err(|e| e.to_string())?;
                tx.execute(
                    "INSERT INTO catalog_requests(request_id,payload,result) VALUES (?,?,?)",
                    params![id, payload, result],
                )
                .map_err(|e| format!("Sortiment konnte nicht bestätigt werden: {e}"))?;
                Ok(saved)
            },
        )
    }

    fn check_catalog_columns(tx: &Connection) -> Result<(), String> {
        // Der Katalog wird komplett ersetzt. Auch bei einer gleich nummerierten
        // Schema-Erweiterung dürfen keine unbekannten Spalten verloren gehen.
        for (table, count) in [
            ("catalog_products", 13),
            ("catalog_bundles", 10),
            ("catalog_bundle_items", 6),
            ("catalog_categories", 3),
            ("catalog_extras", 5),
        ] {
            let columns: i64 = tx
                .query_row("SELECT count(*) FROM pragma_table_info(?1)", [table], |r| {
                    r.get(0)
                })
                .map_err(|_| NEWER_SCHEMA)?;
            if columns != count {
                return Err(NEWER_SCHEMA.into());
            }
        }
        Ok(())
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
        operations::ensure_request_unused(&tx, &validated.request_id)?;
        Self::check_catalog(&tx, &validated)?;
        Self::check_parked_available(&tx, &validated)?;

        tx.execute(
            "INSERT INTO sales \
             (request_id, created_at, is_demo_bar_sale, total_cents, note, discount_cents, \
              change_cents, parked_order_id, is_reversal, reversal_of_sale_id, reversal_reason,employee_id,employee_name) \
             VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?7, ?2, ?3, ?4, ?5, ?6, 0, NULL, NULL,?8,?9)",
            params![
                validated.request_id,
                validated.order.total_cents,
                validated.order.note,
                validated.order.discount_cents,
                validated.change_cents,
                validated.parked_order_id.as_deref(),
                // Steuerlicher Barumsatz (§ 131b BAO): Bar, Karte und Split.
                true,validated.employee_id,staff::snapshot(&tx,validated.employee_id.as_deref())?,
            ],
        )
        .map_err(|e| format!("Bestellung konnte nicht gespeichert werden: {e}"))?;

        let sale_id = tx.last_insert_rowid();

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_lines \
                     (sale_id, line_index, line_id, product_id, name, unit_price_cents, quantity, \
                      extras_json, note, vat_permille, line_total_cents, discount_cents, discounted_gross_cents,category_id,category_label,bundle_id,bundle_instance,bundle_name,open_price) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, (SELECT category_id FROM catalog_products WHERE product_id=?4),
                          COALESCE((SELECT c.label FROM catalog_products p JOIN catalog_categories c ON p.category_id=c.id WHERE p.product_id=?4),'Ohne Warengruppe'),?14,?15,?16,COALESCE((SELECT open_price FROM catalog_products WHERE product_id=?4),0))",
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
                    line.line.bundle_id,
                    line.line.bundle_instance,
                    line.line.bundle_name,
                ])
                .map_err(|e| format!("Position konnte nicht gespeichert werden: {e}"))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO payments \
                     (sale_id, payment_index, method, amount_cents, tendered_cents, confirmed, change_cents, tip_cents,currency,foreign_units,rate_10000) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,?9,?10,?11)",
                )
                .map_err(|e| format!("Zahlungen konnten nicht vorbereitet werden: {e}"))?;

            for (index, payment) in validated.payments.iter().enumerate() {
                let change_cents = match payment.method {
                    PaymentMethod::Cash => {
                        payment.tendered_cents - payment.amount_cents - payment.tip_cents
                    }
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
                    payment.tip_cents,
                    payment.foreign.as_ref().map(|f| &f.currency),
                    payment.foreign.as_ref().map(|f| f.units),
                    payment.foreign.as_ref().map(|f| f.rate),
                ])
                .map_err(|e| format!("Zahlung konnte nicht gespeichert werden: {e}"))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_vat (sale_id, vat_permille, gross_cents, net_cents, vat_cents) \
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

        // Der Baranteil ist Umsatz. Das Journal erfasst zusätzlich das Trinkgeld.
        let cash_cents = validated
            .payments
            .iter()
            .filter(|payment| payment.method == PaymentMethod::Cash)
            .try_fold(0i64, |sum, payment| sum.checked_add(payment.amount_cents))
            .ok_or_else(|| "Baranteil läuft über.".to_string())?;
        operations::journal_sale(
            &tx,
            JournalKind::Sale,
            sale_id,
            validated.order.total_cents,
            cash_cents,
        )?;

        fiscal::book(&tx, sale_id)?;
        bump_generation(&tx)?;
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
        // Nur die tatsächlich unter dieser ID gespeicherten Positionen dürfen
        // ihre ursprünglichen Konditionen behalten.
        let snapshot = load_parked_lines(&tx, &order.id)?;
        catalog::check_lines(&tx, &order.lines, &snapshot)?;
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
                      extras_json, note, vat_permille,bundle_id,bundle_instance,bundle_name) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,?11,?12,?13)",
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
                    line.bundle_id,
                    line.bundle_instance,
                    line.bundle_name,
                ])
                .map_err(|e| format!("Parkposition konnte nicht gespeichert werden: {e}"))?;
            }
        }

        bump_generation(&tx)?;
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
    ///
    /// Vorläufig für bestehende Aufrufer erhalten; neue Oberflächen verwenden
    /// [`Store::list_sales_page`].
    #[cfg(test)]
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
        let reversals: HashMap<i64, SaleHeader> = headers
            .iter()
            .filter(|header| header.is_reversal)
            .filter_map(|header| {
                header
                    .reversal_of_sale_id
                    .map(|original| (original, header.clone()))
            })
            .collect();

        let mut records = Vec::with_capacity(headers.len());
        for header in headers {
            let reversal = reversals.get(&header.id).cloned();
            records.push(build_sale_record(&conn, header, reversal)?);
        }
        Ok(records)
    }

    /// Bucht einen Verkauf einmalig und nachvollziehbar als Storno zurück.
    ///
    /// Das Original wird vorher vollständig aus seinem Snapshot nachgerechnet;
    /// inkonsistente Daten sperren das Storno. Der Baranteil wird sofort als
    /// ausgezahlt gespiegelt. Ein Kartenanteil wird als eigenständige, offene
    /// Kartenerstattung mit exaktem Betrag gespeichert und erst über
    /// [`Store::confirm_card_refund`] bestätigt.
    pub fn reverse_sale(&self, request: &ReverseSaleRequest) -> Result<SaleResult, String> {
        validate_request_id(&request.request_id)?;
        let reason = request.reason.trim();
        validate_visible_text(reason, MAX_REASON_LEN, "Stornogrund")?;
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

        if let Some(existing) = load_sale_header_by_request(&tx, &request.request_id)? {
            if existing.is_reversal
                && existing.reversal_of_sale_id == Some(request.sale_id)
                && staff::sale_employee(&tx, existing.id)?.0 == request.employee_id
                && existing.reversal_reason.as_deref() == Some(reason)
            {
                let verified = verify_reversal_sale(&tx, &existing)?;
                return Ok(SaleResult {
                    request_id: request.request_id.clone(),
                    sale_id: verified.header.id,
                    total_cents: verified.header.total_cents,
                    change_cents: verified.header.change_cents,
                });
            }
            return Err("Diese Buchungs-ID gehört zu einem anderen Vorgang.".into());
        }

        operations::ensure_request_unused(&tx, &request.request_id)?;
        let Some(original_header) = load_sale_header_by_id(&tx, request.sale_id)? else {
            return Err("Verkauf nicht gefunden.".into());
        };
        if original_header.is_reversal {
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
        if self.shifts_required && operations::open_shift_id(&tx)?.is_none() {
            return Err(NO_OPEN_SHIFT.into());
        }
        let original = verify_original_sale(&tx, &original_header)?;

        let neg = |value: i64| -> Result<i64, String> {
            value
                .checked_neg()
                .ok_or_else(|| "Stornobetrag läuft über.".to_string())
        };
        let neg_total = neg(original.header.total_cents)?;
        let neg_change = neg(original.header.change_cents)?;
        let neg_discount = neg(original.header.discount_cents)?;

        // Negative Gegenbuchung des steuerlichen Barumsatzes.
        tx.execute(
            "INSERT INTO sales \
             (request_id, created_at, is_demo_bar_sale, total_cents, note, discount_cents, \
              change_cents, parked_order_id, is_reversal, reversal_of_sale_id, reversal_reason,employee_id,employee_name) \
             VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 1, ?2, '', ?3, ?4, NULL, 1, ?5, ?6,?7,?8)",
            params![
                request.request_id,
                neg_total,
                neg_discount,
                neg_change,
                request.sale_id,
                reason,request.employee_id,staff::snapshot(&tx,request.employee_id.as_deref())?
            ],
        )
        .map_err(|e| format!("Storno konnte nicht gespeichert werden: {e}"))?;
        let reversal_id = tx.last_insert_rowid();

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_lines \
                     (sale_id, line_index, line_id, product_id, name, unit_price_cents, quantity, \
                      extras_json, note, vat_permille, line_total_cents, discount_cents, discounted_gross_cents,category_id,category_label,bundle_id,bundle_instance,bundle_name,open_price) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, (SELECT category_id FROM sale_lines WHERE sale_id=?14 AND line_index=?2),
                          (SELECT category_label FROM sale_lines WHERE sale_id=?14 AND line_index=?2),?15,?16,?17,(SELECT open_price FROM sale_lines WHERE sale_id=?14 AND line_index=?2))",
                )
                .map_err(|e| format!("Stornopositionen konnten nicht vorbereitet werden: {e}"))?;
            for (index, stored) in original.lines.iter().enumerate() {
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
                    request.sale_id,
                    stored.line.bundle_id,
                    stored.line.bundle_instance,
                    stored.line.bundle_name,
                ])
                .map_err(|e| format!("Stornoposition konnte nicht gespeichert werden: {e}"))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO payments \
                     (sale_id, payment_index, method, amount_cents, tendered_cents, confirmed, \
                      change_cents, refund_status, refund_confirmed_at, tip_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)",
                )
                .map_err(|e| format!("Stornozahlungen konnten nicht vorbereitet werden: {e}"))?;
            for (index, payment) in original.payments.iter().enumerate() {
                // Bargeld wird an der Kasse sofort ausgezahlt. Die Kartenerstattung
                // erfolgt extern und bleibt bis zur Bestätigung offen.
                let (confirmed, refund_status) = match payment.method {
                    PaymentMethod::Cash => (1, REFUND_NONE),
                    PaymentMethod::Card => (0, REFUND_OPEN),
                };
                stmt.execute(params![
                    reversal_id,
                    index as i64,
                    payment.method.as_str(),
                    neg(payment.amount_cents)?,
                    neg(payment.tendered_cents)?,
                    confirmed,
                    neg(payment.change_cents)?,
                    refund_status,
                    neg(payment.tip_cents)?,
                ])
                .map_err(|e| format!("Stornozahlung konnte nicht gespeichert werden: {e}"))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO sale_vat (sale_id, vat_permille, gross_cents, net_cents, vat_cents) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(|e| format!("Storno-USt konnte nicht vorbereitet werden: {e}"))?;
            for vat_row in &original.vat {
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

        // Ausgezahlter Baranteil verlässt die Lade der aktuellen Schicht.
        let cash_cents = original
            .payments
            .iter()
            .filter(|payment| payment.method == PaymentMethod::Cash)
            .try_fold(0i64, |sum, payment| sum.checked_sub(payment.amount_cents))
            .ok_or_else(|| "Stornobetrag läuft über.".to_string())?;
        operations::journal_sale(
            &tx,
            JournalKind::Reversal,
            reversal_id,
            neg_total,
            cash_cents,
        )?;

        fiscal::book(&tx, reversal_id)?;
        bump_generation(&tx)?;
        tx.commit()
            .map_err(|e| format!("Transaktion konnte nicht abgeschlossen werden: {e}"))?;
        Ok(SaleResult {
            request_id: request.request_id.clone(),
            sale_id: reversal_id,
            total_cents: neg_total,
            change_cents: neg_change,
        })
    }

    /// Bestätigt die extern am Terminal durchgeführte Kartenerstattung einer
    /// gültigen Gegenbuchung. Idempotent: eine bereits bestätigte Erstattung
    /// bleibt mit ihrem ursprünglichen Zeitpunkt unverändert. Das Original wird
    /// nicht verändert.
    pub fn confirm_card_refund(&self, reversal_sale_id: i64) -> Result<(), String> {
        if reversal_sale_id <= 0 {
            return Err("Ungültige Gegenbuchung.".into());
        }
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Transaktion konnte nicht gestartet werden: {e}"))?;
        let Some(header) = load_sale_header_by_id(&tx, reversal_sale_id)? else {
            return Err("Gegenbuchung nicht gefunden.".into());
        };
        if !header.is_reversal {
            return Err("Nur Gegenbuchungen haben eine Kartenerstattung.".into());
        }
        let verified = verify_reversal_sale(&tx, &header)?;
        let Some(card) = verified
            .payments
            .iter()
            .find(|payment| payment.method == PaymentMethod::Card)
        else {
            return Err("Diese Gegenbuchung enthält keine Kartenerstattung.".into());
        };
        if card.refund_status == REFUND_CONFIRMED {
            return Ok(());
        }
        let updated = tx
            .execute(
                "UPDATE payments SET confirmed = 1, refund_status = ?2, \
                 refund_confirmed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE sale_id = ?1 AND method = 'card' AND confirmed = 0 \
                 AND refund_status IN ('open', 'unknown') AND refund_confirmed_at IS NULL",
                params![reversal_sale_id, REFUND_CONFIRMED],
            )
            .map_err(|e| format!("Kartenerstattung konnte nicht bestätigt werden: {e}"))?;
        if updated != 1 {
            return Err("Kartenerstattung konnte nicht bestätigt werden.".into());
        }
        // Reine Bestätigung: kein zweiter Umsatz und keine Bargeldbewegung.
        operations::journal_sale(
            &tx,
            JournalKind::CardRefund,
            reversal_sale_id,
            card.amount_cents,
            0,
        )?;
        verify_reversal_sale(&tx, &header)?;
        bump_generation(&tx)?;
        tx.commit()
            .map_err(|e| format!("Transaktion konnte nicht abgeschlossen werden: {e}"))?;
        Ok(())
    }

    /// Verwirft eine unbezahlte Parkbestellung ohne Buchung. Verkäufe bleiben
    /// unberührt. Eine bereits entfernte Parkbestellung gilt als verworfen.
    pub fn discard_parked_order(&self, id: &str) -> Result<(), String> {
        validate_parked_id(id)?;
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Transaktion konnte nicht gestartet werden: {e}"))?;
        tx.execute(
            "DELETE FROM parked_order_lines WHERE parked_id = ?1",
            params![id],
        )
        .map_err(|e| format!("Parkbestellung konnte nicht verworfen werden: {e}"))?;
        tx.execute("DELETE FROM parked_orders WHERE id = ?1", params![id])
            .map_err(|e| format!("Parkbestellung konnte nicht verworfen werden: {e}"))?;
        bump_generation(&tx)?;
        tx.commit()
            .map_err(|e| format!("Transaktion konnte nicht abgeschlossen werden: {e}"))?;
        Ok(())
    }

    /// Liefert höchstens [`SALES_PAGE_SIZE`] Originalverkäufe, neueste zuerst.
    /// `before_id` setzt die Seite stabil vor dieser Verkaufs-ID fort. Die
    /// Gegenbuchung eines Originals wird unabhängig von der Seite aufgelöst.
    pub fn list_sales_page(&self, before_id: Option<i64>) -> Result<SalesPage, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt")?;
        let before = before_id.unwrap_or(i64::MAX);
        let mut headers: Vec<SaleHeader> = {
            let mut stmt = conn
                .prepare(
                    "SELECT id, request_id, created_at, is_demo_bar_sale, total_cents, note, \
                     discount_cents, change_cents, parked_order_id, is_reversal, \
                     reversal_of_sale_id, reversal_reason \
                     FROM sales WHERE is_reversal = 0 AND id < ?1 ORDER BY id DESC LIMIT ?2",
                )
                .map_err(|e| format!("Verkäufe konnten nicht gelesen werden: {e}"))?;
            let rows = stmt
                .query_map(
                    params![before, (SALES_PAGE_SIZE + 1) as i64],
                    SaleHeader::from_row,
                )
                .map_err(|e| format!("Verkäufe konnten nicht gelesen werden: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Verkäufe konnten nicht gelesen werden: {e}"))?;
            rows
        };
        let has_more = headers.len() > SALES_PAGE_SIZE;
        headers.truncate(SALES_PAGE_SIZE);
        let mut sales = Vec::with_capacity(headers.len());
        for header in headers {
            let reversal_header: Option<SaleHeader> = conn
                .query_row(
                    "SELECT id, request_id, created_at, is_demo_bar_sale, total_cents, note, \
                     discount_cents, change_cents, parked_order_id, is_reversal, \
                     reversal_of_sale_id, reversal_reason \
                     FROM sales WHERE reversal_of_sale_id = ?1",
                    params![header.id],
                    SaleHeader::from_row,
                )
                .optional()
                .map_err(|e| format!("Stornostatus konnte nicht gelesen werden: {e}"))?;
            sales.push(build_sale_record(&conn, header, reversal_header)?);
        }
        Ok(SalesPage { sales, has_more })
    }
}

#[derive(Clone)]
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
    foreign: Option<operations::ForeignCash>,
    method: PaymentMethod,
    amount_cents: i64,
    tendered_cents: i64,
    tip_cents: i64,
    confirmed: bool,
    change_cents: i64,
    refund_status: String,
    refund_confirmed_at: Option<String>,
}

fn load_sale_lines(conn: &Connection, sale_id: i64) -> Result<Vec<StoredSaleLine>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT line_id, product_id, name, unit_price_cents, quantity, extras_json, note, \
             vat_permille, line_total_cents, discount_cents, discounted_gross_cents,bundle_id,bundle_instance,bundle_name \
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
                row.get::<_, Option<String>>(11)?,
                row.get::<_, Option<String>>(12)?,
                row.get::<_, Option<String>>(13)?,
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
        bundle_id,
        bundle_instance,
        bundle_name,
    ) in rows
    {
        let extras: Vec<LineExtra> = serde_json::from_str(&extras_json)
            .map_err(|_| "Gespeicherte Extras sind ungültig.".to_string())?;
        lines.push(StoredSaleLine {
            line: SaleLine {
                bundle_id,
                bundle_instance,
                bundle_name,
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
            "SELECT method, amount_cents, tendered_cents, confirmed, change_cents, \
             refund_status, refund_confirmed_at, tip_cents,currency,foreign_units,rate_10000 \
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
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<i64>>(9)?,
                row.get::<_, Option<i64>>(10)?,
            ))
        })
        .map_err(|e| format!("Zahlungen konnten nicht gelesen werden: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Zahlungen konnten nicht gelesen werden: {e}"))?;
    let mut payments = Vec::with_capacity(rows.len());
    for (
        method,
        amount_cents,
        tendered_cents,
        confirmed,
        change_cents,
        refund_status,
        refund_confirmed_at,
        tip_cents,
        currency,
        units,
        rate,
    ) in rows
    {
        let foreign = match (currency, units, rate) {
            (None, None, None) => None,
            (Some(currency), Some(units), Some(rate)) => Some(operations::ForeignCash {
                currency,
                units,
                rate,
            }),
            _ => return Err("Unvollständige Fremdwährungsdaten.".into()),
        };
        payments.push(StoredPayment {
            foreign,
            method: PaymentMethod::from_db(&method)?,
            amount_cents,
            tendered_cents,
            tip_cents,
            confirmed: confirmed != 0,
            change_cents,
            refund_status,
            refund_confirmed_at,
        });
    }
    Ok(payments)
}

fn load_sale_vat(conn: &Connection, sale_id: i64) -> Result<Vec<VatBreakdown>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT vat_permille, gross_cents, net_cents, vat_cents \
             FROM sale_vat WHERE sale_id = ?1 ORDER BY vat_permille ASC",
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

fn load_sale_header_by_id(conn: &Connection, sale_id: i64) -> Result<Option<SaleHeader>, String> {
    conn.query_row(
        "SELECT id, request_id, created_at, is_demo_bar_sale, total_cents, note, \
         discount_cents, change_cents, parked_order_id, is_reversal, \
         reversal_of_sale_id, reversal_reason \
         FROM sales WHERE id = ?1",
        params![sale_id],
        SaleHeader::from_row,
    )
    .optional()
    .map_err(|e| format!("Verkauf konnte nicht gelesen werden: {e}"))
}

fn load_sale_header_by_request(
    conn: &Connection,
    request_id: &str,
) -> Result<Option<SaleHeader>, String> {
    conn.query_row(
        "SELECT id, request_id, created_at, is_demo_bar_sale, total_cents, note, \
         discount_cents, change_cents, parked_order_id, is_reversal, \
         reversal_of_sale_id, reversal_reason \
         FROM sales WHERE request_id = ?1",
        params![request_id],
        SaleHeader::from_row,
    )
    .optional()
    .map_err(|e| format!("Bestellung konnte nicht geprüft werden: {e}"))
}

struct VerifiedSale {
    header: SaleHeader,
    lines: Vec<StoredSaleLine>,
    payments: Vec<StoredPayment>,
    vat: Vec<VatBreakdown>,
}

fn verify_original_sale(conn: &Connection, header: &SaleHeader) -> Result<VerifiedSale, String> {
    if header.is_reversal
        || header.reversal_of_sale_id.is_some()
        || header.reversal_reason.is_some()
    {
        return Err("Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into());
    }
    if header.total_cents <= 0
        || header.discount_cents < 0
        || header.change_cents < 0
        || !header.is_demo_bar_sale
        || header.created_at.trim().is_empty()
    {
        return Err("Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into());
    }
    let lines = load_sale_lines(conn, header.id)?;
    if lines.is_empty() {
        return Err("Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into());
    }
    let snapshot_lines: Vec<SaleLine> = lines.iter().map(|line| line.line.clone()).collect();
    let recomputed = calculate_order(&snapshot_lines, &header.note, header.discount_cents)
        .map_err(|_| {
            "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".to_string()
        })?;
    if recomputed.total_cents != header.total_cents {
        return Err("Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into());
    }
    for (stored, calculated) in lines.iter().zip(&recomputed.lines) {
        if stored.gross_cents != calculated.gross_cents
            || stored.discount_cents != calculated.discount_cents
            || stored.discounted_gross_cents != calculated.discounted_gross_cents
        {
            return Err(
                "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into(),
            );
        }
    }
    let vat = load_sale_vat(conn, header.id)?;
    if vat != recomputed.vat_breakdown {
        return Err("Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into());
    }
    let payments = load_sale_payments(conn, header.id)?;
    if payments.is_empty() || payments.len() > 2 {
        return Err("Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into());
    }
    let mut seen_cash = false;
    let mut seen_card = false;
    let mut sum: i64 = 0;
    let mut change_sum: i64 = 0;
    for payment in &payments {
        operations::check_foreign(
            payment.foreign.as_ref(),
            payment.method,
            payment.tendered_cents,
        )?;
        if payment.amount_cents <= 0
            || payment.amount_cents > MAX_TOTAL_CENTS
            || !payment.confirmed
            || payment.refund_status != REFUND_NONE
            || payment.refund_confirmed_at.is_some()
        {
            return Err(
                "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into(),
            );
        }
        match payment.method {
            PaymentMethod::Cash => {
                if seen_cash
                    || payment.tendered_cents < payment.amount_cents
                    || payment.tendered_cents > MAX_TOTAL_CENTS
                    || payment.tip_cents < 0
                    || payment.tip_cents > payment.tendered_cents - payment.amount_cents
                {
                    return Err(
                        "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into(),
                    );
                }
                seen_cash = true;
                let expected_change = payment
                    .tendered_cents
                    .checked_sub(payment.amount_cents)
                    .and_then(|n| n.checked_sub(payment.tip_cents))
                    .ok_or_else(|| {
                        "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt."
                            .to_string()
                    })?;
                if payment.change_cents != expected_change {
                    return Err(
                        "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into(),
                    );
                }
                change_sum = change_sum.checked_add(expected_change).ok_or_else(|| {
                    "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".to_string()
                })?;
            }
            PaymentMethod::Card => {
                if seen_card
                    || payment.tendered_cents != payment.amount_cents
                    || payment.tip_cents != 0
                    || payment.change_cents != 0
                {
                    return Err(
                        "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into(),
                    );
                }
                seen_card = true;
            }
        }
        sum = sum.checked_add(payment.amount_cents).ok_or_else(|| {
            "Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".to_string()
        })?;
    }
    if sum != header.total_cents || change_sum != header.change_cents {
        return Err("Gespeicherter Verkauf ist inkonsistent und für Buchungen gesperrt.".into());
    }
    operations::check_record(
        conn,
        VerifiedSale {
            header: header.clone(),
            lines,
            payments,
            vat,
        },
    )
}

fn verify_reversal_sale(conn: &Connection, header: &SaleHeader) -> Result<VerifiedSale, String> {
    if !header.is_reversal || !header.is_demo_bar_sale {
        return Err(
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
        );
    }
    if header.parked_order_id.is_some() || header.total_cents >= 0 || !header.note.is_empty() {
        return Err(
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
        );
    }
    let Some(original_id) = header.reversal_of_sale_id else {
        return Err(
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
        );
    };
    if original_id <= 0 || original_id == header.id {
        return Err(
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
        );
    }
    let reason = header.reversal_reason.as_deref().ok_or_else(|| {
        "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".to_string()
    })?;
    validate_note(reason, MAX_REASON_LEN, "Stornogrund").map_err(|_| {
        "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".to_string()
    })?;
    // Alte Gegenbuchungen konnten unsichtbare Gründe enthalten. Der Originaltext
    // bleibt erhalten. Bei neuen Stornos ist sichtbarer Text zwingend.
    let original_header = load_sale_header_by_id(conn, original_id)?.ok_or_else(|| {
        "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".to_string()
    })?;
    let original = verify_original_sale(conn, &original_header).map_err(|_| {
        "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".to_string()
    })?;
    let neg = |value: i64| -> Result<i64, String> {
        value.checked_neg().ok_or_else(|| {
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".to_string()
        })
    };
    if header.total_cents != neg(original.header.total_cents)?
        || header.discount_cents != neg(original.header.discount_cents)?
        || header.change_cents != neg(original.header.change_cents)?
        || header.created_at.trim().is_empty()
    {
        return Err(
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
        );
    }
    let lines = load_sale_lines(conn, header.id)?;
    if lines.len() != original.lines.len() {
        return Err(
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
        );
    }
    for (reversal, source) in lines.iter().zip(&original.lines) {
        if reversal.line != source.line
            || reversal.gross_cents != neg(source.gross_cents)?
            || reversal.discount_cents != neg(source.discount_cents)?
            || reversal.discounted_gross_cents != neg(source.discounted_gross_cents)?
        {
            return Err(
                "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
            );
        }
    }
    let vat = load_sale_vat(conn, header.id)?;
    if vat.len() != original.vat.len() {
        return Err(
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
        );
    }
    for (reversal, source) in vat.iter().zip(&original.vat) {
        if reversal.vat_rate != source.vat_rate
            || reversal.gross_cents != neg(source.gross_cents)?
            || reversal.net_cents != neg(source.net_cents)?
            || reversal.vat_cents != neg(source.vat_cents)?
        {
            return Err(
                "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
            );
        }
    }
    let payments = load_sale_payments(conn, header.id)?;
    if payments.len() != original.payments.len() {
        return Err(
            "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
        );
    }
    for (reversal, source) in payments.iter().zip(&original.payments) {
        if reversal.foreign.is_some()
            || reversal.method != source.method
            || reversal.amount_cents != neg(source.amount_cents)?
            || reversal.tendered_cents != neg(source.tendered_cents)?
            || reversal.tip_cents != neg(source.tip_cents)?
            || reversal.change_cents != neg(source.change_cents)?
        {
            return Err(
                "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into(),
            );
        }
        match reversal.method {
            PaymentMethod::Cash => {
                if !reversal.confirmed
                    || reversal.refund_status != REFUND_NONE
                    || reversal.refund_confirmed_at.is_some()
                {
                    return Err(
                        "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt."
                            .into(),
                    );
                }
            }
            PaymentMethod::Card => {
                match reversal.refund_status.as_str() {
                    REFUND_CONFIRMED => {
                        if !reversal.confirmed
                            || reversal
                                .refund_confirmed_at
                                .as_deref()
                                .is_none_or(|value| value.trim().is_empty())
                        {
                            return Err("Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into());
                        }
                    }
                    REFUND_OPEN | REFUND_UNKNOWN => {
                        if reversal.confirmed || reversal.refund_confirmed_at.is_some() {
                            return Err("Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt.".into());
                        }
                    }
                    _ => return Err(
                        "Gespeicherte Gegenbuchung ist inkonsistent und für Buchungen gesperrt."
                            .into(),
                    ),
                }
            }
        }
    }
    operations::check_record(
        conn,
        VerifiedSale {
            header: header.clone(),
            lines,
            payments,
            vat,
        },
    )
}

/// Baut den Anzeige-Datensatz eines Verkaufs inklusive optionaler Gegenbuchung.
fn build_sale_record(
    conn: &Connection,
    header: SaleHeader,
    reversal_header: Option<SaleHeader>,
) -> Result<SaleRecord, String> {
    let verified = if header.is_reversal {
        verify_reversal_sale(conn, &header)?
    } else {
        verify_original_sale(conn, &header)?
    };
    let lines = verified
        .lines
        .into_iter()
        .map(|stored| SaleLineRecord {
            bundle_id: stored.line.bundle_id,
            bundle_instance: stored.line.bundle_instance,
            bundle_name: stored.line.bundle_name,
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
    let payments = verified
        .payments
        .into_iter()
        .map(|payment| PaymentRecord {
            foreign: payment.foreign,
            method: payment.method,
            amount_cents: payment.amount_cents,
            tendered_cents: payment.tendered_cents,
            tip_cents: payment.tip_cents,
            confirmed: payment.confirmed,
            change_cents: payment.change_cents,
        })
        .collect();
    let vat_breakdown = verified.vat;
    let reversal = match &reversal_header {
        Some(reversal) => Some(reversal_info(conn, reversal)?),
        None => None,
    };
    let reversed_by_sale_id = reversal_header.as_ref().map(|reversal| reversal.id);
    let (employee_id, employee_name) = staff::sale_employee(conn, header.id)?;
    Ok(SaleRecord {
        employee_id,
        employee_name,
        terminal: None,
        fiscal: fiscal::sale_receipt(conn, header.id)?,
        business: operations::receipt_business(conn, header.id)?,
        is_reversed: reversed_by_sale_id.is_some(),
        reversed_by_sale_id,
        sale_id: header.id,
        request_id: header.request_id,
        created_at: verified.header.created_at,
        is_demo_bar_sale: header.is_demo_bar_sale,
        note: header.note,
        discount_cents: header.discount_cents,
        total_cents: header.total_cents,
        change_cents: header.change_cents,
        parked_order_id: header.parked_order_id,
        is_reversal: header.is_reversal,
        reversal_of_sale_id: header.reversal_of_sale_id,
        reversal_reason: header.reversal_reason,
        reversal,
        lines,
        payments,
        vat_breakdown,
    })
}

/// Zusammenfassung einer Gegenbuchung. `card_refund_cents` ist der positive
/// Erstattungsbetrag; bestätigt ist er nur mit gespeichertem Zeitpunkt.
fn reversal_info(conn: &Connection, reversal: &SaleHeader) -> Result<ReversalInfo, String> {
    let verified = verify_reversal_sale(conn, reversal)?;
    let payments = verified.payments;
    let mut card_refund_cents: i64 = 0;
    let mut card_refund_confirmed = false;
    for payment in payments
        .iter()
        .filter(|payment| payment.method == PaymentMethod::Card)
    {
        card_refund_cents = payment
            .amount_cents
            .checked_neg()
            .ok_or_else(|| "Kartenerstattung ist ungültig.".to_string())?;
        card_refund_confirmed = payment.refund_status == REFUND_CONFIRMED
            && payment.confirmed
            && payment.refund_confirmed_at.is_some();
    }
    Ok(ReversalInfo {
        fiscal_number: conn
            .query_row(
                "SELECT CAST(number AS TEXT) FROM fiscal_receipts WHERE sale_id=?",
                [reversal.id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?,
        sale_id: reversal.id,
        created_at: verified.header.created_at,
        total_cents: reversal.total_cents,
        reason: reversal
            .reversal_reason
            .clone()
            .filter(|r| r.chars().any(is_visible_char))
            .unwrap_or_else(|| "Altbestand ohne sichtbaren Stornogrund".into()),
        card_refund_cents,
        card_refund_confirmed,
    })
}

fn load_parked_lines(conn: &Connection, parked_id: &str) -> Result<Vec<SaleLine>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT line_id, product_id, name, unit_price_cents, quantity, extras_json, note, vat_permille,bundle_id,bundle_instance,bundle_name \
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
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
            ))
        })
        .map_err(|e| format!("Parkpositionen konnten nicht gelesen werden: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Parkpositionen konnten nicht gelesen werden: {e}"))?;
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
        bundle_id,
        bundle_instance,
        bundle_name,
    ) in rows
    {
        let extras: Vec<LineExtra> = serde_json::from_str(&extras_json)
            .map_err(|_| "Gespeicherte Extras sind ungültig.".to_string())?;
        lines.push(SaleLine {
            bundle_id,
            bundle_instance,
            bundle_name,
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

/// Liest eine Journalanfrage. Nur die vollständige, eindeutige alte
/// Phase-1-Form mit exakt `requestId`, `lines` und den vier ursprünglichen
/// Positionsfeldern wird verlustfrei überführt. Jede andere Anfrage muss die
/// vollständige moderne Struktur einschließlich ausdrücklichem `parkedOrderId`
/// (JSON-null oder gültige Park-ID) haben, sonst wird sie gesperrt.
pub fn parse_journal_request(json: &str) -> Result<SaleRequest, String> {
    parse_stored_request(json, "Gespeicherte Journalanfrage", true)
}

/// Liest eine gespeicherte Zahlungsreservierung mit derselben strikten
/// Strukturprüfung wie moderne Journalanfragen. Eine Phase-1-Ausnahme gibt
/// es hier nicht, weil Reservierungen erst mit Zahlungsdaten entstanden sind.
pub fn parse_reservation_request(json: &str) -> Result<SaleRequest, String> {
    parse_stored_request(json, "Gespeicherte Reservierung", false)
}

/// Prüft die Struktur einer modernen gespeicherten Anfrage, bevor serde
/// fehlende Felder still mit Standardwerten auffüllen kann. `tipCents` darf
/// fehlen, weil Phase-2-Zahlungen es noch nicht kannten.
fn check_stored_structure(
    object: &serde_json::Map<String, serde_json::Value>,
    label: &str,
) -> Result<(), String> {
    let invalid = || format!("{label} ist ungültig.");
    let incomplete = || format!("{label} ist unvollständig.");
    let missing_payments = || format!("{label} enthält keine Zahlungsdaten.");

    match object.get("requestId") {
        Some(serde_json::Value::String(_)) => {}
        Some(_) => return Err(invalid()),
        None => return Err(incomplete()),
    }
    let payments = match object.get("payments") {
        None | Some(serde_json::Value::Null) => return Err(missing_payments()),
        Some(serde_json::Value::Array(items)) if items.is_empty() => return Err(missing_payments()),
        Some(serde_json::Value::Array(items)) => items,
        Some(_) => return Err(invalid()),
    };
    for payment in payments {
        let fields = payment.as_object().ok_or_else(invalid)?;
        if !["method", "amountCents", "tenderedCents", "confirmed"]
            .iter()
            .all(|key| fields.contains_key(*key))
        {
            return Err(format!("{label} enthält unvollständige Zahlungsdaten."));
        }
        if fields
            .get("tipCents")
            .is_some_and(serde_json::Value::is_null)
        {
            return Err(invalid());
        }
    }
    if !object.contains_key("discountCents") || !object.contains_key("note") {
        return Err(incomplete());
    }
    let lines = match object.get("lines") {
        Some(serde_json::Value::Array(items)) if !items.is_empty() => items,
        Some(serde_json::Value::Array(_)) | None => return Err(incomplete()),
        Some(_) => return Err(invalid()),
    };
    for line in lines {
        let fields = line.as_object().ok_or_else(invalid)?;
        if ![
            "productId",
            "name",
            "unitPriceCents",
            "quantity",
            "lineId",
            "vatRate",
            "extras",
            "note",
        ]
        .iter()
        .all(|key| fields.contains_key(*key))
        {
            return Err(format!("{label} enthält unvollständige Positionen."));
        }
    }
    match object.get("parkedOrderId") {
        None => Err(format!("{label} enthält keine Parkreferenz.")),
        Some(serde_json::Value::Null) => Ok(()),
        Some(serde_json::Value::String(id)) => validate_parked_id(id)
            .map_err(|_| format!("{label} enthält eine ungültige Parkreferenz.")),
        Some(_) => Err(format!("{label} enthält eine ungültige Parkreferenz.")),
    }
}

fn parse_stored_request(
    json: &str,
    label: &str,
    allow_phase_one: bool,
) -> Result<SaleRequest, String> {
    let invalid = || format!("{label} ist ungültig.");
    let raw: serde_json::Value = serde_json::from_str(json).map_err(|_| invalid())?;
    let object = raw.as_object().ok_or_else(invalid)?;
    let raw_lines = object.get("lines").and_then(|value| value.as_array());
    let strict_legacy = allow_phase_one
        && object.len() == 2
        && object.contains_key("requestId")
        && raw_lines.is_some_and(|lines| {
            !lines.is_empty()
                && lines.iter().all(|line| {
                    line.as_object().is_some_and(|line_object| {
                        line_object.len() == 4
                            && line_object.contains_key("productId")
                            && line_object.contains_key("name")
                            && line_object.contains_key("unitPriceCents")
                            && line_object.contains_key("quantity")
                    })
                })
        });
    if !strict_legacy {
        check_stored_structure(object, label)?;
        // Aus dem Original lesen. Der Umweg über Value würde doppelte
        // Schlüssel wie zwei widersprüchliche Parkreferenzen verschlucken.
        return serde_json::from_str(json).map_err(|_| invalid());
    }

    let mut request: SaleRequest = serde_json::from_str(json).map_err(|_| invalid())?;
    let mut total_cents: i64 = 0;
    for (index, line) in request.lines.iter_mut().enumerate() {
        line.line_id = format!("legacy-{index}");
        line.vat_rate = catalog::legacy_vat_rate(&line.product_id);
        let line_gross = line
            .unit_price_cents
            .checked_mul(line.quantity)
            .ok_or_else(|| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
        total_cents = total_cents
            .checked_add(line_gross)
            .ok_or_else(|| "Gespeicherte Journalanfrage ist ungültig.".to_string())?;
    }
    if total_cents <= 0 {
        return Err("Gespeicherte Journalanfrage ist ungültig.".to_string());
    }
    request.note = String::new();
    request.discount_cents = 0;
    request.parked_order_id = None;
    request.payments = vec![Payment {
        foreign: None,
        method: PaymentMethod::Cash,
        amount_cents: total_cents,
        tendered_cents: total_cents,
        tip_cents: 0,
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

pub(crate) fn migrate_database(conn: &mut Connection) -> Result<(), String> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| format!("Schemaversion konnte nicht gelesen werden: {e}"))?;
    if version >= SCHEMA_VERSION {
        return Ok(());
    }

    conn.pragma_update(None, "foreign_keys", "OFF")
        .map_err(|e| format!("foreign_keys konnten nicht umgeschaltet werden: {e}"))?;
    let result = (|| -> Result<(), String> {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Migration konnte nicht gestartet werden: {e}"))?;
        // Bei Schema 9 nur die Symbolspalte hinzufügen. Eine erneute Übernahme
        // alter Verkäufe (0007) würde die Journalnummern weiterzählen.
        if version < 9 {
            migrate_through_v9(&tx)?;
        }
        // Tastensymbol vor der Erstbefüllung, die die Spalte bereits schreibt.
        if !table_has_column(&tx, "catalog_products", "button_art")? {
            tx.execute_batch(MIGRATION_0010)
                .map_err(|e| format!("Tastensymbole konnten nicht migriert werden: {e}"))?;
        }
        #[cfg(test)]
        tests::migration_step("symbolspalte-angelegt", &tx)?;

        if version < 11 {
            tx.execute_batch(include_str!("../migrations/0011_settings.sql"))
                .map_err(|e| format!("Einstellungen konnten nicht angelegt werden: {e}"))?;
        }
        if version < 12 && !table_has_column(&tx, "sales", "employee_id")? {
            tx.execute_batch(include_str!("../migrations/0012_employees.sql"))
                .map_err(|e| format!("Mitarbeiter konnten nicht angelegt werden: {e}"))?;
        }
        if version < 13 {
            tx.execute_batch(include_str!("../migrations/0013_time.sql"))
                .map_err(|e| format!("Zeitbuchungen konnten nicht angelegt werden: {e}"))?;
        }
        if version < 14 {
            tx.execute_batch(include_str!("../migrations/0014_drawer.sql"))
                .map_err(|e| format!("Ladenöffnungen konnten nicht angelegt werden: {e}"))?;
        }
        let add_categories =
            version < 15 && !table_has_column(&tx, "sale_lines", "category_label")?;
        if add_categories {
            tx.execute_batch(include_str!("../migrations/0015_categories.sql"))
                .map_err(|e| format!("Warengruppen konnten nicht ergänzt werden: {e}"))?;
        }
        if version < 16 {
            tx.execute_batch(include_str!("../migrations/0016_counts.sql"))
                .map_err(|e| format!("Münzlisten konnten nicht angelegt werden: {e}"))?;
        }
        if version < 17 && !table_has_column(&tx, "catalog_products", "open_price")? {
            tx.execute_batch(include_str!("../migrations/0017_offers.sql"))
                .map_err(|e| format!("Aktionen konnten nicht angelegt werden: {e}"))?;
        }
        if version < 18 && !table_has_column(&tx, "payments", "currency")? {
            tx.execute_batch(include_str!("../migrations/0018_currency.sql"))
                .map_err(|e| format!("Fremdwährungen konnten nicht angelegt werden: {e}"))?;
        }
        if version < 9 {
            catalog::seed_once(&tx)?;
        }
        // Für alte Bestände erst nach der einmaligen Katalogbefüllung zuordnen.
        if add_categories {
            tx.execute_batch(
                "UPDATE sale_lines SET category_id = (
                    SELECT category_id FROM catalog_products WHERE product_id=sale_lines.product_id
                 );
                 UPDATE sale_lines SET category_label = COALESCE(
                    (SELECT label FROM catalog_categories WHERE id=sale_lines.category_id), 'Ohne Warengruppe'
                 );",
            ).map_err(|e|format!("Warengruppen konnten nicht zugeordnet werden: {e}"))?;
        }
        tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))
            .map_err(|e| format!("Schemaversion konnte nicht gespeichert werden: {e}"))?;
        #[cfg(test)]
        tests::migration_step("vor-abschluss", &tx)?;
        tx.commit()
            .map_err(|e| format!("Migration konnte nicht abgeschlossen werden: {e}"))
    })();
    let restore = conn.pragma_update(None, "foreign_keys", "ON");
    result?;
    restore.map_err(|e| format!("foreign_keys konnten nicht aktiviert werden: {e}"))?;
    Ok(())
}

fn migrate_through_v9(tx: &Transaction<'_>) -> Result<(), String> {
    let legacy = !table_has_column(tx, "sales", "is_reversal")?;
    if legacy {
        tx.execute_batch(MIGRATION_0002)
            .map_err(|e| format!("Datenbankmigration konnte nicht angewendet werden: {e}"))?;
    }
    if !table_has_column(tx, "payments", "refund_status")? {
        tx.execute_batch(MIGRATION_0003)
            .map_err(|e| format!("Integritätsmigration konnte nicht angewendet werden: {e}"))?;
    }
    if !table_has_column(tx, "sale_vat", "vat_permille")? {
        tx.execute_batch(include_str!("../migrations/0004_rates.sql"))
            .map_err(|e| format!("Steuersätze konnten nicht migriert werden: {e}"))?;
    }
    if legacy {
        backfill_legacy_sales(tx)?;
    }
    tx.execute_batch(MIGRATION_0005)
        .map_err(|e| format!("Artikelkatalog konnte nicht angelegt werden: {e}"))?;
    tx.execute_batch(MIGRATION_0006)
        .map_err(|e| format!("Datenstand konnte nicht angelegt werden: {e}"))?;
    // Schichten und Buchungsjournal; Altbestand wird genau einmal übernommen.
    tx.execute_batch(MIGRATION_0007)
        .map_err(|e| format!("Buchungsjournal konnte nicht angelegt werden: {e}"))?;
    if !table_has_column(tx, "payments", "tip_cents")? {
        tx.execute_batch(
            "ALTER TABLE payments ADD COLUMN tip_cents INTEGER NOT NULL DEFAULT 0
            CHECK (tip_cents = 0 OR method = 'cash')",
        )
        .map_err(|e| format!("Trinkgeldmigration fehlgeschlagen: {e}"))?;
    }
    if !table_has_column(tx, "journal_entries", "tip_cents")? {
        tx.execute_batch(include_str!("../migrations/0008_tips.sql"))
            .map_err(|e| format!("Trinkgeldmigration fehlgeschlagen: {e}"))?;
    }
    tx.execute_batch(include_str!("../migrations/0009_fiscal.sql"))
        .map_err(|e| format!("RKSV-Migration fehlgeschlagen: {e}"))?;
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
            let rate = catalog::legacy_vat_rate(&product_id);
            tx.execute(
                "UPDATE sale_lines SET vat_permille = ?1 WHERE id = ?2",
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
                "INSERT INTO sale_vat (sale_id, vat_permille, gross_cents, net_cents, vat_cents) \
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
    employee_id: Option<String>,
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

/// Gleiche Unicode-Kategorien wie visibleText.ts, einschließlich leerer Füllzeichen.
pub(crate) fn is_visible_char(c: char) -> bool {
    static INVISIBLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"[\p{Z}\p{C}\p{M}\p{Default_Ignorable_Code_Point}\x{2800}]").unwrap()
    });
    !INVISIBLE.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Prüft Länge, verbotene Steuerzeichen und dass mindestens ein sichtbares
/// Zeichen enthalten ist. Werte nur aus Leerzeichen, Steuerzeichen,
/// unsichtbaren Formatzeichen (z. B. U+200B, U+FEFF, ZWJ) oder alleinstehenden
/// kombinierenden Zeichen werden abgelehnt.
fn validate_visible_text(value: &str, max_len: usize, label: &str) -> Result<(), String> {
    validate_note(value, max_len, label)?;
    if !value.chars().any(is_visible_char) {
        return Err(format!("{label} muss sichtbaren Text enthalten"));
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
    if line.vat_rate < 0 || line.vat_rate > 1000 {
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
    if gross_cents < 0 || !(0..=1000).contains(&vat_rate) {
        return Err("USt-Betrag ist ungültig.".into());
    }
    if vat_rate == 0 || gross_cents == 0 {
        return Ok(0);
    }
    // Kaufmännische Rundung: floor((2 * brutto * satz + nenner) / (2 * nenner)).
    let numerator = (gross_cents as i128) * (vat_rate as i128);
    let denominator = 1000i128 + (vat_rate as i128);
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

fn validate_parked_id(id: &str) -> Result<(), String> {
    if !id.chars().any(is_visible_char) {
        return Err("Park-ID darf nicht leer sein".into());
    }
    if id.len() > MAX_ID_LEN || id.chars().any(char::is_control) {
        return Err("Park-ID ist ungültig".into());
    }
    Ok(())
}

fn validate_parked_order(order: &ParkedOrder) -> Result<(), String> {
    validate_parked_id(&order.id)?;
    if !order.name.chars().any(is_visible_char) {
        return Err("Name der Parkbestellung darf nicht leer sein".into());
    }
    if order.name.encode_utf16().count() > MAX_PARKED_NAME_LEN
        || order.name.chars().any(char::is_control)
    {
        return Err("Name der Parkbestellung ist ungültig".into());
    }
    validate_visible_text(&order.name, MAX_PARKED_NAME_LEN, "Name der Parkbestellung")?;
    calculate_order(&order.lines, &order.note, order.discount_cents)?;
    Ok(())
}

fn validate_sale(request: &SaleRequest) -> Result<ValidatedSale, String> {
    validate_request_id(&request.request_id)?;
    let order = calculate_order(&request.lines, &request.note, request.discount_cents)?;
    let parked_order_id = match &request.parked_order_id {
        Some(id) => {
            validate_parked_id(id)?;
            Some(id.clone())
        }
        None => None,
    };
    let (payments, change_cents) = validate_payments(&request.payments, order.total_cents)?;
    Ok(ValidatedSale {
        employee_id: request.employee_id.clone(),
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
        operations::check_foreign(
            payment.foreign.as_ref(),
            payment.method,
            payment.tendered_cents,
        )?;
        if payment.amount_cents <= 0 || payment.amount_cents > MAX_TOTAL_CENTS {
            return Err("Zahlungsanteil muss ein positiver Cent-Betrag sein.".into());
        }
        if !payment.confirmed {
            return Err(match payment.method {
                PaymentMethod::Cash => "Baranteil muss bestätigt sein.".into(),
                PaymentMethod::Card => "Kartenzahlung muss bestätigt sein.".into(),
            });
        }
        match payment.method {
            PaymentMethod::Cash => {
                if seen_cash {
                    return Err("Es ist höchstens ein Baranteil erlaubt.".into());
                }
                seen_cash = true;
                if payment.tendered_cents < payment.amount_cents
                    || payment.tendered_cents > MAX_TOTAL_CENTS
                    || payment.tip_cents < 0
                    || payment.tip_cents > payment.tendered_cents - payment.amount_cents
                {
                    return Err(
                        "Gegebenes Bargeld muss mindestens dem Baranteil entsprechen.".into(),
                    );
                }
                let diff = payment
                    .tendered_cents
                    .checked_sub(payment.amount_cents)
                    .and_then(|n| n.checked_sub(payment.tip_cents))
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
                if payment.tendered_cents != payment.amount_cents || payment.tip_cents != 0 {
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
#[path = "store_tests.rs"]
mod tests;
