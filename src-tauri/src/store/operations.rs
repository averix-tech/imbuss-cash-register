//! Tagesbetrieb: Schichten, Kassenbewegungen, Buchungsjournal, Belegsuche
//! und Tagesbericht.
//!
//! Jede Buchung (Verkauf, Storno, Kartenerstattung, Schichtbeginn, Einlage,
//! Entnahme, Schichtabschluss) erhält in derselben Transaktion genau eine
//! unveränderliche Journalzeile mit fortlaufender ID. Bargeldbeträge stammen
//! ausschließlich aus gespeicherten, geprüften Baranteilen; gegebenes
//! Bargeld und `is_demo_bar_sale` fließen nie in den Kassenbestand ein.

use super::{
    build_sale_record, bump_generation, ensure_known_schema, load_sale_header_by_id, validate_note,
    validate_request_id, validate_visible_text, verify_original_sale, verify_reversal_sale,
    PaymentMethod, SaleHeader, SaleRecord, SalesPage, Store, VerifiedSale, MAX_REASON_LEN,
    MAX_TOTAL_CENTS, NEWER_SCHEMA, REFUND_CONFIRMED, SALES_PAGE_SIZE, SCHEMA_VERSION,
};
use crate::catalog;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Meldung, wenn eine Zahlung oder ein Storno ohne offene Schicht versucht wird.
pub const NO_OPEN_SHIFT: &str =
    "Keine offene Schicht. Bitte zuerst die Schicht mit dem Anfangsbestand eröffnen.";
const INCONSISTENT: &str =
    "Buchungsjournal und gespeicherte Buchungen stimmen nicht überein. Bitte den Datenbestand prüfen lassen.";
/// Höchstanzahl abgeschlossener Schichten je Seite.
pub const SHIFTS_PAGE_SIZE: usize = 30;
const MAX_CLOSE_NOTE_LEN: usize = 500;
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// Art einer Kassenbewegung ohne Umsatz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CashMovementKind {
    /// Einlage (Wechselgeld nachgefüllt).
    Deposit,
    /// Entnahme (z. B. Abschöpfung, Einkauf).
    Withdrawal,
}

impl CashMovementKind {
    fn as_str(self) -> &'static str {
        match self {
            CashMovementKind::Deposit => "deposit",
            CashMovementKind::Withdrawal => "withdrawal",
        }
    }

    fn from_db(value: &str) -> Result<Self, String> {
        match value {
            "deposit" => Ok(CashMovementKind::Deposit),
            "withdrawal" => Ok(CashMovementKind::Withdrawal),
            _ => Err(INCONSISTENT.into()),
        }
    }
}

/// Art einer Journalzeile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalKind {
    Sale,
    Reversal,
    CardRefund,
    ShiftOpen,
    Deposit,
    Withdrawal,
    ShiftClose,
}

impl JournalKind {
    fn as_str(self) -> &'static str {
        match self {
            JournalKind::Sale => "sale",
            JournalKind::Reversal => "reversal",
            JournalKind::CardRefund => "card_refund",
            JournalKind::ShiftOpen => "shift_open",
            JournalKind::Deposit => "deposit",
            JournalKind::Withdrawal => "withdrawal",
            JournalKind::ShiftClose => "shift_close",
        }
    }

    fn from_db(value: &str) -> Result<Self, String> {
        Ok(match value {
            "sale" => JournalKind::Sale,
            "reversal" => JournalKind::Reversal,
            "card_refund" => JournalKind::CardRefund,
            "shift_open" => JournalKind::ShiftOpen,
            "deposit" => JournalKind::Deposit,
            "withdrawal" => JournalKind::Withdrawal,
            "shift_close" => JournalKind::ShiftClose,
            _ => return Err(INCONSISTENT.into()),
        })
    }
}

/// Schicht mit Anfangsbestand eröffnen. Wiederholung mit gleicher ID und
/// gleichem Betrag liefert dieselbe Schicht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenShiftRequest {
    #[serde(default)]
    pub cash_counts: BTreeMap<i64, i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_id: Option<String>,
    pub request_id: String,
    pub opening_cents: i64,
}

/// Begründete Einlage oder Entnahme in der offenen Schicht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CashMovementRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_id: Option<String>,
    pub shift_id: i64,
    pub request_id: String,
    pub kind: CashMovementKind,
    pub amount_cents: i64,
    pub reason: String,
}

/// Schließt die angegebene offene Schicht mit gezähltem Istbestand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseShiftRequest {
    #[serde(default)]
    pub foreign_counts: BTreeMap<String, i64>,
    #[serde(default)]
    pub cash_counts: BTreeMap<i64, i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_id: Option<String>,
    pub request_id: String,
    pub shift_id: i64,
    pub counted_cents: i64,
    #[serde(default)]
    pub note: String,
}

/// Gespeicherte Einlage oder Entnahme (Betrag immer positiv).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CashMovement {
    pub employee_id: Option<String>,
    pub employee_name: Option<String>,
    pub movement_id: i64,
    pub request_id: String,
    pub shift_id: i64,
    pub created_at: String,
    pub kind: CashMovementKind,
    pub amount_cents: i64,
    pub reason: String,
}

/// Schicht mit Kassenabgleich.
///
/// `expected_cents = opening + deposits − withdrawals + cash_sales + cash_refunds`
/// (`cash_refunds_cents` ist ≤ 0). `difference_cents = counted − expected`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shift {
    pub foreign: Holdings,
    pub opening_counts: BTreeMap<i64, i64>,
    pub closing_counts: BTreeMap<i64, i64>,
    pub drawer: DrawerCounts,
    pub opened_by_id: Option<String>,
    pub opened_by_name: Option<String>,
    pub closed_by_id: Option<String>,
    pub closed_by_name: Option<String>,
    pub tip_cents: i64,
    pub open_request_id: String,
    pub close_request_id: Option<String>,
    pub shift_id: i64,
    pub opened_at: String,
    pub opening_cents: i64,
    pub is_open: bool,
    pub closed_at: Option<String>,
    pub deposits_cents: i64,
    pub withdrawals_cents: i64,
    pub cash_sales_cents: i64,
    pub cash_refunds_cents: i64,
    pub expected_cents: i64,
    pub counted_cents: Option<i64>,
    pub difference_cents: Option<i64>,
    pub close_note: String,
    pub sale_count: i64,
    pub sales_cents: i64,
    pub reversal_count: i64,
    pub reversals_cents: i64,
    pub card_cents: i64,
    pub open_card_refund_count: i64,
    pub open_card_refund_cents: i64,
    pub movements: Vec<CashMovement>,
}

/// Seite abgeschlossener Schichten, neueste zuerst.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShiftsPage {
    pub shifts: Vec<Shift>,
    pub has_more: bool,
}

/// Unveränderliche Journalzeile. `revenue_cents` ist nur bei Verkauf und
/// Storno ungleich null; Kartenerstattungen sind reine Bestätigungen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub tip_cents: i64,
    pub entry_id: i64,
    pub created_at: String,
    pub kind: JournalKind,
    pub shift_id: Option<i64>,
    pub sale_id: Option<i64>,
    pub movement_id: Option<i64>,
    pub amount_cents: i64,
    pub cash_cents: i64,
    pub revenue_cents: i64,
    pub legacy: bool,
}

/// Ab Startbeleg ist eine reine Nummer stets fiskalisch. V- und S- suchen
/// ausdrücklich die Vorgangsnummer, `date` ein Wiener Kalendertag
/// `YYYY-MM-DD`. `before_id` setzt die Seite vor dieser Verkaufsnummer fort.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesQuery {
    pub amount_cents: Option<i64>,
    pub time_from: Option<String>,
    pub time_to: Option<String>,
    #[serde(default)]
    pub number: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub before_id: Option<i64>,
}

/// Anzahl und Summen einer Belegart.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportAmounts {
    pub count: i64,
    pub gross_cents: i64,
    pub net_cents: i64,
    pub vat_cents: i64,
}

/// Saldo einer Zahlungsart: Verkäufe (+), Stornos (−) und Summe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentTotal {
    pub method: PaymentMethod,
    pub sales_cents: i64,
    pub reversals_cents: i64,
    pub total_cents: i64,
}

/// Brutto, Netto und USt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatAmounts {
    pub gross_cents: i64,
    pub net_cents: i64,
    pub vat_cents: i64,
}

/// USt-Saldo eines Steuersatzes, getrennt nach Verkäufen und Stornos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatTotal {
    #[serde(with = "catalog::rate")]
    pub vat_rate: i64,
    pub sales: VatAmounts,
    pub reversals: VatAmounts,
    pub total: VatAmounts,
}

/// Beleg im Berichtszeitraum (Verkauf oder Storno) mit geprüften Anteilen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportReceipt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<crate::payments::State>,
    pub tip_cents: i64,
    pub sale_id: i64,
    pub created_at: String,
    pub is_reversal: bool,
    pub reversal_of_sale_id: Option<i64>,
    pub shift_id: Option<i64>,
    pub total_cents: i64,
    pub cash_cents: i64,
    pub card_cents: i64,
    /// Bei Stornos mit Kartenanteil: Zeitpunkt der Terminalbestätigung,
    /// solange offen `None` (auch wenn sie nach dem Berichtszeitraum liegt).
    pub card_refund_confirmed_at: Option<String>,
}

/// Im Berichtszeitraum am Terminal bestätigte Kartenerstattung, auch zu
/// einem Storno aus einem früheren Zeitraum. `amount_cents` ist positiv.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmedCardRefund {
    pub sale_id: i64,
    pub confirmed_at: String,
    pub amount_cents: i64,
}

/// Tagesbericht für das UTC-Intervall `[from, to)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyReport {
    pub foreign: Holdings,
    pub detail: bool,
    pub employee_name: Option<String>,
    pub operators: Vec<OperatorTotal>,
    pub groups: Vec<ItemTotal>,
    pub articles: Vec<ItemTotal>,
    pub bundles: Vec<ItemTotal>,
    pub open_prices: Vec<ItemTotal>,
    pub checked_receipts: i64,
    pub journal_gross: i64,
    pub drawer: DrawerCounts,
    pub fiscal: bool,
    pub tip_cents: i64,
    pub shifts: Vec<Shift>,
    pub from: String,
    pub to: String,
    pub sales: ReportAmounts,
    pub reversals: ReportAmounts,
    pub total: ReportAmounts,
    pub payments: Vec<PaymentTotal>,
    pub vat: Vec<VatTotal>,
    pub receipts: Vec<ReportReceipt>,
    pub cash_movements: Vec<CashMovement>,
    pub deposits_cents: i64,
    pub withdrawals_cents: i64,
    /// Bargeldbewegung im Zeitraum: Baranteile ± Stornos + Einlagen − Entnahmen.
    pub cash_flow_cents: i64,
    /// Im Zeitraum am Terminal bestätigte Kartenerstattungen (positiv).
    pub card_refunds_confirmed_cents: i64,
    /// Kartenerstattungen der Stornos im Zeitraum, die noch offen sind (positiv).
    pub open_card_refund_cents: i64,
    /// Einzelne im Zeitraum bestätigte Kartenerstattungen (Summe =
    /// `card_refunds_confirmed_cents`).
    pub confirmed_card_refunds: Vec<ConfirmedCardRefund>,
    pub journal: Vec<JournalEntry>,
}

fn sql(label: &str) -> impl FnOnce(rusqlite::Error) -> String + '_ {
    move |e| format!("{label}: {e}")
}

fn add(a: i64, b: i64) -> Result<i64, String> {
    a.checked_add(b)
        .filter(|n| (-MAX_TOTAL_CENTS..=MAX_TOTAL_CENTS).contains(n))
        .ok_or_else(|| "Betrag läuft über.".into())
}

fn sub(a: i64, b: i64) -> Result<i64, String> {
    a.checked_sub(b)
        .filter(|n| (-MAX_TOTAL_CENTS..=MAX_TOTAL_CENTS).contains(n))
        .ok_or_else(|| "Betrag läuft über.".into())
}

/// ID der offenen Schicht, falls vorhanden.
pub(super) fn open_shift_id(conn: &Connection) -> Result<Option<i64>, String> {
    conn.query_row("SELECT id FROM shifts WHERE open_slot = 1", [], |r| {
        r.get(0)
    })
    .optional()
    .map_err(sql("Schicht konnte nicht gelesen werden"))
}

/// Schreibt die Journalzeile eines Verkaufs, Stornos oder einer bestätigten
/// Kartenerstattung in der laufenden Transaktion. Zeitpunkt ist der des
/// Geschäftsvorfalls; Schicht ist die gerade offene (falls vorhanden).
pub(super) fn journal_sale(
    tx: &Connection,
    kind: JournalKind,
    sale_id: i64,
    amount_cents: i64,
    cash_cents: i64,
) -> Result<(), String> {
    let at_query = match kind {
        JournalKind::Sale | JournalKind::Reversal => "SELECT created_at FROM sales WHERE id = ?1",
        JournalKind::CardRefund => {
            "SELECT refund_confirmed_at FROM payments WHERE sale_id = ?1 AND method = 'card'"
        }
        _ => return Err(INCONSISTENT.into()),
    };
    let created_at: String = tx
        .query_row(at_query, [sale_id], |r| r.get(0))
        .map_err(sql("Journalzeit konnte nicht gelesen werden"))?;
    let shift_id = open_shift_id(tx)?;
    let tip_cents: i64 = if kind == JournalKind::CardRefund {
        0
    } else {
        tx.query_row(
            "SELECT COALESCE(SUM(tip_cents),0) FROM payments WHERE sale_id=?1",
            [sale_id],
            |r| r.get(0),
        )
        .map_err(sql("Trinkgeld konnte nicht gelesen werden"))?
    };
    tx.execute(
        "INSERT INTO journal_entries \
         (created_at, kind, shift_id, sale_id, movement_id, amount_cents, cash_cents, legacy, tip_cents) \
         VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, 0, ?7)",
        params![
            created_at,
            kind.as_str(),
            shift_id,
            sale_id,
            amount_cents,
            add(cash_cents,tip_cents)?, tip_cents
        ],
    )
    .map_err(sql("Journalzeile konnte nicht gespeichert werden"))?;
    Ok(())
}

/// Zu allen Buchungen muss auch nach dem Wiederherstellen ein Journaleintrag existieren.
pub(crate) fn check_journal_complete(conn: &Connection) -> Result<(), String> {
    let missing: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sales s WHERE NOT EXISTS(\
             SELECT 1 FROM journal_entries j WHERE j.sale_id = s.id \
             AND j.kind = CASE WHEN s.is_reversal = 1 THEN 'reversal' ELSE 'sale' END))
             OR EXISTS(SELECT 1 FROM shifts s WHERE
                 NOT EXISTS(SELECT 1 FROM journal_entries WHERE shift_id=s.id AND kind='shift_open' AND amount_cents=s.opening_cents AND cash_cents=0 AND created_at=s.opened_at)
                 OR (s.closed_at IS NOT NULL AND NOT EXISTS(
                      SELECT 1 FROM journal_entries WHERE shift_id=s.id AND kind='shift_close' AND amount_cents=s.counted_cents AND cash_cents=0 AND created_at=s.closed_at)))
             OR EXISTS(SELECT 1 FROM cash_movements m WHERE NOT EXISTS(
                 SELECT 1 FROM journal_entries WHERE movement_id=m.id AND kind=m.kind
                   AND shift_id=m.shift_id AND cash_cents=amount_cents AND created_at=m.created_at AND amount_cents=CASE WHEN m.kind='deposit' THEN m.amount_cents ELSE -m.amount_cents END))
             OR EXISTS(SELECT 1 FROM payments p WHERE refund_status='confirmed' AND NOT EXISTS(
                 SELECT 1 FROM journal_entries WHERE sale_id=p.sale_id AND kind='card_refund' AND amount_cents=p.amount_cents AND cash_cents=0 AND created_at=strftime('%Y-%m-%dT%H:%M:%fZ',p.refund_confirmed_at)))",
            [],
            |r| r.get(0),
        )
        .map_err(sql("Buchungsjournal konnte nicht geprüft werden"))?;
    if missing {
        return Err("Das Buchungsjournal ist unvollständig.".into());
    }
    Ok(())
}

/// Gespeicherter Zeitpunkt im Journalformat (wie bei der Migration:
/// SQLite-normalisiert, sonst unverändert).
fn stored_instant(conn: &Connection, value: &str) -> Result<String, String> {
    conn.query_row(
        "SELECT COALESCE(strftime('%Y-%m-%dT%H:%M:%fZ', ?1), ?1)",
        [value],
        |r| r.get(0),
    )
    .map_err(sql("Zeitpunkt konnte nicht gelesen werden"))
}

/// Werteabgleich des gesamten Bestands für Sicherungen (nur lesend):
/// Beträge, Zeitpunkte, Baranteile und Zuordnung jeder Schicht-, Bewegungs-,
/// Beleg- und Kartenerstattungszeile sowie gespeicherter Sollbestände.
pub(super) fn check_journal_values(conn: &Connection) -> Result<(), String> {
    check_journal_complete(conn)?;
    const AT: &str = "COALESCE(strftime('%Y-%m-%dT%H:%M:%fZ', {}), {})";
    let sale_at = AT.replace("{}", "s.created_at");
    let refund_at = AT.replace("{}", "p.refund_confirmed_at");
    let inconsistent: bool = conn
        .query_row(
            &format!(
                "SELECT
                 EXISTS(SELECT 1 FROM shifts s WHERE NOT EXISTS(SELECT 1 FROM journal_entries j
                     WHERE j.kind = 'shift_open' AND j.shift_id = s.id AND j.amount_cents = s.opening_cents
                       AND j.cash_cents = 0 AND j.created_at = s.opened_at))
                 OR EXISTS(SELECT 1 FROM shifts s WHERE (s.closed_at IS NULL) <> (s.open_slot IS 1)
                     OR (s.closed_at IS NULL AND EXISTS(SELECT 1 FROM journal_entries j
                           WHERE j.kind = 'shift_close' AND j.shift_id = s.id))
                     OR (s.closed_at IS NOT NULL AND NOT EXISTS(SELECT 1 FROM journal_entries j
                           WHERE j.kind = 'shift_close' AND j.shift_id = s.id
                             AND j.amount_cents = s.counted_cents AND j.cash_cents = 0
                             AND j.created_at = s.closed_at)))
                 OR EXISTS(SELECT 1 FROM shifts s WHERE s.closed_at IS NOT NULL
                     AND (s.expected_cents IS NOT s.opening_cents + (SELECT COALESCE(SUM(j.cash_cents), 0)
                             FROM journal_entries j WHERE j.shift_id = s.id
                               AND j.kind NOT IN ('shift_open', 'shift_close'))
                          - (SELECT COALESCE(SUM(p.tendered_cents),0) FROM payments p JOIN journal_entries j ON j.sale_id=p.sale_id
                             WHERE j.shift_id=s.id AND j.kind='sale' AND p.currency IS NOT NULL)
                          OR s.difference_cents IS NOT s.counted_cents - s.expected_cents))
                 OR EXISTS(SELECT 1 FROM journal_entries j WHERE j.shift_id IS NOT NULL AND (
                     NOT EXISTS(SELECT 1 FROM shifts s WHERE s.id = j.shift_id)
                     OR j.id < (SELECT o.id FROM journal_entries o
                                WHERE o.kind = 'shift_open' AND o.shift_id = j.shift_id)
                     OR j.id > (SELECT c.id FROM journal_entries c
                                WHERE c.kind = 'shift_close' AND c.shift_id = j.shift_id)))
                 OR EXISTS(SELECT 1 FROM cash_movements m WHERE NOT EXISTS(SELECT 1 FROM journal_entries j
                     WHERE j.movement_id = m.id AND j.kind = m.kind AND j.shift_id = m.shift_id
                       AND j.created_at = m.created_at AND j.cash_cents = j.amount_cents
                       AND j.amount_cents = CASE WHEN m.kind = 'deposit' THEN m.amount_cents
                                                 ELSE -m.amount_cents END))
                 OR EXISTS(SELECT 1 FROM journal_entries j WHERE j.kind IN ('deposit', 'withdrawal')
                     AND NOT EXISTS(SELECT 1 FROM cash_movements m WHERE m.id = j.movement_id))
                 OR EXISTS(SELECT 1 FROM sales s WHERE NOT EXISTS(SELECT 1 FROM journal_entries j
                     WHERE j.sale_id = s.id
                       AND j.kind = CASE WHEN s.is_reversal = 1 THEN 'reversal' ELSE 'sale' END
                       AND j.amount_cents = s.total_cents AND j.created_at = {sale_at}
                       AND j.tip_cents = (SELECT COALESCE(SUM(tip_cents),0) FROM payments WHERE sale_id=s.id)
                       AND j.cash_cents = j.tip_cents + (SELECT COALESCE(SUM(p.amount_cents), 0) FROM payments p
                                           WHERE p.sale_id = s.id AND p.method = 'cash')))
                 OR EXISTS(SELECT 1 FROM journal_entries j WHERE j.kind IN ('sale', 'reversal')
                     AND NOT EXISTS(SELECT 1 FROM sales s WHERE s.id = j.sale_id
                       AND s.is_reversal = (j.kind = 'reversal')))
                 OR EXISTS(SELECT 1 FROM payments p WHERE p.refund_status = 'confirmed'
                     AND NOT EXISTS(SELECT 1 FROM journal_entries j WHERE j.kind = 'card_refund'
                       AND j.sale_id = p.sale_id AND j.amount_cents = p.amount_cents
                       AND j.cash_cents = 0 AND j.created_at = {refund_at}))
                 OR EXISTS(SELECT 1 FROM journal_entries j WHERE j.kind = 'card_refund'
                     AND NOT EXISTS(SELECT 1 FROM payments p JOIN sales s ON s.id = p.sale_id
                       WHERE p.sale_id = j.sale_id AND s.is_reversal = 1 AND p.method = 'card'
                         AND p.refund_status = 'confirmed'))"
            ),
            [],
            |r| r.get(0),
        )
        .map_err(sql("Buchungsjournal konnte nicht geprüft werden"))?;
    if inconsistent {
        return Err(INCONSISTENT.into());
    }
    // Jeder Beleg wird wie beim Nachdruck vollständig nachgerechnet.
    for entry in load_journal(conn, "kind IN ('sale', 'reversal')", &[])? {
        verify_with_journal(conn, &entry)?;
    }
    check_movements(
        &load_journal(conn, "movement_id IS NOT NULL", &[])?,
        &load_movements(conn, "1 = 1", &[])?,
    )?;
    let rows = {
        let mut stmt = conn
            .prepare(&format!("SELECT {SHIFT_COLUMNS} FROM shifts ORDER BY id"))
            .map_err(sql("Schichten konnten nicht gelesen werden"))?;
        let rows = stmt
            .query_map([], shift_from_row)
            .map_err(sql("Schichten konnten nicht gelesen werden"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql("Schichten konnten nicht gelesen werden"))?;
        rows
    };
    for row in rows {
        summarize_shift(conn, row, false)?;
    }
    Ok(())
}

fn journal_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(JournalEntry, String)> {
    let kind: String = row.get(2)?;
    Ok((
        JournalEntry {
            entry_id: row.get(0)?,
            created_at: row.get(1)?,
            kind: JournalKind::Sale,
            shift_id: row.get(3)?,
            sale_id: row.get(4)?,
            movement_id: row.get(5)?,
            amount_cents: row.get(6)?,
            cash_cents: row.get(7)?,
            revenue_cents: 0,
            legacy: row.get::<_, i64>(8)? != 0,
            tip_cents: row.get(9)?,
        },
        kind,
    ))
}

fn load_journal(
    conn: &Connection,
    filter: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<Vec<JournalEntry>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id, created_at, kind, shift_id, sale_id, movement_id, amount_cents, \
             cash_cents, legacy, tip_cents FROM journal_entries WHERE {filter} ORDER BY id ASC"
        ))
        .map_err(sql("Buchungsjournal konnte nicht gelesen werden"))?;
    let rows = stmt
        .query_map(args, journal_from_row)
        .map_err(sql("Buchungsjournal konnte nicht gelesen werden"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql("Buchungsjournal konnte nicht gelesen werden"))?;
    rows.into_iter()
        .map(|(mut entry, kind)| {
            entry.kind = JournalKind::from_db(&kind)?;
            entry.revenue_cents = match entry.kind {
                JournalKind::Sale | JournalKind::Reversal => entry.amount_cents,
                _ => 0,
            };
            Ok(entry)
        })
        .collect()
}

fn load_movements(
    conn: &Connection,
    filter: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<Vec<CashMovement>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id, request_id, shift_id, created_at, kind, amount_cents, reason, employee_id,employee_name \
             FROM cash_movements WHERE {filter} ORDER BY id ASC"
        ))
        .map_err(sql("Kassenbewegungen konnten nicht gelesen werden"))?;
    let rows = stmt
        .query_map(args, |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })
        .map_err(sql("Kassenbewegungen konnten nicht gelesen werden"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql("Kassenbewegungen konnten nicht gelesen werden"))?;
    rows.into_iter()
        .map(
            |(
                movement_id,
                request_id,
                shift_id,
                created_at,
                kind,
                amount_cents,
                reason,
                employee_id,
                employee_name,
            )| {
                Ok(CashMovement {
                    employee_id,
                    employee_name,
                    movement_id,
                    request_id,
                    shift_id,
                    created_at,
                    kind: CashMovementKind::from_db(&kind)?,
                    amount_cents,
                    reason,
                })
            },
        )
        .collect()
}

/// Geprüfte Bar- und Kartenanteile eines Belegs (vorzeichenbehaftet).
fn verified_split(verified: &VerifiedSale) -> Result<(i64, i64), String> {
    let mut cash = 0i64;
    let mut card = 0i64;
    for payment in &verified.payments {
        match payment.method {
            PaymentMethod::Cash => cash = add(cash, payment.amount_cents)?,
            PaymentMethod::Card => card = add(card, payment.amount_cents)?,
        }
    }
    Ok((cash, card))
}

/// Auch Verlauf, Nachdruck und Storno müssen dieselben Beträge und den
/// gleichen Zeitpunkt verwenden wie das Journal. SQLite normalisiert
/// Zeitstempel älterer Belege ohne Zeitzonenangabe auf UTC.
pub(super) fn check_record(
    conn: &Connection,
    mut sale: VerifiedSale,
) -> Result<VerifiedSale, String> {
    let (cash, _) = verified_split(&sale)?;
    let tip = sale
        .payments
        .iter()
        .find(|p| p.method == PaymentMethod::Cash)
        .map_or(0, |p| p.tip_cents);
    let kind = if sale.header.is_reversal {
        "reversal"
    } else {
        "sale"
    };
    let confirmed = sale
        .payments
        .iter()
        .find(|p| p.refund_status == REFUND_CONFIRMED);
    let at = conn.query_row(
        "SELECT j.created_at FROM journal_entries j
         LEFT JOIN journal_entries refund ON refund.sale_id = j.sale_id AND refund.kind = 'card_refund'
         WHERE j.kind = ?1 AND j.sale_id = ?2 AND j.amount_cents = ?3 AND j.cash_cents = ?4 AND j.tip_cents = ?8
           AND j.created_at = strftime('%Y-%m-%dT%H:%M:%fZ', ?5)
           AND refund.amount_cents IS ?6
           AND refund.created_at IS strftime('%Y-%m-%dT%H:%M:%fZ', ?7)",
        params![kind, sale.header.id, sale.header.total_cents, add(cash,tip)?, sale.header.created_at,
            confirmed.map(|p| p.amount_cents), confirmed.and_then(|p| p.refund_confirmed_at.as_deref()), tip],
        |r| r.get(0),
    ).optional().map_err(sql("Beleg konnte nicht mit dem Journal abgeglichen werden"))?;
    sale.header.created_at = at.ok_or(INCONSISTENT)?;
    Ok(sale)
}

/// Bewegungen und Journal sind getrennt nach ihrer fortlaufenden ID sortiert.
/// Jede Bewegung wurde mit ihrer Journalzeile in einer Transaktion erzeugt.
fn check_movements(entries: &[JournalEntry], movements: &[CashMovement]) -> Result<(), String> {
    let mut rows = entries.iter().filter(|e| e.movement_id.is_some());
    for movement in movements {
        let entry = rows.next().ok_or(INCONSISTENT)?;
        let signed = match movement.kind {
            CashMovementKind::Deposit => movement.amount_cents,
            CashMovementKind::Withdrawal => -movement.amount_cents,
        };
        if entry.movement_id != Some(movement.movement_id)
            || entry.shift_id != Some(movement.shift_id)
            || entry.created_at != movement.created_at
            || entry.kind.as_str() != movement.kind.as_str()
            || entry.amount_cents != signed
            || entry.cash_cents != signed
        {
            return Err(INCONSISTENT.into());
        }
    }
    if rows.next().is_some() {
        return Err(INCONSISTENT.into());
    }
    Ok(())
}

/// Prüft einen Beleg vollständig und gleicht ihn mit seiner Journalzeile ab.
fn verify_with_journal(
    conn: &Connection,
    entry: &JournalEntry,
) -> Result<(VerifiedSale, i64, i64), String> {
    let sale_id = entry.sale_id.ok_or(INCONSISTENT)?;
    let header = load_sale_header_by_id(conn, sale_id)?.ok_or(INCONSISTENT)?;
    let verified = match entry.kind {
        JournalKind::Sale if !header.is_reversal => verify_original_sale(conn, &header)?,
        JournalKind::Reversal if header.is_reversal => verify_reversal_sale(conn, &header)?,
        _ => return Err(INCONSISTENT.into()),
    };
    let (cash, card) = verified_split(&verified)?;
    if entry.amount_cents != verified.header.total_cents
        || entry.cash_cents != add(cash, entry.tip_cents)?
    {
        return Err(INCONSISTENT.into());
    }
    Ok((verified, cash, card))
}

/// Offene Kartenerstattungen eines Stornos ohne Vollprüfung (Anzahl, positiver
/// Betrag). Eine bestätigte Erstattung zählt nicht mehr, auch nicht in einer
/// bereits abgeschlossenen Schicht.
fn open_card_refunds(conn: &Connection, entry: &JournalEntry) -> Result<(i64, i64), String> {
    let sale_id = entry.sale_id.ok_or(INCONSISTENT)?;
    let (count, cents): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(-SUM(amount_cents), 0) FROM payments \
             WHERE sale_id = ?1 AND method = 'card' AND refund_status <> ?2",
            params![sale_id, REFUND_CONFIRMED],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(sql("Kartenerstattungen konnten nicht gelesen werden"))?;
    if !(0..=MAX_TOTAL_CENTS).contains(&cents) {
        return Err(INCONSISTENT.into());
    }
    Ok((count, cents))
}

struct ShiftRow {
    opened_by_id: Option<String>,
    opened_by_name: Option<String>,
    closed_by_id: Option<String>,
    closed_by_name: Option<String>,
    open_request_id: String,
    id: i64,
    opened_at: String,
    opening_cents: i64,
    is_open: bool,
    close_request_id: Option<String>,
    closed_at: Option<String>,
    counted_cents: Option<i64>,
    expected_cents: Option<i64>,
    difference_cents: Option<i64>,
    close_note: String,
}

const SHIFT_COLUMNS: &str = "id, open_request_id, opened_at, opening_cents, open_slot, \
     close_request_id, closed_at, counted_cents, expected_cents, difference_cents, close_note,opened_by_id,opened_by_name,closed_by_id,closed_by_name";

fn shift_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ShiftRow> {
    Ok(ShiftRow {
        opened_by_id: r.get(11)?,
        opened_by_name: r.get(12)?,
        closed_by_id: r.get(13)?,
        closed_by_name: r.get(14)?,
        open_request_id: r.get(1)?,
        id: r.get(0)?,
        opened_at: r.get(2)?,
        opening_cents: r.get(3)?,
        is_open: r.get::<_, Option<i64>>(4)? == Some(1),
        close_request_id: r.get(5)?,
        closed_at: r.get(6)?,
        counted_cents: r.get(7)?,
        expected_cents: r.get(8)?,
        difference_cents: r.get(9)?,
        close_note: r.get(10)?,
    })
}

fn load_shift_row(conn: &Connection, shift_id: i64) -> Result<Option<ShiftRow>, String> {
    conn.query_row(
        &format!("SELECT {SHIFT_COLUMNS} FROM shifts WHERE id = ?1"),
        [shift_id],
        shift_from_row,
    )
    .optional()
    .map_err(sql("Schicht konnte nicht gelesen werden"))
}

/// Berechnet den Kassenabgleich einer Schicht aus ihren Journalzeilen.
/// Mit `verify` wird jeder Beleg vollständig nachgerechnet und mit dem
/// Journal abgeglichen. Bei abgeschlossenen Schichten muss der gespeicherte
/// Sollbestand dem berechneten entsprechen.
fn summarize_shift(conn: &Connection, row: ShiftRow, verify: bool) -> Result<Shift, String> {
    let entries = load_journal(conn, "shift_id = ?1", &[&row.id])?;
    let movements = load_movements(conn, "shift_id = ?1", &[&row.id])?;
    let opening_counts = counts(conn, row.id, "open")?;
    let closing_counts = counts(conn, row.id, "close")?;
    check_counts(&opening_counts, row.opening_cents)?;
    check_counts(&closing_counts, row.counted_cents.unwrap_or(-1))?;
    let mut shift = Shift {
        foreign: shift_holdings(conn, row.id, !row.is_open)?,
        opening_counts,
        closing_counts,
        drawer: drawer_counts(conn, "shift_id=?", &[&row.id])?,
        opened_by_id: row.opened_by_id,
        opened_by_name: row.opened_by_name,
        closed_by_id: row.closed_by_id,
        closed_by_name: row.closed_by_name,
        tip_cents: 0,
        open_request_id: row.open_request_id,
        close_request_id: row.close_request_id.clone(),
        shift_id: row.id,
        opened_at: row.opened_at,
        opening_cents: row.opening_cents,
        is_open: row.is_open,
        closed_at: row.closed_at,
        deposits_cents: 0,
        withdrawals_cents: 0,
        cash_sales_cents: 0,
        cash_refunds_cents: 0,
        expected_cents: 0,
        counted_cents: row.counted_cents,
        difference_cents: row.difference_cents,
        close_note: row.close_note,
        sale_count: 0,
        sales_cents: 0,
        reversal_count: 0,
        reversals_cents: 0,
        card_cents: 0,
        open_card_refund_count: 0,
        open_card_refund_cents: 0,
        movements,
    };
    let mut opened = 0;
    let mut closed = 0;
    for entry in &entries {
        match entry.kind {
            JournalKind::Sale | JournalKind::Reversal => {
                shift.tip_cents = add(shift.tip_cents, entry.tip_cents)?;
                let revenue_cash = sub(entry.cash_cents, entry.tip_cents)?;
                let card = if verify {
                    let (verified, _, card) = verify_with_journal(conn, entry)?;
                    if entry.kind == JournalKind::Reversal {
                        for payment in &verified.payments {
                            if payment.method == PaymentMethod::Card
                                && payment.refund_status != REFUND_CONFIRMED
                            {
                                shift.open_card_refund_count += 1;
                                shift.open_card_refund_cents =
                                    sub(shift.open_card_refund_cents, payment.amount_cents)?;
                            }
                        }
                    }
                    card
                } else {
                    if entry.kind == JournalKind::Reversal {
                        let (count, cents) = open_card_refunds(conn, entry)?;
                        shift.open_card_refund_count += count;
                        shift.open_card_refund_cents = add(shift.open_card_refund_cents, cents)?;
                    }
                    sub(entry.amount_cents, revenue_cash)?
                };
                shift.card_cents = add(shift.card_cents, card)?;
                if entry.kind == JournalKind::Sale {
                    shift.sale_count += 1;
                    shift.sales_cents = add(shift.sales_cents, entry.amount_cents)?;
                    shift.cash_sales_cents = add(shift.cash_sales_cents, revenue_cash)?;
                } else {
                    shift.reversal_count += 1;
                    shift.reversals_cents = add(shift.reversals_cents, entry.amount_cents)?;
                    shift.cash_refunds_cents = add(shift.cash_refunds_cents, revenue_cash)?;
                }
            }
            JournalKind::Deposit => {
                shift.deposits_cents = add(shift.deposits_cents, entry.cash_cents)?
            }
            JournalKind::Withdrawal => {
                shift.withdrawals_cents = sub(shift.withdrawals_cents, entry.cash_cents)?
            }
            JournalKind::ShiftOpen => {
                opened += 1;
                if entry.amount_cents != shift.opening_cents || entry.created_at != shift.opened_at
                {
                    return Err(INCONSISTENT.into());
                }
            }
            JournalKind::ShiftClose => {
                closed += 1;
                if Some(entry.amount_cents) != shift.counted_cents
                    || Some(&entry.created_at) != shift.closed_at.as_ref()
                {
                    return Err(INCONSISTENT.into());
                }
            }
            JournalKind::CardRefund => {}
        }
    }
    if opened != 1 || closed != i32::from(!shift.is_open) {
        return Err(INCONSISTENT.into());
    }
    check_movements(&entries, &shift.movements)?;
    shift.expected_cents = add(
        sub(
            add(shift.opening_cents, shift.deposits_cents)?,
            shift.withdrawals_cents,
        )?,
        add(
            add(shift.cash_sales_cents, shift.cash_refunds_cents)?,
            shift.tip_cents,
        )?,
    )?;
    for holding in shift.foreign.values() {
        shift.expected_cents = sub(shift.expected_cents, holding.euro_cents)?;
    }
    if !shift.is_open {
        let counted = shift.counted_cents.ok_or(INCONSISTENT)?;
        if row.expected_cents != Some(shift.expected_cents)
            || shift.difference_cents != Some(sub(counted, shift.expected_cents)?)
            || row.close_request_id.is_none()
        {
            return Err(INCONSISTENT.into());
        }
    }
    Ok(shift)
}

/// Ein `request_id` gehört genau zu einem Vorgang.
pub(super) fn ensure_request_unused(conn: &Connection, request_id: &str) -> Result<(), String> {
    let used: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sales WHERE request_id = ?1) \
             OR EXISTS(SELECT 1 FROM fiscal_receipts WHERE request_id = ?1) \
             OR EXISTS(SELECT 1 FROM shifts WHERE open_request_id = ?1 OR close_request_id = ?1) \
             OR EXISTS(SELECT 1 FROM drawer_openings WHERE request_id = ?1) \
             OR EXISTS(SELECT 1 FROM time_entries WHERE request_id = ?1) \
             OR EXISTS(SELECT 1 FROM catalog_requests WHERE request_id = ?1) \
             OR EXISTS(SELECT 1 FROM employee_requests WHERE request_id = ?1) \
             OR EXISTS(SELECT 1 FROM settings_requests WHERE request_id = ?1) \
             OR EXISTS(SELECT 1 FROM cash_movements WHERE request_id = ?1)",
            [request_id],
            |r| r.get(0),
        )
        .map_err(sql("Buchungs-ID konnte nicht geprüft werden"))?;
    if used {
        return Err(REUSED_REQUEST.into());
    }
    Ok(())
}

fn check_amount(value: i64, label: &str, allow_zero: bool) -> Result<(), String> {
    if !(0..=MAX_TOTAL_CENTS).contains(&value) || (!allow_zero && value == 0) {
        return Err(format!("{label} muss ein gültiger Cent-Betrag sein."));
    }
    Ok(())
}

fn journal_shift_event(
    tx: &Connection,
    kind: JournalKind,
    shift_id: i64,
    amount_cents: i64,
    created_at: &str,
) -> Result<(), String> {
    tx.execute(
        "INSERT INTO journal_entries \
         (created_at, kind, shift_id, sale_id, movement_id, amount_cents, cash_cents, legacy) \
         VALUES (?1, ?2, ?3, NULL, NULL, ?4, 0, 0)",
        params![created_at, kind.as_str(), shift_id, amount_cents],
    )
    .map_err(sql("Journalzeile konnte nicht gespeichert werden"))?;
    Ok(())
}

fn check_business(business: &ReceiptBusiness) -> Result<ReceiptBusiness, String> {
    validate_visible_text(&business.name, 80, "Betriebsname")?;
    validate_visible_text(&business.address, 160, "Anschrift")?;
    validate_visible_text(&business.register_id, 30, "Kassennummer")?;
    Ok(ReceiptBusiness {
        name: business.name.trim().to_owned(),
        address: business.address.trim().to_owned(),
        register_id: business.register_id.trim().to_owned(),
    })
}

const REUSED_REQUEST: &str = "Diese Buchungs-ID gehört zu einem anderen Vorgang.";

fn check_open_request(request: &OpenShiftRequest) -> Result<(), String> {
    validate_request_id(&request.request_id)?;
    check_amount(request.opening_cents, "Anfangsbestand", true)
}

fn check_movement_request(request: &CashMovementRequest) -> Result<&str, String> {
    validate_request_id(&request.request_id)?;
    check_amount(request.amount_cents, "Betrag", false)?;
    let reason = request.reason.trim();
    validate_visible_text(reason, MAX_REASON_LEN, "Begründung")?;
    Ok(reason)
}

fn check_close_request(request: &CloseShiftRequest) -> Result<&str, String> {
    validate_request_id(&request.request_id)?;
    check_amount(request.counted_cents, "Istbestand", true)?;
    let note = request.note.trim();
    validate_note(note, MAX_CLOSE_NOTE_LEN, "Notiz")?;
    if request.shift_id <= 0 {
        return Err("Ungültige Schicht.".into());
    }
    Ok(note)
}

/// Bereits eröffnete Schicht zur gleichen ID. Ein abweichender Betrag ist ein
/// anderer Vorgang.
fn replay_open(conn: &Connection, request: &OpenShiftRequest) -> Result<Option<Shift>, String> {
    let row = conn
        .query_row(
            &format!("SELECT {SHIFT_COLUMNS} FROM shifts WHERE open_request_id = ?1"),
            [&request.request_id],
            shift_from_row,
        )
        .optional()
        .map_err(sql("Schicht konnte nicht gelesen werden"))?;
    let Some(row) = row else { return Ok(None) };
    if counts(conn, row.id, "open")? != request.cash_counts
        || row.opened_by_id != request.employee_id
        || row.opening_cents != request.opening_cents
    {
        return Err(REUSED_REQUEST.into());
    }
    summarize_shift(conn, row, true).map(Some)
}

fn replay_movement(
    conn: &Connection,
    request: &CashMovementRequest,
    reason: &str,
) -> Result<Option<Shift>, String> {
    let found = load_movements(conn, "request_id = ?1", &[&request.request_id])?;
    let Some(movement) = found.into_iter().next() else {
        return Ok(None);
    };
    if movement.employee_id != request.employee_id
        || movement.shift_id != request.shift_id
        || movement.kind != request.kind
        || movement.amount_cents != request.amount_cents
        || movement.reason != reason
    {
        return Err(REUSED_REQUEST.into());
    }
    let row = load_shift_row(conn, movement.shift_id)?.ok_or(INCONSISTENT)?;
    summarize_shift(conn, row, true).map(Some)
}

fn replay_close(
    conn: &Connection,
    request: &CloseShiftRequest,
    note: &str,
) -> Result<Option<Shift>, String> {
    let row = conn
        .query_row(
            &format!("SELECT {SHIFT_COLUMNS} FROM shifts WHERE close_request_id = ?1"),
            [&request.request_id],
            shift_from_row,
        )
        .optional()
        .map_err(sql("Schicht konnte nicht gelesen werden"))?;
    let Some(row) = row else { return Ok(None) };
    let stored = shift_holdings(conn, row.id, true)?;
    if stored.len() != request.foreign_counts.len()
        || stored
            .iter()
            .any(|(code, value)| value.counted_units.as_ref() != request.foreign_counts.get(code))
    {
        return Err(REUSED_REQUEST.into());
    }
    if counts(conn, row.id, "close")? != request.cash_counts
        || row.closed_by_id != request.employee_id
        || row.id != request.shift_id
        || row.counted_cents != Some(request.counted_cents)
        || row.close_note != note
    {
        return Err(REUSED_REQUEST.into());
    }
    summarize_shift(conn, row, true).map(Some)
}

// ---------------------------------------------------------------------------
// Wiener Ortszeit (MEZ/MESZ nach EU-Regel) und UTC-Zeitpunkte.
// ---------------------------------------------------------------------------

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

fn days_in_month(y: i64, m: i64) -> i64 {
    days_from_civil(
        if m == 12 { y + 1 } else { y },
        if m == 12 { 1 } else { m + 1 },
        1,
    ) - days_from_civil(y, m, 1)
}

/// Tag (Epochentage) des letzten Sonntags im Monat.
fn last_sunday(y: i64, m: i64) -> i64 {
    let last = days_from_civil(y, m, days_in_month(y, m));
    // 1970-01-01 war ein Donnerstag (Wochentag 4, Sonntag = 0).
    last - (last + 4).rem_euclid(7)
}

/// Sommerzeit gilt um Mitternacht Ortszeit genau dann, wenn der Tag nach dem
/// letzten Märzsonntag und spätestens am letzten Oktobersonntag liegt.
fn vienna_midnight_offset_hours(day: i64) -> i64 {
    let (y, _, _) = civil_from_days(day);
    if day > last_sunday(y, 3) && day <= last_sunday(y, 10) {
        2
    } else {
        1
    }
}

fn format_utc(ms: i64) -> String {
    let day = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let (y, m, d) = civil_from_days(day);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

fn parse_date(value: &str) -> Result<i64, String> {
    static DATE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^(\d{4})-(\d{2})-(\d{2})$").unwrap());
    let invalid = || "Ungültiges Datum (erwartet JJJJ-MM-TT).".to_string();
    let caps = DATE.captures(value).ok_or_else(invalid)?;
    let num = |i: usize| caps[i].parse::<i64>().map_err(|_| invalid());
    let (y, m, d) = (num(1)?, num(2)?, num(3)?);
    if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return Err(invalid());
    }
    Ok(days_from_civil(y, m, d))
}

/// Wiener Uhrzeit inklusive der gewählten Endminute. Am Umstellungstag
/// schneiden wir beide UTC-Abschnitte getrennt bei 01:00 UTC ab. So fehlt
/// die übersprungene Stunde und die doppelte Stunde liefert beide Treffer.
fn search_bounds(query: &SalesQuery) -> Result<Option<[(String, String); 2]>, String> {
    let Some(date) = query
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        if query.time_from.is_some() || query.time_to.is_some() {
            return Err("Für Uhrzeiten bitte ein Datum wählen.".into());
        }
        return Ok(None);
    };
    let day = parse_date(date)?;
    let minute = |time: &str| {
        let invalid = "Ungültige Uhrzeit (HH:MM).";
        let [a, b, b':', c, d] = *time.as_bytes() else {
            return Err(invalid);
        };
        if ![a, b, c, d].iter().all(u8::is_ascii_digit) {
            return Err(invalid);
        }
        let hour = (a - b'0') * 10 + b - b'0';
        let min = (c - b'0') * 10 + d - b'0';
        if hour >= 24 || min >= 60 {
            return Err(invalid);
        }
        Ok(i64::from(hour) * 60 + i64::from(min))
    };
    let start = query
        .time_from
        .as_deref()
        .map(minute)
        .transpose()?
        .unwrap_or(0);
    let end = query
        .time_to
        .as_deref()
        .map(minute)
        .transpose()?
        .unwrap_or(1439)
        + 1;
    if start >= end {
        return Err("Endzeit liegt vor der Anfangszeit.".into());
    }
    let split = (day * 24 + 1) * 3_600_000;
    let instant =
        |offset_day, m| (day * 1440 + m - vienna_midnight_offset_hours(offset_day) * 60) * 60_000;
    Ok(Some([
        (
            format_utc(instant(day, start).min(split)),
            format_utc(instant(day, end).min(split)),
        ),
        (
            format_utc(instant(day + 1, start).max(split)),
            format_utc(instant(day + 1, end).max(split)),
        ),
    ]))
}

/// UTC-Grenzen `[from, to)` eines Wiener Kalendertags `YYYY-MM-DD`.
pub fn vienna_day_bounds(date: &str) -> Result<(String, String), String> {
    let day = parse_date(date)?;
    let start = |day: i64| (day * 24 - vienna_midnight_offset_hours(day)) * 3_600_000;
    Ok((format_utc(start(day)), format_utc(start(day + 1))))
}

/// Wiener Kalendertag `YYYY-MM-DD` eines UTC-Zeitpunkts.
fn vienna_date(instant: &str) -> Result<String, String> {
    let at = normalize_instant(instant)?;
    let day = parse_date(&at[..10])?;
    // Wien liegt UTC voraus: der Ortstag ist der UTC-Tag oder der folgende.
    for candidate in [day + 1, day] {
        let (y, m, d) = civil_from_days(candidate);
        let date = format!("{y:04}-{m:02}-{d:02}");
        if let Ok((from, to)) = vienna_day_bounds(&date) {
            if from <= at && at < to {
                return Ok(date);
            }
        }
    }
    Err("Ungültiger Zeitpunkt.".into())
}

/// Normalisiert einen UTC-Zeitpunkt `YYYY-MM-DDTHH:MM:SS[.fff]Z` auf das
/// gespeicherte Format mit Millisekunden.
pub(super) fn normalize_instant(value: &str) -> Result<String, String> {
    static INSTANT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(\d{4}-\d{2}-\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,3}))?Z$")
            .unwrap()
    });
    let invalid =
        || "Ungültiger Zeitpunkt (erwartet UTC, z. B. 2026-12-18T23:00:00.000Z).".to_string();
    let caps = INSTANT.captures(value).ok_or_else(invalid)?;
    let day = parse_date(&caps[1]).map_err(|_| invalid())?;
    let num = |i: usize| caps[i].parse::<i64>().map_err(|_| invalid());
    let (h, min, s) = (num(2)?, num(3)?, num(4)?);
    if h > 23 || min > 59 || s > 59 {
        return Err(invalid());
    }
    let ms = match caps.get(5) {
        Some(frac) => format!("{:0<3}", frac.as_str())
            .parse::<i64>()
            .map_err(|_| invalid())?,
        None => 0,
    };
    Ok(format_utc(
        day * 86_400_000 + ((h * 60 + min) * 60 + s) * 1000 + ms,
    ))
}

fn parse_number(value: &str) -> Result<i64, String> {
    let trimmed = value.trim();
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed).trim();
    let invalid = || "Bitte eine gültige Beleg- oder Stornonummer eingeben.".to_string();
    if digits.is_empty() || digits.len() > 18 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(invalid());
    }
    let number: i64 = digits.parse().map_err(|_| invalid())?;
    if number <= 0 {
        return Err(invalid());
    }
    Ok(number)
}

const HEADER_COLUMNS: &str = "id, request_id, created_at, is_demo_bar_sale, total_cents, note, \
     discount_cents, change_cents, parked_order_id, is_reversal, reversal_of_sale_id, reversal_reason";

fn load_reversal_of(conn: &Connection, sale_id: i64) -> Result<Option<SaleHeader>, String> {
    conn.query_row(
        &format!("SELECT {HEADER_COLUMNS} FROM sales WHERE reversal_of_sale_id = ?1"),
        [sale_id],
        SaleHeader::from_row,
    )
    .optional()
    .map_err(sql("Stornostatus konnte nicht gelesen werden"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptBusiness {
    pub name: String,
    pub address: String,
    pub register_id: String,
}

pub(super) fn receipt_business(conn: &Connection, sale_id: i64) -> Result<ReceiptBusiness, String> {
    conn.query_row("SELECT name,address,register_id FROM receipt_profiles WHERE first_sale_id <= ?1 ORDER BY first_sale_id DESC LIMIT 1", [sale_id], |r| Ok(ReceiptBusiness {
        name: r.get(0)?, address: r.get(1)?, register_id: r.get(2)?,
    })).map_err(sql("Belegkopf konnte nicht gelesen werden"))
}

fn pending_movement(conn: &Connection) -> Result<Option<CashMovementRequest>, String> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT request_id, payload FROM pending_movement WHERE slot=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql("Offene Bewegung konnte nicht gelesen werden"))?;
    row.map(|(id, json)| {
        let request: CashMovementRequest = serde_json::from_str(&json).map_err(|_| INCONSISTENT)?;
        check_movement_request(&request)?;
        if id != request.request_id || open_shift_id(conn)? != Some(request.shift_id) {
            return Err(INCONSISTENT.into());
        }
        Ok(request)
    })
    .transpose()
}

impl Store {
    pub fn pending_movement(&self) -> Result<Option<CashMovementRequest>, String> {
        pending_movement(&*self.lock()?)
    }

    pub fn prepare_movement(&self, request: &CashMovementRequest) -> Result<(), String> {
        check_movement_request(request)?;
        self.write_once(
            |tx| match pending_movement(tx)? {
                Some(existing) if existing == *request => Ok(Some(())),
                Some(_) => Err("Bitte zuerst die letzte Kassenbewegung abgleichen.".into()),
                None => Ok(None),
            },
            |tx| {
                ensure_request_unused(tx, &request.request_id)?;
                if open_shift_id(tx)? != Some(request.shift_id) {
                    return Err(NO_OPEN_SHIFT.into());
                }
                let payload = serde_json::to_string(request).map_err(|_| INCONSISTENT)?;
                tx.execute(
                    "INSERT INTO pending_movement VALUES (1,?1,?2)",
                    params![request.request_id, payload],
                )
                .map_err(sql("Bewegung konnte nicht vorgemerkt werden"))?;
                Ok(())
            },
        )
    }

    pub fn acknowledge_movement(&self, id: &str, booked: bool) -> Result<(), String> {
        self.write_once(
            |tx| Ok(pending_movement(tx)?.is_none().then_some(())),
            |tx| {
                let request = pending_movement(tx)?.ok_or(INCONSISTENT)?;
                if request.request_id != id
                    || replay_movement(tx, &request, request.reason.trim())?.is_some() != booked
                {
                    return Err(
                        "Status der Bewegung hat sich geändert. Bitte erneut prüfen.".into(),
                    );
                }
                tx.execute("DELETE FROM pending_movement WHERE slot=1", [])
                    .map_err(sql("Abgleich fehlgeschlagen"))?;
                Ok(())
            },
        )
    }

    /// Prüft eine Sicherungskopie der Verkaufsdatei ausschließlich lesend
    /// gegen ihr Buchungsjournal. Ein widersprüchlicher Bestand schlägt fehl.
    pub(crate) fn verify_journal(conn: &Connection) -> Result<(), String> {
        super::fiscal::verify(conn)?;
        pending_movement(conn)?;
        check_journal_values(conn)
    }

    /// Wiener Kalendertage mit mindestens einer Journalzeile, aufsteigend.
    pub fn booking_days(&self) -> Result<Vec<String>, String> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT DISTINCT substr(created_at, 1, 13) FROM journal_entries ORDER BY 1")
            .map_err(sql("Buchungstage konnten nicht gelesen werden"))?;
        let hours = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(sql("Buchungstage konnten nicht gelesen werden"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql("Buchungstage konnten nicht gelesen werden"))?;
        let mut days = std::collections::BTreeSet::new();
        // Wiener Ortszeit weicht immer um ganze Stunden von UTC ab.
        for hour in hours {
            days.insert(vienna_date(&format!("{hour}:00:00Z"))?);
        }
        Ok(days.into_iter().collect())
    }

    pub fn business(&self) -> Result<ReceiptBusiness, String> {
        let conn = self.lock()?;
        receipt_business(&conn, i64::MAX)
    }

    /// Speichert den Belegkopf ab der nächsten Belegnummer. Ein unveränderter
    /// Kopf (auch als Wiederholung) schreibt nichts und erhöht keinen Datenstand.
    pub fn save_business(&self, business: &ReceiptBusiness) -> Result<(), String> {
        let business = check_business(business)?;
        self.write_once(
            |tx| Ok((receipt_business(tx, i64::MAX)? == business).then_some(())),
            |tx| {
                super::fiscal::require_demo(tx)?;
                tx.execute(
                    "INSERT INTO receipt_profiles VALUES ((SELECT COALESCE(MAX(id),0)+1 FROM sales),?1,?2,?3)
                     ON CONFLICT(first_sale_id) DO UPDATE SET name=excluded.name,address=excluded.address,register_id=excluded.register_id",
                    params![business.name, business.address, business.register_id],
                )
                .map_err(sql("Belegkopf konnte nicht gespeichert werden"))?;
                Ok(())
            },
        )
    }

    /// `true`, wenn der geltende Belegkopf bereits dem angegebenen entspricht.
    pub fn replayed_business(&self, business: &ReceiptBusiness) -> Result<bool, String> {
        let business = check_business(business)?;
        Ok(receipt_business(&*self.lock()?, i64::MAX)? == business)
    }

    pub(super) fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.conn
            .lock()
            .map_err(|_| "Datenbanksperre ist beschädigt".to_string())
    }

    /// Schreibt in einer Transaktion mit Generationswechsel. Eine inzwischen
    /// neuere Schemaversion wird nie beschrieben. Zuerst wird innerhalb
    /// derselben Immediate-Transaktion eine bereits gebuchte Wiederholung
    /// erkannt und ohne Änderung und ohne neuen Datenstand zurückgegeben.
    pub(super) fn write_once<T>(
        &self,
        replay: impl FnOnce(&Connection) -> Result<Option<T>, String>,
        action: impl FnOnce(&Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut conn = self.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Transaktion konnte nicht gestartet werden: {e}"))?;
        if ensure_known_schema(&tx)? != SCHEMA_VERSION {
            return Err(NEWER_SCHEMA.into());
        }
        if let Some(value) = replay(&tx)? {
            return Ok(value);
        }
        let value = action(&tx)?;
        bump_generation(&tx)?;
        tx.commit()
            .map_err(|e| format!("Transaktion konnte nicht abgeschlossen werden: {e}"))?;
        Ok(value)
    }

    /// Liefert die offene Schicht mit aktuellem Sollbestand.
    pub fn current_shift(&self) -> Result<Option<Shift>, String> {
        let conn = self.lock()?;
        let Some(id) = open_shift_id(&conn)? else {
            return Ok(None);
        };
        let row = load_shift_row(&conn, id)?.ok_or(INCONSISTENT)?;
        summarize_shift(&conn, row, true).map(Some)
    }

    /// Prüft, ob eine Schicht offen ist (Voraussetzung für neue Zahlungen).
    pub fn has_open_shift(&self) -> Result<bool, String> {
        let conn = self.lock()?;
        Ok(open_shift_id(&conn)?.is_some())
    }

    /// Abgeschlossene Schichten, neueste zuerst, stabil vor `before_id`.
    pub fn list_shifts(&self, before_id: Option<i64>) -> Result<ShiftsPage, String> {
        let conn = self.lock()?;
        let mut rows: Vec<ShiftRow> = {
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT {SHIFT_COLUMNS} FROM shifts WHERE open_slot IS NULL AND id < ?1 \
                     ORDER BY id DESC LIMIT ?2"
                ))
                .map_err(sql("Schichten konnten nicht gelesen werden"))?;
            let rows = stmt
                .query_map(
                    params![before_id.unwrap_or(i64::MAX), (SHIFTS_PAGE_SIZE + 1) as i64],
                    shift_from_row,
                )
                .map_err(sql("Schichten konnten nicht gelesen werden"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(sql("Schichten konnten nicht gelesen werden"))?;
            rows
        };
        let has_more = rows.len() > SHIFTS_PAGE_SIZE;
        rows.truncate(SHIFTS_PAGE_SIZE);
        let shifts = rows
            .into_iter()
            .map(|row| summarize_shift(&conn, row, false))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ShiftsPage { shifts, has_more })
    }

    /// Wiederholung einer bereits gebuchten Eröffnung (gleiche ID, gleicher
    /// Betrag) ohne Schreibzugriff, sonst `None`. Prüft die Eingabe vorab.
    pub fn replayed_open_shift(&self, request: &OpenShiftRequest) -> Result<Option<Shift>, String> {
        check_open_request(request)?;
        replay_open(&*self.lock()?, request)
    }

    /// Wiederholung einer bereits gebuchten Bewegung ohne Schreibzugriff.
    pub fn replayed_cash_movement(
        &self,
        request: &CashMovementRequest,
    ) -> Result<Option<Shift>, String> {
        let reason = check_movement_request(request)?;
        replay_movement(&*self.lock()?, request, reason)
    }

    /// Wiederholung eines bereits gebuchten Abschlusses ohne Schreibzugriff.
    pub fn replayed_close_shift(
        &self,
        request: &CloseShiftRequest,
    ) -> Result<Option<Shift>, String> {
        let note = check_close_request(request)?;
        replay_close(&*self.lock()?, request, note)
    }

    /// Eröffnet eine Schicht. Es ist höchstens eine Schicht offen. Eine
    /// Wiederholung wird in derselben Schreibtransaktion erkannt und erhöht
    /// den Datenstand nicht.
    pub fn open_shift(&self, request: &OpenShiftRequest) -> Result<Shift, String> {
        check_open_request(request)?;
        self.write_once(
            |tx| replay_open(tx, request),
            |tx| {
                ensure_request_unused(tx, &request.request_id)?;
                super::fiscal::require_open(tx)?;
                if open_shift_id(tx)?.is_some() {
                    return Err("Es ist bereits eine Schicht offen.".into());
                }
                let opened_at: String = tx
                    .query_row(&format!("SELECT {NOW}"), [], |r| r.get(0))
                    .map_err(sql("Zeitpunkt konnte nicht bestimmt werden"))?;
                tx.execute(
                    "INSERT INTO shifts (open_request_id, opened_at, opening_cents, open_slot,opened_by_id,opened_by_name) \
                     VALUES (?1, ?2, ?3, 1,?4,?5)",
                    params![request.request_id, opened_at, request.opening_cents,request.employee_id,super::staff::snapshot(tx,request.employee_id.as_deref())?],
                )
                .map_err(sql("Schicht konnte nicht eröffnet werden"))?;
                let shift_id = tx.last_insert_rowid();
                write_counts(tx,shift_id,"open",&request.cash_counts,request.opening_cents)?;
                journal_shift_event(
                    tx,
                    JournalKind::ShiftOpen,
                    shift_id,
                    request.opening_cents,
                    &opened_at,
                )?;
                let row = load_shift_row(tx, shift_id)?.ok_or(INCONSISTENT)?;
                summarize_shift(tx, row, true)
            },
        )
    }

    /// Bucht eine begründete Einlage oder Entnahme in der offenen Schicht.
    /// Eine Entnahme darf den Sollbestand nicht unterschreiten. Liefert die
    /// Schicht der Bewegung (auch bei Wiederholung nach Schichtabschluss).
    pub fn cash_movement(&self, request: &CashMovementRequest) -> Result<Shift, String> {
        let reason = check_movement_request(request)?;
        self.write_once(
            |tx| replay_movement(tx, request, reason),
            |tx| {
                ensure_request_unused(tx, &request.request_id)?;
                let shift_id = open_shift_id(tx)?.ok_or(NO_OPEN_SHIFT)?;
                if shift_id != request.shift_id {
                    return Err("Die Schicht hat gewechselt. Bitte Kassenstand prüfen.".into());
                }
                let row = load_shift_row(tx, shift_id)?.ok_or(INCONSISTENT)?;
                let current = summarize_shift(tx, row, true)?;
                if request.kind == CashMovementKind::Deposit {
                    add(current.deposits_cents, request.amount_cents)?;
                    add(current.expected_cents, request.amount_cents)?;
                } else if request.amount_cents > current.expected_cents {
                    return Err("Die Entnahme übersteigt den erwarteten Kassenbestand.".to_string());
                }
                let created_at: String = tx
                    .query_row(&format!("SELECT {NOW}"), [], |r| r.get(0))
                    .map_err(sql("Zeitpunkt konnte nicht bestimmt werden"))?;
                tx.execute(
                    "INSERT INTO cash_movements (request_id, shift_id, created_at, kind, amount_cents, reason,employee_id,employee_name) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6,?7,?8)",
                    params![
                        request.request_id,
                        shift_id,
                        created_at,
                        request.kind.as_str(),
                        request.amount_cents,
                        reason,request.employee_id,super::staff::snapshot(tx,request.employee_id.as_deref())?
                    ],
                )
                .map_err(sql("Kassenbewegung konnte nicht gespeichert werden"))?;
                let movement_id = tx.last_insert_rowid();
                let (kind, signed) = match request.kind {
                    CashMovementKind::Deposit => (JournalKind::Deposit, request.amount_cents),
                    CashMovementKind::Withdrawal => {
                        (JournalKind::Withdrawal, -request.amount_cents)
                    }
                };
                tx.execute(
                    "INSERT INTO journal_entries \
                     (created_at, kind, shift_id, sale_id, movement_id, amount_cents, cash_cents, legacy) \
                     VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?5, 0)",
                    params![created_at, kind.as_str(), shift_id, movement_id, signed],
                )
                .map_err(sql("Journalzeile konnte nicht gespeichert werden"))?;
                let row = load_shift_row(tx, shift_id)?.ok_or(INCONSISTENT)?;
                summarize_shift(tx, row, true)
            },
        )
    }

    /// Schließt die offene Schicht mit gezähltem Istbestand. Sollbestand und
    /// Differenz werden aus geprüften Belegen berechnet und gespeichert.
    /// Offene Zahlungsvorgänge prüft die Kasse vorher ([`crate::checkout`]).
    pub fn close_shift(&self, request: &CloseShiftRequest) -> Result<Shift, String> {
        let note = check_close_request(request)?;
        self.write_once(
            |tx| replay_close(tx, request, note),
            |tx| {
                ensure_request_unused(tx, &request.request_id)?;
                let row = load_shift_row(tx, request.shift_id)?.ok_or("Schicht nicht gefunden.")?;
                if !row.is_open {
                    return Err("Diese Schicht ist bereits abgeschlossen.".into());
                }
                let current = summarize_shift(tx, row, true)?;
                save_holdings(tx,request,&current.foreign)?;
                let difference = sub(request.counted_cents, current.expected_cents)?;
                let closed_at: String = tx
                    .query_row(&format!("SELECT {NOW}"), [], |r| r.get(0))
                    .map_err(sql("Zeitpunkt konnte nicht bestimmt werden"))?;
                write_counts(tx,request.shift_id,"close",&request.cash_counts,request.counted_cents)?;
                let updated = tx
                    .execute(
                        "UPDATE shifts SET open_slot = NULL, close_request_id = ?2, closed_at = ?3, \
                         counted_cents = ?4, expected_cents = ?5, difference_cents = ?6, close_note = ?7,closed_by_id=?8,closed_by_name=?9 \
                         WHERE id = ?1 AND open_slot = 1",
                        params![
                            request.shift_id,
                            request.request_id,
                            closed_at,
                            request.counted_cents,
                            current.expected_cents,
                            difference,
                            note,request.employee_id,super::staff::snapshot(tx,request.employee_id.as_deref())?
                        ],
                    )
                    .map_err(sql("Schicht konnte nicht geschlossen werden"))?;
                if updated != 1 {
                    return Err("Schicht konnte nicht geschlossen werden.".into());
                }
                journal_shift_event(
                    tx,
                    JournalKind::ShiftClose,
                    request.shift_id,
                    request.counted_cents,
                    &closed_at,
                )?;
                let row = load_shift_row(tx, request.shift_id)?.ok_or(INCONSISTENT)?;
                summarize_shift(tx, row, true)
            },
        )
    }

    /// Vollständiger, geprüfter Beleg (Original oder Storno) zur Verkaufsnummer.
    pub fn get_receipt(&self, sale_id: i64) -> Result<SaleRecord, String> {
        if sale_id <= 0 {
            return Err("Beleg nicht gefunden.".into());
        }
        let conn = self.lock()?;
        let header = load_sale_header_by_id(&conn, sale_id)?.ok_or("Beleg nicht gefunden.")?;
        let reversal = if header.is_reversal {
            None
        } else {
            load_reversal_of(&conn, header.id)?
        };
        build_sale_record(&conn, header, reversal)
    }

    /// Sucht Originalbelege über den gesamten Bestand. Eine Stornonummer
    /// findet ihr Original (mit verknüpfter Gegenbuchung). Ein Wiener Datum
    /// findet Originale, die an diesem Tag gebucht oder storniert wurden.
    /// Neueste zuerst; `before_id` setzt die Seite stabil fort.
    pub fn search_sales(&self, query: &SalesQuery) -> Result<SalesPage, String> {
        let conn = self.lock()?;
        let number = match query.number.as_deref().map(str::trim) {
            Some(value) if !value.is_empty() => {
                let explicit = ["V-", "S-"]
                    .iter()
                    .find_map(|prefix| value.strip_prefix(prefix));
                let number = parse_number(explicit.unwrap_or(value))?;
                if explicit.is_none() && super::fiscal::report_start(&conn)?.is_some() {
                    // Kein Rückfall auf die Vorgangsnummer bei Sonderbelegen oder fehlendem Treffer.
                    let id: Option<i64> = conn.query_row(
                        "SELECT sale_id FROM fiscal_receipts WHERE number=? AND sale_id IS NOT NULL",
                        [number], |r|r.get(0)
                    ).optional().map_err(sql("Fiskalbeleg konnte nicht gesucht werden"))?;
                    Some(id.unwrap_or(0))
                } else if explicit.is_some() {
                    let reversal = value.starts_with("S-");
                    let matches: bool = conn
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM sales WHERE id=? AND is_reversal=?)",
                            params![number, reversal],
                            |r| r.get(0),
                        )
                        .map_err(sql("Vorgang konnte nicht gesucht werden"))?;
                    Some(if matches { number } else { 0 })
                } else {
                    Some(number)
                }
            }
            _ => None,
        };
        let bounds = search_bounds(query)?;
        let (from, to, later, until) = match &bounds {
            Some([(a, b), (c, d)]) => (Some(a), Some(b), Some(c), Some(d)),
            None => (None, None, None, None),
        };
        let at = "strftime('%Y-%m-%dT%H:%M:%fZ', {}.created_at)";
        let s_at = at.replace("{}", "s");
        let r_at = at.replace("{}", "r");
        let mut headers: Vec<SaleHeader> = {
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT {HEADER_COLUMNS} FROM sales s WHERE s.is_reversal = 0 AND s.id < ?1 \
                     AND (?2 IS NULL OR s.id = ?2 OR s.id = \
                          (SELECT reversal_of_sale_id FROM sales WHERE id = ?2 AND is_reversal = 1)) \
                     AND (?6 IS NULL OR s.total_cents = ?6) \
                     AND (?3 IS NULL OR ({s_at} >= ?3 AND {s_at} < ?4) OR ({s_at} >= ?7 AND {s_at} < ?8) OR EXISTS(\
                          SELECT 1 FROM sales r WHERE r.reversal_of_sale_id = s.id \
                          AND (({r_at} >= ?3 AND {r_at} < ?4) OR ({r_at} >= ?7 AND {r_at} < ?8)))) \
                     ORDER BY s.id DESC LIMIT ?5"
                ))
                .map_err(sql("Belege konnten nicht gesucht werden"))?;
            let rows = stmt
                .query_map(
                    params![
                        query.before_id.unwrap_or(i64::MAX),
                        number,
                        from,
                        to,
                        (SALES_PAGE_SIZE + 1) as i64,
                        query.amount_cents,
                        later,
                        until
                    ],
                    SaleHeader::from_row,
                )
                .map_err(sql("Belege konnten nicht gesucht werden"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(sql("Belege konnten nicht gesucht werden"))?;
            rows
        };
        let has_more = headers.len() > SALES_PAGE_SIZE;
        headers.truncate(SALES_PAGE_SIZE);
        let mut sales = Vec::with_capacity(headers.len());
        for header in headers {
            let reversal = load_reversal_of(&conn, header.id)?;
            sales.push(build_sale_record(&conn, header, reversal)?);
        }
        Ok(SalesPage { sales, has_more })
    }

    /// Tagesbericht über das UTC-Intervall `[from, to)`. Alle Summen stammen
    /// aus vollständig geprüften Belegen und werden mit dem Buchungsjournal
    /// abgeglichen; Abweichungen sperren den Bericht.
    #[cfg(test)]
    pub fn daily_report(&self, from: &str, to: &str) -> Result<DailyReport, String> {
        self.period(from, to, None, true)
    }

    pub fn period(
        &self,
        from: &str,
        to: &str,
        employee: Option<&str>,
        detail: bool,
    ) -> Result<DailyReport, String> {
        // Die vollständige Prüfung muss vor jeder personenbezogenen Auswahl erfolgreich sein.
        if employee.is_some() {
            self.period(from, to, None, false)?;
        }
        let from = normalize_instant(from)?;
        let to = normalize_instant(to)?;
        if from >= to {
            return Err("Der Berichtszeitraum ist leer.".into());
        }
        let conn = self.lock()?;
        let start = super::fiscal::report_start(&conn)?
            .map(format_utc)
            .filter(|at| at < &to);
        let fiscal = start.is_some();
        let from = start.map_or_else(|| from.clone(), |at| at.max(from.clone()));
        let employee_name = employee
            .map(|id| {
                conn.query_row("SELECT name FROM employees WHERE id=?", [id], |r| {
                    r.get::<_, String>(0)
                })
                .map_err(|_| "Mitarbeiter nicht gefunden.")
            })
            .transpose()?;
        let filter = "created_at>=?1 AND created_at<?2";
        let journal = load_journal(
            &conn,
            &format!(
                "{filter} AND (?3 IS NULL OR sale_id IN (SELECT id FROM sales WHERE employee_id=?3)
           OR movement_id IN (SELECT id FROM cash_movements WHERE employee_id=?3))"
            ),
            &[&from, &to, &employee],
        )?;
        let cash_movements = load_movements(
            &conn,
            &format!("{filter} AND (?3 IS NULL OR employee_id=?3)"),
            &[&from, &to, &employee],
        )?;
        check_movements(&journal, &cash_movements)?;

        let mut foreign = Holdings::new();
        let mut sales = ReportAmounts::default();
        let mut reversals = ReportAmounts::default();
        let mut payments: BTreeMap<&'static str, (PaymentMethod, i64, i64)> = BTreeMap::new();
        let mut vat: BTreeMap<i64, (VatAmounts, VatAmounts)> = BTreeMap::new();
        let mut receipts = Vec::new();
        let mut deposits_cents = 0i64;
        let mut withdrawals_cents = 0i64;
        let mut cash_flow_cents = 0i64;
        let mut tip_cents = 0i64;
        let mut card_refunds_confirmed_cents = 0i64;
        let mut open_card_refund_cents = 0i64;
        let mut confirmed_card_refunds = Vec::new();

        for entry in &journal {
            tip_cents = add(tip_cents, entry.tip_cents)?;
            cash_flow_cents = add(cash_flow_cents, entry.cash_cents)?;
            match entry.kind {
                JournalKind::Sale | JournalKind::Reversal => {
                    let (verified, cash, card) = verify_with_journal(&conn, entry)?;
                    let is_reversal = entry.kind == JournalKind::Reversal;
                    let bucket = if is_reversal {
                        &mut reversals
                    } else {
                        &mut sales
                    };
                    bucket.count += 1;
                    bucket.gross_cents = add(bucket.gross_cents, verified.header.total_cents)?;
                    for row in &verified.vat {
                        bucket.net_cents = add(bucket.net_cents, row.net_cents)?;
                        bucket.vat_cents = add(bucket.vat_cents, row.vat_cents)?;
                        let slot = vat.entry(row.vat_rate).or_default();
                        let target = if is_reversal {
                            &mut slot.1
                        } else {
                            &mut slot.0
                        };
                        target.gross_cents = add(target.gross_cents, row.gross_cents)?;
                        target.net_cents = add(target.net_cents, row.net_cents)?;
                        target.vat_cents = add(target.vat_cents, row.vat_cents)?;
                    }
                    for payment in &verified.payments {
                        if let Some(f) = &payment.foreign {
                            let h = foreign.entry(f.currency.clone()).or_default();
                            h.units = add(h.units, f.units)?;
                            h.euro_cents = add(h.euro_cents, payment.tendered_cents)?;
                        }
                        let slot = payments.entry(payment.method.as_str()).or_insert((
                            payment.method,
                            0,
                            0,
                        ));
                        if is_reversal {
                            slot.2 = add(slot.2, payment.amount_cents)?;
                            if payment.method == PaymentMethod::Card
                                && payment.refund_status != REFUND_CONFIRMED
                            {
                                open_card_refund_cents =
                                    sub(open_card_refund_cents, payment.amount_cents)?;
                            }
                        } else {
                            slot.1 = add(slot.1, payment.amount_cents)?;
                        }
                    }
                    let card_refund_confirmed_at = match verified
                        .payments
                        .iter()
                        .find(|p| is_reversal && p.refund_status == REFUND_CONFIRMED)
                    {
                        Some(p) => Some(stored_instant(
                            &conn,
                            p.refund_confirmed_at.as_deref().ok_or(INCONSISTENT)?,
                        )?),
                        None => None,
                    };
                    receipts.push(ReportReceipt {
                        terminal: None,
                        tip_cents: entry.tip_cents,
                        sale_id: verified.header.id,
                        created_at: entry.created_at.clone(),
                        is_reversal,
                        reversal_of_sale_id: verified.header.reversal_of_sale_id,
                        shift_id: entry.shift_id,
                        total_cents: verified.header.total_cents,
                        cash_cents: cash,
                        card_cents: card,
                        card_refund_confirmed_at,
                    });
                }
                JournalKind::CardRefund => {
                    // Erstattung kann an einem späteren Tag als das Storno bestätigt werden.
                    let id = entry.sale_id.ok_or(INCONSISTENT)?;
                    let header = load_sale_header_by_id(&conn, id)?.ok_or(INCONSISTENT)?;
                    let verified = verify_reversal_sale(&conn, &header)?;
                    let card = verified
                        .payments
                        .iter()
                        .find(|p| p.refund_status == REFUND_CONFIRMED)
                        .ok_or(INCONSISTENT)?;
                    let at = card.refund_confirmed_at.as_deref().ok_or(INCONSISTENT)?;
                    if card.amount_cents != entry.amount_cents
                        || entry.cash_cents != 0
                        || stored_instant(&conn, at)? != entry.created_at
                    {
                        return Err(INCONSISTENT.into());
                    }
                    card_refunds_confirmed_cents =
                        sub(card_refunds_confirmed_cents, entry.amount_cents)?;
                    confirmed_card_refunds.push(ConfirmedCardRefund {
                        sale_id: id,
                        confirmed_at: entry.created_at.clone(),
                        amount_cents: sub(0, entry.amount_cents)?,
                    });
                }
                JournalKind::Deposit => deposits_cents = add(deposits_cents, entry.cash_cents)?,
                JournalKind::Withdrawal => {
                    withdrawals_cents = sub(withdrawals_cents, entry.cash_cents)?
                }
                JournalKind::ShiftOpen | JournalKind::ShiftClose => {}
            }
        }

        // Jeder Beleg im Zeitraum muss genau eine Journalzeile im Zeitraum haben.
        let stored: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sales WHERE strftime('%Y-%m-%dT%H:%M:%fZ', created_at) >= ?1 \
                 AND strftime('%Y-%m-%dT%H:%M:%fZ', created_at) < ?2 AND (?3 IS NULL OR employee_id=?3)",
                params![from, to,employee],
                |r| r.get(0),
            )
            .map_err(sql("Belege konnten nicht gezählt werden"))?;
        if stored != sales.count + reversals.count {
            return Err(INCONSISTENT.into());
        }
        let total = ReportAmounts {
            count: sales.count + reversals.count,
            gross_cents: add(sales.gross_cents, reversals.gross_cents)?,
            net_cents: add(sales.net_cents, reversals.net_cents)?,
            vat_cents: add(sales.vat_cents, reversals.vat_cents)?,
        };
        let payments = payments
            .into_values()
            .map(|(method, sales_cents, reversals_cents)| {
                Ok(PaymentTotal {
                    method,
                    sales_cents,
                    reversals_cents,
                    total_cents: add(sales_cents, reversals_cents)?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let vat = vat
            .into_iter()
            .map(|(vat_rate, (sales, reversals))| {
                Ok(VatTotal {
                    vat_rate,
                    total: VatAmounts {
                        gross_cents: add(sales.gross_cents, reversals.gross_cents)?,
                        net_cents: add(sales.net_cents, reversals.net_cents)?,
                        vat_cents: add(sales.vat_cents, reversals.vat_cents)?,
                    },
                    sales,
                    reversals,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let shifts = journal
            .iter()
            .filter(|e| matches!(e.kind, JournalKind::ShiftOpen | JournalKind::ShiftClose))
            .filter_map(|e| e.shift_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|id| {
                let row = load_shift_row(&conn, id)?.ok_or(INCONSISTENT)?;
                summarize_shift(&conn, row, false)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let groups = item_totals(&conn, &from, &to, employee, "category_id", "category_label")?;
        let articles = item_totals(&conn, &from, &to, employee, "product_id", "name")?;
        let journal_gross = journal
            .iter()
            .filter(|e| matches!(e.kind, JournalKind::Sale | JournalKind::Reversal))
            .try_fold(0, |sum, e| add(sum, e.amount_cents))?;
        let gross = total.gross_cents;
        if journal_gross != gross
            || groups
                .iter()
                .try_fold(0, |sum, r| add(sum, r.gross_cents))?
                != gross
            || articles
                .iter()
                .try_fold(0, |sum, r| add(sum, r.gross_cents))?
                != gross
            || payments
                .iter()
                .try_fold(0, |sum, r| add(sum, r.total_cents))?
                != gross
            || vat
                .iter()
                .try_fold(0, |sum, r| add(sum, r.total.gross_cents))?
                != gross
        {
            return Err(INCONSISTENT.into());
        }
        let bundles = offer_totals(&conn, &from, &to, employee, true)?;
        let open_prices = offer_totals(&conn, &from, &to, employee, false)?;
        let operators = operator_totals(&conn, &from, &to, employee)?;
        let mut shifts = shifts;
        if !detail {
            receipts.clear();
            confirmed_card_refunds.clear();
            for shift in &mut shifts {
                shift.movements.clear();
            }
        }
        Ok(DailyReport {
            foreign,
            detail,
            employee_name,
            groups,
            articles,
            bundles,
            open_prices,
            operators,
            checked_receipts: stored,
            journal_gross,
            drawer: drawer_counts(
                &conn,
                "created_at>=?1 AND created_at<?2 AND (?3 IS NULL OR employee_id=?3)",
                &[&from, &to, &employee],
            )?,
            fiscal,
            tip_cents,
            shifts,
            from,
            to,
            sales,
            reversals,
            total,
            payments,
            vat,
            receipts,
            cash_movements: if detail { cash_movements } else { vec![] },
            deposits_cents,
            withdrawals_cents,
            cash_flow_cents,
            card_refunds_confirmed_cents,
            open_card_refund_cents,
            confirmed_card_refunds,
            journal: if detail { journal } else { vec![] },
        })
    }
}

#[cfg(test)]
#[path = "operations_tests.rs"]
mod tests;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Keyboard {
    #[default]
    Auto,
    Always,
    Off,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub currencies: Vec<Currency>,
    pub keyboard: Keyboard,
    pub receipt_print: PrintPath,
    pub automatic: PrintRule,
    pub kitchen: KitchenRule,
    pub min_cents: i64,
    pub cash: bool,
    pub card: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrintPath {
    #[default]
    Dialog,
    Direct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrintRule {
    Never,
    #[default]
    Always,
    FromAmount,
    ByMethod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KitchenRule {
    #[default]
    Never,
    Always,
}

fn replay_settings(conn: &Connection, id: &str, payload: &str) -> Result<Option<()>, String> {
    validate_request_id(id)?;
    let saved: Option<String> = conn
        .query_row(
            "SELECT payload FROM settings_requests WHERE request_id=?",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql("Einstellungen konnten nicht geprüft werden"))?;
    match saved {
        None => Ok(None),
        Some(value) if value == payload => Ok(Some(())),
        _ => Err(REUSED_REQUEST.into()),
    }
}

impl Store {
    pub fn get_settings(&self) -> Result<Settings, String> {
        let json: Option<String> = self
            .lock()?
            .query_row("SELECT value FROM settings WHERE key='register'", [], |r| {
                r.get(0)
            })
            .optional()
            .map_err(sql("Einstellungen konnten nicht gelesen werden"))?;
        serde_json::from_str(json.as_deref().unwrap_or("{}"))
            .map_err(|_| "Ungültige Einstellungen.".into())
    }

    pub fn settings_saved(&self, id: &str, settings: &Settings) -> Result<bool, String> {
        let conn = self.lock()?;
        Ok(replay_settings(
            &conn,
            id,
            &serde_json::to_string(settings).map_err(|e| e.to_string())?,
        )?
        .is_some())
    }

    pub fn save_settings(&self, id: &str, settings: &Settings) -> Result<(), String> {
        let mut codes = std::collections::HashSet::new();
        for c in &settings.currencies {
            validate_visible_text(c.name.trim(), 60, "Währung")?;
            if !valid_code(&c.code)
                || !codes.insert(&c.code)
                || !(1..=MAX_TOTAL_CENTS).contains(&c.rate)
            {
                return Err(INVALID_CURRENCY.into());
            }
        }
        check_amount(
            settings.min_cents,
            "Druckgrenze",
            settings.automatic != PrintRule::FromAmount,
        )?;
        if settings.automatic == PrintRule::ByMethod && !settings.cash && !settings.card {
            return Err("Bitte eine Zahlungsart wählen.".into());
        }
        let payload = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        self.write_once(
            |tx| replay_settings(tx, id, &payload),
            |tx| {
                ensure_request_unused(tx, id)?;
                tx.execute("INSERT INTO settings_requests(request_id,payload) VALUES (?,?)", params![id, payload]).map_err(sql("Buchungs-ID konnte nicht gespeichert werden"))?;
                tx.execute("INSERT INTO settings(key,value) VALUES ('register',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [&payload]).map_err(sql("Einstellungen konnten nicht gespeichert werden"))?;
                Ok(())
            },
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawerCounts {
    total: i64,
    with_sale: i64,
    manual: i64,
}

fn drawer_counts(
    conn: &Connection,
    filter: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<DrawerCounts, String> {
    conn.query_row(
        &format!("SELECT COUNT(*),COUNT(sale_id) FROM drawer_openings WHERE {filter}"),
        args,
        |row| {
            let total = row.get(0)?;
            let with_sale = row.get(1)?;
            Ok(DrawerCounts {
                total,
                with_sale,
                manual: total - with_sale,
            })
        },
    )
    .map_err(sql("Ladenöffnungen konnten nicht gezählt werden"))
}

fn drawer_replay(
    db: &Connection,
    id: &str,
    sale: Option<i64>,
    employee: Option<&str>,
) -> Result<Option<bool>, String> {
    let same: Option<bool> = db
        .query_row(
            "SELECT sale_id IS ?2 AND employee_id IS ?3 FROM drawer_openings WHERE request_id=?1",
            params![id, sale, employee],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql("Ladenöffnung konnte nicht geprüft werden"))?;
    match same {
        Some(true) => Ok(Some(false)),
        Some(false) => Err(REUSED_REQUEST.into()),
        None => Ok(None),
    }
}

impl Store {
    pub fn drawer_started(
        &self,
        id: &str,
        sale: Option<i64>,
        employee: Option<&str>,
    ) -> Result<bool, String> {
        let db = self.lock()?;
        Ok(drawer_replay(&db, id, sale, employee)?.is_some())
    }
    pub fn start_drawer(
        &self,
        id: &str,
        sale: Option<i64>,
        employee: Option<&str>,
    ) -> Result<bool, String> {
        validate_request_id(id)?;
        self.write_once(
            |db| drawer_replay(db, id, sale, employee),
            |db| {
                ensure_request_unused(db, id)?;
                let shift = open_shift_id(db)?;
                let name = super::staff::snapshot(db, employee)?;
                let reason = if let Some(sale) = sale {
                    let valid: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM journal_entries WHERE sale_id=? AND shift_id IS ? AND kind IN ('sale','reversal') AND cash_cents<>0)", params![sale, shift], |r| r.get(0)).map_err(sql("Barbuchung konnte nicht geprüft werden"))?;
                    if !valid {
                        return Err("Keine passende Barbuchung.".into());
                    }
                    "sale"
                } else {
                    "manual"
                };
                db.execute(
                    &format!(
                        "INSERT INTO drawer_openings(request_id,created_at,shift_id,sale_id,employee_id,employee_name,reason)
                        VALUES (?,{NOW},?,?,?,?,?)"
                    ),
                    params![id, shift, sale, employee, name, reason],
                )
                .map_err(sql("Ladenöffnung konnte nicht vorgemerkt werden"))?;
                Ok(true)
            },
        )
    }

    pub fn finish_drawer(&self, id: &str, outcome: &str) -> Result<(), String> {
        self.write_once(
            |db| {
                let saved: Option<String> = db
                    .query_row(
                        "SELECT outcome FROM drawer_openings WHERE request_id=?",
                        [id],
                        |r| r.get(0),
                    )
                    .map_err(sql("Ladenöffnung fehlt"))?;
                match saved {
                    Some(value) if value == outcome => Ok(Some(())),
                    Some(_) => Err(REUSED_REQUEST.into()),
                    None => Ok(None),
                }
            },
            |db| {
                db.execute(
                    "UPDATE drawer_openings SET outcome=? WHERE request_id=? AND outcome IS NULL",
                    params![outcome, id],
                )
                .map_err(sql("Rückmeldung der Lade konnte nicht gespeichert werden"))?;
                Ok(())
            },
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemTotal {
    pub id: Option<String>,
    pub name: String,
    pub quantity: i64,
    pub gross_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperatorTotal {
    pub employee_id: String,
    pub name: String,
    pub sales: i64,
    pub revenue: i64,
    pub reversals: i64,
    pub reversal_cents: i64,
}

const REPORT_FILTER: &str = "strftime('%Y-%m-%dT%H:%M:%fZ',s.created_at)>=?1
    AND strftime('%Y-%m-%dT%H:%M:%fZ',s.created_at)<?2 AND (?3 IS NULL OR s.employee_id=?3)";

fn item_totals(
    conn: &Connection,
    from: &str,
    to: &str,
    employee: Option<&str>,
    id: &str,
    name: &str,
) -> Result<Vec<ItemTotal>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT l.{id},l.{name},
        SUM(CASE WHEN s.is_reversal THEN -l.quantity ELSE l.quantity END),SUM(l.discounted_gross_cents)
        FROM sale_lines l JOIN sales s ON l.sale_id=s.id WHERE {REPORT_FILTER}
        GROUP BY l.{id},l.{name} ORDER BY l.{name}"
        ))
        .map_err(sql("Gruppenprüfung fehlgeschlagen"))?;
    let rows = stmt
        .query_map(params![from, to, employee], |r| {
            Ok(ItemTotal {
                id: r.get(0)?,
                name: r.get(1)?,
                quantity: r.get(2)?,
                gross_cents: r.get(3)?,
            })
        })
        .map_err(sql("Gruppenprüfung fehlgeschlagen"))?;
    rows.collect::<Result<_, _>>()
        .map_err(sql("Gruppenprüfung fehlgeschlagen"))
}

fn operator_totals(
    conn: &Connection,
    from: &str,
    to: &str,
    employee: Option<&str>,
) -> Result<Vec<OperatorTotal>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT s.employee_id,s.employee_name,
        SUM(1-s.is_reversal),SUM(s.total_cents),SUM(s.is_reversal),SUM(s.is_reversal*s.total_cents)
        FROM sales s WHERE {REPORT_FILTER} AND s.employee_id IS NOT NULL
        GROUP BY s.employee_id,s.employee_name ORDER BY s.employee_name"
        ))
        .map_err(sql("Bediener fehlen"))?;
    let rows = stmt
        .query_map(params![from, to, employee], |r| {
            Ok(OperatorTotal {
                employee_id: r.get(0)?,
                name: r.get(1)?,
                sales: r.get(2)?,
                revenue: r.get(3)?,
                reversals: r.get(4)?,
                reversal_cents: r.get(5)?,
            })
        })
        .map_err(sql("Bediener fehlen"))?;
    rows.collect::<Result<_, _>>()
        .map_err(sql("Bediener fehlen"))
}

fn check_counts(items: &BTreeMap<i64, i64>, expected: i64) -> Result<(), String> {
    if items.is_empty() {
        return Ok(());
    }
    let total = items.iter().try_fold(0i64, |sum, (&value, &qty)| {
        if qty < 0
            || !matches!(
                value,
                50000
                    | 20000
                    | 10000
                    | 5000
                    | 2000
                    | 1000
                    | 500
                    | 200
                    | 100
                    | 50
                    | 20
                    | 10
                    | 5
                    | 2
                    | 1
            )
        {
            return None;
        }
        sum.checked_add(value.checked_mul(qty)?)
    });
    if total != Some(expected) {
        return Err("Die Münzliste stimmt nicht mit dem eingegebenen Betrag überein.".into());
    }
    Ok(())
}

fn write_counts(
    db: &Connection,
    id: i64,
    phase: &str,
    items: &BTreeMap<i64, i64>,
    expected: i64,
) -> Result<(), String> {
    check_counts(items, expected)?;
    for (value, qty) in items {
        db.execute("INSERT INTO shift_cash_counts(shift_id,phase,denomination_cents,quantity) VALUES(?,?,?,?)", params![id, phase, value, qty]).map_err(sql("Münzliste konnte nicht gespeichert werden"))?;
    }
    Ok(())
}

fn counts(db: &Connection, id: i64, phase: &str) -> Result<BTreeMap<i64, i64>, String> {
    let mut stmt = db.prepare("SELECT denomination_cents, quantity FROM shift_cash_counts WHERE shift_id=? AND phase=?").map_err(sql("Münzliste fehlt"))?;
    let rows = stmt
        .query_map(params![id, phase], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(sql("Münzliste fehlt"))?;
    rows.collect::<Result<_, _>>()
        .map_err(sql("Münzliste fehlt"))
}

fn offer_totals(
    conn: &Connection,
    from: &str,
    to: &str,
    employee: Option<&str>,
    bundles: bool,
) -> Result<Vec<ItemTotal>, String> {
    let query = if bundles {
        format!(
            "SELECT bundle_id,bundle_name,SUM(qty),SUM(gross) FROM (
            SELECT l.bundle_id,l.bundle_name,MAX(CASE WHEN s.is_reversal THEN -l.quantity ELSE l.quantity END) qty,
            SUM(l.discounted_gross_cents) gross FROM sale_lines l JOIN sales s ON l.sale_id=s.id
            WHERE {REPORT_FILTER} AND l.bundle_instance IS NOT NULL GROUP BY s.id,l.bundle_instance)
            GROUP BY bundle_id,bundle_name ORDER BY bundle_name"
        )
    } else {
        format!(
            "SELECT l.product_id,l.name,SUM(CASE WHEN s.is_reversal THEN -l.quantity ELSE l.quantity END),
            SUM(l.discounted_gross_cents) FROM sale_lines l JOIN sales s ON s.id=l.sale_id WHERE {REPORT_FILTER}
            AND l.open_price=1 GROUP BY l.product_id,l.name ORDER BY l.name"
        )
    };
    let mut stmt = conn.prepare(&query).map_err(sql("Sonderartikel fehlen"))?;
    let rows = stmt
        .query_map(params![from, to, employee], |r| {
            Ok(ItemTotal {
                id: r.get(0)?,
                name: r.get(1)?,
                quantity: r.get(2)?,
                gross_cents: r.get(3)?,
            })
        })
        .map_err(sql("Sonderartikel fehlen"))?;
    rows.collect::<Result<_, _>>()
        .map_err(sql("Sonderartikel fehlen"))
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Currency {
    pub code: String,
    pub name: String,
    pub rate: i64,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignCash {
    pub currency: String,
    pub units: i64,
    pub rate: i64,
}

const INVALID_CURRENCY: &str = "Währung, Betrag und Kurs prüfen.";

fn valid_code(code: &str) -> bool {
    code.len() == 3 && code != "EUR" && code.bytes().all(|c| c.is_ascii_uppercase())
}

pub(super) fn check_foreign(
    fx: Option<&ForeignCash>,
    method: PaymentMethod,
    tendered: i64,
) -> Result<(), String> {
    if let Some(f) = fx {
        // Kurs in Zehntausendstel Euro, beide Beträge in Hundertsteln.
        if method != PaymentMethod::Cash
            || !valid_code(&f.currency)
            || !(1..=MAX_TOTAL_CENTS).contains(&f.units)
            || !(1..=MAX_TOTAL_CENTS).contains(&f.rate)
            || i128::from(f.units) * i128::from(f.rate) / 10000 != i128::from(tendered)
        {
            return Err(INVALID_CURRENCY.into());
        }
    }
    Ok(())
}

pub(super) fn check_currency_settings(
    db: &Connection,
    payments: &[super::Payment],
) -> Result<(), String> {
    for f in payments.iter().filter_map(|p| p.foreign.as_ref()) {
        let json: String = db
            .query_row("SELECT value FROM settings WHERE key='register'", [], |r| {
                r.get(0)
            })
            .map_err(|_| INVALID_CURRENCY)?;
        let settings: Settings = serde_json::from_str(&json).map_err(|_| INVALID_CURRENCY)?;
        if !settings
            .currencies
            .iter()
            .any(|c| c.code == f.currency && c.active && c.rate == f.rate)
        {
            return Err(INVALID_CURRENCY.into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignTotal {
    pub units: i64,
    pub euro_cents: i64,
    pub counted_units: Option<i64>,
}

type Holdings = BTreeMap<String, ForeignTotal>;

fn shift_holdings(db: &Connection, shift: i64, closed: bool) -> Result<Holdings, String> {
    let mut stmt = db
        .prepare(
            "SELECT p.currency,SUM(p.foreign_units),SUM(p.tendered_cents)
         FROM payments p JOIN journal_entries j ON j.sale_id=p.sale_id
         WHERE j.kind='sale' AND j.shift_id=? AND p.currency IS NOT NULL GROUP BY p.currency",
        )
        .map_err(sql("Währungen fehlen"))?;
    let mut result = stmt
        .query_map([shift], |r| {
            Ok((
                r.get::<_, String>(0)?,
                ForeignTotal {
                    units: r.get(1)?,
                    euro_cents: r.get(2)?,
                    counted_units: None,
                },
            ))
        })
        .map_err(sql("Währungen fehlen"))?
        .collect::<Result<Holdings, _>>()
        .map_err(sql("Währungen fehlen"))?;
    let mut stmt = db.prepare("SELECT currency,expected_units,counted_units FROM shift_foreign_counts WHERE shift_id=?").map_err(sql("Fremdwährung fehlt"))?;
    let rows = stmt
        .query_map([shift], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(sql("Fremdwährung fehlt"))?;
    for row in rows {
        let (code, expected, counted) = row.map_err(|_| INCONSISTENT)?;
        let value = result.get_mut(&code).ok_or(INCONSISTENT)?;
        if !closed || value.units != expected || !(0..=MAX_TOTAL_CENTS).contains(&counted) {
            return Err(INCONSISTENT.into());
        }
        value.counted_units = Some(counted);
    }
    if result
        .values()
        .any(|v| !(1..=MAX_TOTAL_CENTS).contains(&v.units) || closed != v.counted_units.is_some())
    {
        return Err(INCONSISTENT.into());
    }
    Ok(result)
}

fn save_holdings(
    db: &Connection,
    req: &CloseShiftRequest,
    expected: &Holdings,
) -> Result<(), String> {
    if expected.len() != req.foreign_counts.len() {
        return Err(INVALID_CURRENCY.into());
    }
    for (code, v) in expected {
        let counted = req.foreign_counts.get(code).ok_or(INVALID_CURRENCY)?;
        check_amount(*counted, "Gezählter Fremdbetrag", true)?;
        db.execute("INSERT INTO shift_foreign_counts(shift_id,currency,expected_units,counted_units) VALUES(?,?,?,?)", params![req.shift_id, code, v.units, counted]).map_err(sql("Fremdwährung konnte nicht gespeichert werden"))?;
    }
    Ok(())
}
