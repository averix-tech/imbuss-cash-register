//! Tests für Buchungsjournal, Schichten, Belegsuche und Tagesbericht.

use super::*;
use crate::store::{
    Payment, ReverseSaleRequest, SaleLine, SaleRequest, SaleResult, MIGRATION_0001,
};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDb {
    path: PathBuf,
}

impl TempDb {
    fn new(name: &str) -> TempDb {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "imbuss-ops-test-{}-{name}-{id}.sqlite3",
            std::process::id()
        ));
        for suffix in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{suffix}", path.display()));
        }
        TempDb { path }
    }

    fn exec(&self, sql: &str) {
        Connection::open(&self.path)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    fn count(&self, sql: &str) -> i64 {
        Connection::open(&self.path)
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

fn line(product_id: &str, quantity: i64) -> SaleLine {
    let product = catalog::product(product_id).unwrap();
    SaleLine {
        bundle_id: None,
        bundle_instance: None,
        bundle_name: None,
        product_id: product.product_id,
        name: product.name,
        unit_price_cents: product.unit_price_cents,
        quantity,
        line_id: format!("{product_id}-{quantity}"),
        extras: Vec::new(),
        note: String::new(),
        vat_rate: product.vat_rate,
    }
}

fn price(product_id: &str) -> i64 {
    catalog::product(product_id).unwrap().unit_price_cents
}

/// Ein Kässkrainer und ein Radler; `cash` bar (mit `tendered`), Rest Karte.
fn sale_request(id: &str, cash: i64, tendered: i64) -> SaleRequest {
    let total = price("kaesekrainer") + price("radler");
    let mut payments = Vec::new();
    if cash > 0 {
        payments.push(Payment {
            foreign: None,
            method: PaymentMethod::Cash,
            amount_cents: cash,
            tendered_cents: tendered,
            tip_cents: 0,
            confirmed: true,
        });
    }
    if total > cash {
        payments.push(Payment {
            foreign: None,
            method: PaymentMethod::Card,
            amount_cents: total - cash,
            tendered_cents: total - cash,
            tip_cents: 0,
            confirmed: true,
        });
    }
    SaleRequest {
        employee_id: None,
        request_id: id.into(),
        lines: vec![line("kaesekrainer", 1), line("radler", 1)],
        note: String::new(),
        discount_cents: 0,
        payments,
        parked_order_id: None,
    }
}

fn total() -> i64 {
    price("kaesekrainer") + price("radler")
}

fn cash_sale(store: &Store, id: &str) -> SaleResult {
    store
        .save_demo_sale(sale_request(id, total(), total() + 1000))
        .unwrap()
}

fn reverse(store: &Store, id: &str, sale_id: i64) -> Result<SaleResult, String> {
    store.reverse_sale(&ReverseSaleRequest {
        employee_id: None,
        request_id: id.into(),
        sale_id,
        reason: "Retour".into(),
    })
}

fn open(store: &Store, id: &str, opening: i64) -> Shift {
    store
        .open_shift(&OpenShiftRequest {
            cash_counts: Default::default(),
            employee_id: None,
            request_id: id.into(),
            opening_cents: opening,
        })
        .unwrap()
}

fn movement(id: &str, kind: CashMovementKind, amount: i64) -> CashMovementRequest {
    CashMovementRequest {
        employee_id: None,
        shift_id: 1,
        request_id: id.into(),
        kind,
        amount_cents: amount,
        reason: "Wechselgeld".into(),
    }
}

fn close(id: &str, shift_id: i64, counted: i64) -> CloseShiftRequest {
    CloseShiftRequest {
        foreign_counts: Default::default(),
        cash_counts: Default::default(),
        employee_id: None,
        request_id: id.into(),
        shift_id,
        counted_cents: counted,
        note: String::new(),
    }
}

fn generation(db: &TempDb) -> i64 {
    db.count("SELECT generation FROM ledger_generation")
}

/// Verschiebt Belege und Journalzeilen (nur im Test, unter Umgehung der
/// Unveränderlichkeit) um `days` Tage in die Vergangenheit.
fn backdate(db: &TempDb, where_sales: &str, days: i64) {
    db.exec(&format!(
        "DROP TRIGGER journal_entries_no_update; \
         UPDATE sales SET created_at = strftime('%Y-%m-%dT%H:%M:%fZ', created_at, '-{days} days') WHERE {where_sales}; \
         UPDATE journal_entries SET created_at = strftime('%Y-%m-%dT%H:%M:%fZ', created_at, '-{days} days') \
         WHERE sale_id IN (SELECT id FROM sales WHERE {where_sales}) AND kind IN ('sale', 'reversal'); \
         CREATE TRIGGER journal_entries_no_update BEFORE UPDATE ON journal_entries \
         BEGIN SELECT RAISE(ABORT, 'Das Buchungsjournal ist unveränderlich.'); END;"
    ));
}

fn now_bounds(db: &TempDb) -> (String, String) {
    let conn = Connection::open(&db.path).unwrap();
    conn.query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-1 hour'), \
         strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+1 hour')",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

#[test]
fn legacy_sales_reversals_and_refunds_are_journaled_exactly_once() {
    let db = TempDb::new("legacy");
    let (sale_id, reversal_id) = {
        let store = Store::open(&db.path).unwrap();
        cash_sale(&store, "alt-bar");
        let card = store
            .save_demo_sale(sale_request("alt-split", 500, 2000))
            .unwrap();
        let reversal = reverse(&store, "alt-storno", card.sale_id).unwrap();
        store.confirm_card_refund(reversal.sale_id).unwrap();
        (card.sale_id, reversal.sale_id)
    };
    // Stand vor Phase 4: ohne Journal und Schichten.
    db.exec(
        "DROP TABLE journal_entries; DROP TABLE cash_movements; DROP TABLE shifts; \
             ALTER TABLE sales DROP COLUMN employee_id; ALTER TABLE sales DROP COLUMN employee_name; \
             DROP TABLE employee_requests; DROP TABLE employees; \
         PRAGMA user_version = 6;",
    );
    let journal = || {
        Connection::open(&db.path)
            .unwrap()
            .prepare("SELECT kind, sale_id, amount_cents, cash_cents, legacy, shift_id FROM journal_entries ORDER BY id")
            .unwrap()
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let expected = vec![
        ("sale".to_string(), 1, total(), total(), 1, None),
        ("sale".to_string(), sale_id, total(), 500, 1, None),
        ("reversal".to_string(), reversal_id, -total(), -500, 1, None),
        (
            "card_refund".to_string(),
            reversal_id,
            500 - total(),
            0,
            1,
            None,
        ),
    ];
    for _ in 0..2 {
        drop(Store::open(&db.path).unwrap());
        assert_eq!(journal(), expected);
    }
    // Erneuter Migrationslauf auf bestehendem Journal dupliziert nichts.
    db.exec("PRAGMA user_version = 6;");
    let store = Store::open(&db.path).unwrap();
    assert_eq!(journal(), expected);
    assert_eq!(db.count("PRAGMA user_version"), SCHEMA_VERSION);

    // Bericht: Kartenbestätigung erzeugt keinen zweiten Umsatz.
    let (from, to) = now_bounds(&db);
    let report = store.daily_report(&from, &to).unwrap();
    assert_eq!(report.sales.count, 2);
    assert_eq!(report.reversals.count, 1);
    assert_eq!(report.total.gross_cents, total());
    assert_eq!(report.card_refunds_confirmed_cents, total() - 500);
    assert_eq!(report.open_card_refund_cents, 0);
    assert_eq!(
        report.journal.iter().map(|e| e.revenue_cents).sum::<i64>(),
        report.total.gross_cents
    );
}

#[test]
fn phase_one_sales_are_journaled_on_migration() {
    let db = TempDb::new("phase1");
    db.exec(MIGRATION_0001);
    db.exec(&format!(
        "INSERT INTO sales (request_id, created_at, is_demo_bar_sale, total_cents) \
         VALUES ('p1', '2026-01-01 10:00:00', 1, {p}); \
         INSERT INTO sale_lines (sale_id, line_index, product_id, name, unit_price_cents, quantity, line_total_cents) \
         VALUES (1, 0, 'bosna', 'Bosna', {p}, 1, {p});",
        p = price("bosna")
    ));
    let store = Store::open(&db.path).unwrap();
    assert_eq!(
        db.count("SELECT COUNT(*) FROM journal_entries WHERE kind='sale' AND legacy=1 AND sale_id=1 AND created_at='2026-01-01T10:00:00.000Z'"),
        1
    );
    let report = store
        .daily_report("2025-12-31T23:00:00.000Z", "2026-01-01T23:00:00Z")
        .unwrap();
    assert_eq!(
        store.get_receipt(1).unwrap().created_at,
        "2026-01-01T10:00:00.000Z"
    );
    assert_eq!(report.sales.gross_cents, price("bosna"));
    assert_eq!(report.payments[0].total_cents, price("bosna"));
    // Ohne Journalzeile wird die Datei nicht geöffnet.
    drop(store);
    db.exec("DROP TRIGGER journal_entries_no_delete; DELETE FROM journal_entries;");
    assert_eq!(
        Store::open(&db.path).err().unwrap(),
        "Das Buchungsjournal ist unvollständig."
    );
}

#[test]
fn shift_lifecycle_reconciles_split_sales_movements_and_difference() {
    let db = TempDb::new("shift");
    let mut store = Store::open(&db.path).unwrap();
    store.require_shifts();
    assert_eq!(store.current_shift().unwrap(), None);
    assert_eq!(
        store
            .cash_movement(&movement("m0", CashMovementKind::Deposit, 100))
            .unwrap_err(),
        NO_OPEN_SHIFT
    );

    let g0 = generation(&db);
    let shift = open(&store, "s1", 10_000);
    assert_eq!(generation(&db), g0 + 1);
    // Wiederholung: gleiche Schicht, kein neuer Datenstand.
    assert_eq!(open(&store, "s1", 10_000), shift);
    assert_eq!(generation(&db), g0 + 1);
    assert!(store
        .open_shift(&OpenShiftRequest {
            cash_counts: Default::default(),
            employee_id: None,
            request_id: "s1".into(),
            opening_cents: 1
        })
        .is_err());
    assert_eq!(
        store
            .open_shift(&OpenShiftRequest {
                cash_counts: Default::default(),
                employee_id: None,
                request_id: "s-zweite".into(),
                opening_cents: 0
            })
            .unwrap_err(),
        "Es ist bereits eine Schicht offen."
    );

    // Splitzahlung: nur der Baranteil zählt, nie das gegebene Bargeld.
    store
        .save_demo_sale(sale_request("split", 300, 5000))
        .unwrap();
    cash_sale(&store, "bar");
    let card_only = store.save_demo_sale(sale_request("karte", 0, 0)).unwrap();
    store
        .cash_movement(&movement("ein", CashMovementKind::Deposit, 2_000))
        .unwrap();
    let after = store
        .cash_movement(&movement("aus", CashMovementKind::Withdrawal, 500))
        .unwrap();
    // Wiederholte Bewegung bucht nicht doppelt; abweichende wird abgelehnt.
    assert_eq!(
        store
            .cash_movement(&movement("aus", CashMovementKind::Withdrawal, 500))
            .unwrap(),
        after
    );
    assert!(store
        .cash_movement(&movement("aus", CashMovementKind::Withdrawal, 600))
        .is_err());
    assert!(store
        .cash_movement(&movement("bar", CashMovementKind::Deposit, 1))
        .is_err());
    let mut empty_reason = movement("leer", CashMovementKind::Deposit, 1);
    empty_reason.reason = " \u{200B} ".into();
    assert!(store.cash_movement(&empty_reason).is_err());
    assert!(store
        .cash_movement(&movement(
            "zu-viel",
            CashMovementKind::Withdrawal,
            1_000_000
        ))
        .is_err());

    // Kartenstorno: kein Bargeld, offene Erstattung wird ausgewiesen.
    let reversal = reverse(&store, "k-storno", card_only.sale_id).unwrap();
    let current = store.current_shift().unwrap().unwrap();
    assert_eq!(current.cash_sales_cents, 300 + total());
    assert_eq!(current.cash_refunds_cents, 0);
    assert_eq!(current.deposits_cents, 2_000);
    assert_eq!(current.withdrawals_cents, 500);
    assert_eq!(current.open_card_refund_count, 1);
    assert_eq!(current.open_card_refund_cents, total());
    assert_eq!(current.sale_count, 3);
    assert_eq!(current.reversal_count, 1);
    let expected = 10_000 + 2_000 - 500 + 300 + total();
    assert_eq!(current.expected_cents, expected);
    assert_eq!(current.movements.len(), 2);
    store.confirm_card_refund(reversal.sale_id).unwrap();
    let current = store.current_shift().unwrap().unwrap();
    assert_eq!(current.open_card_refund_count, 0);
    assert_eq!(current.expected_cents, expected);

    // Abschluss mit Fehlbetrag; Wiederholung liefert dasselbe Ergebnis.
    assert!(store.close_shift(&close("c1", 99, expected)).is_err());
    let closed = store
        .close_shift(&close("c1", shift.shift_id, expected - 150))
        .unwrap();
    assert!(!closed.is_open);
    assert_eq!(closed.expected_cents, expected);
    assert_eq!(closed.counted_cents, Some(expected - 150));
    assert_eq!(closed.difference_cents, Some(-150));
    let g = generation(&db);
    assert_eq!(
        store
            .close_shift(&close("c1", shift.shift_id, expected - 150))
            .unwrap(),
        closed
    );
    assert_eq!(generation(&db), g);
    assert!(store
        .close_shift(&close("c1", shift.shift_id, expected))
        .is_err());
    assert_eq!(
        store
            .close_shift(&close("c2", shift.shift_id, expected))
            .unwrap_err(),
        "Diese Schicht ist bereits abgeschlossen."
    );
    assert_eq!(store.current_shift().unwrap(), None);

    // Ohne offene Schicht: kein Storno und keine Bewegung.
    assert_eq!(reverse(&store, "spät", 1).unwrap_err(), NO_OPEN_SHIFT);
    assert!(store
        .cash_movement(&movement("spät-m", CashMovementKind::Deposit, 1))
        .is_err());

    // Abgeschlossene Schicht und Journal sind unveränderlich.
    let conn = Connection::open(&db.path).unwrap();
    assert!(conn
        .execute("UPDATE shifts SET counted_cents = 0 WHERE id = 1", [])
        .is_err());
    assert!(conn
        .execute("UPDATE journal_entries SET amount_cents = 1", [])
        .is_err());
    assert!(conn.execute("DELETE FROM cash_movements", []).is_err());

    // Neustart: Schicht und Abgleich bleiben erhalten.
    drop(store);
    let store = Store::open(&db.path).unwrap();
    let page = store.list_shifts(None).unwrap();
    assert!(!page.has_more);
    assert_eq!(page.shifts, vec![closed]);
}

#[test]
fn next_day_reversal_belongs_to_the_later_shift_and_day() {
    let db = TempDb::new("folgetag");
    let mut store = Store::open(&db.path).unwrap();
    store.require_shifts();
    let first = open(&store, "tag1", 5_000);
    let sale = cash_sale(&store, "gestern");
    let split = store
        .save_demo_sale(sale_request("gestern-split", 400, 400))
        .unwrap();
    let closed = store
        .close_shift(&close("tag1-ende", first.shift_id, 5_000 + total() + 400))
        .unwrap();
    assert_eq!(closed.difference_cents, Some(0));
    drop(store);
    backdate(&db, "id IN (1, 2)", 1);

    let mut store = Store::open(&db.path).unwrap();
    store.require_shifts();
    let second = open(&store, "tag2", 3_000);
    let reversal = reverse(&store, "storno-heute", sale.sale_id).unwrap();
    let split_reversal = reverse(&store, "storno-split", split.sale_id).unwrap();
    cash_sale(&store, "heute");
    let current = store.current_shift().unwrap().unwrap();
    assert_eq!(current.cash_refunds_cents, -(total() + 400));
    assert_eq!(current.cash_sales_cents, total());
    assert_eq!(current.expected_cents, 3_000 - 400);
    let closed2 = store
        .close_shift(&close("tag2-ende", second.shift_id, 2_700))
        .unwrap();
    assert_eq!(closed2.difference_cents, Some(100));
    // Erste Schicht bleibt unverändert.
    let shifts = store.list_shifts(None).unwrap().shifts;
    assert_eq!(shifts.len(), 2);
    assert_eq!(shifts[0].shift_id, second.shift_id);
    assert_eq!(shifts[1], closed);

    // Bericht heute: nur Stornos und der neue Verkauf, Originale von gestern nicht.
    let (from, to) = now_bounds(&db);
    let report = store.daily_report(&from, &to).unwrap();
    assert_eq!(report.sales.count, 1);
    assert_eq!(report.sales.gross_cents, total());
    assert_eq!(report.reversals.count, 2);
    assert_eq!(report.reversals.gross_cents, -2 * total());
    assert_eq!(report.total.gross_cents, -total());
    assert_eq!(
        report.total.net_cents + report.total.vat_cents,
        report.total.gross_cents
    );
    let cash = report
        .payments
        .iter()
        .find(|p| p.method == PaymentMethod::Cash)
        .unwrap();
    assert_eq!(
        (cash.sales_cents, cash.reversals_cents, cash.total_cents),
        (total(), -(total() + 400), -400)
    );
    let card = report
        .payments
        .iter()
        .find(|p| p.method == PaymentMethod::Card)
        .unwrap();
    assert_eq!(card.reversals_cents, -(total() - 400));
    assert_eq!(report.open_card_refund_cents, total() - 400);
    let vat_gross: i64 = report.vat.iter().map(|v| v.total.gross_cents).sum();
    assert_eq!(vat_gross, report.total.gross_cents);
    let reversal_vat: i64 = report.vat.iter().map(|v| v.reversals.vat_cents).sum();
    assert_eq!(reversal_vat, report.reversals.vat_cents);
    let ids: Vec<i64> = report.receipts.iter().map(|r| r.sale_id).collect();
    assert_eq!(ids, vec![reversal.sale_id, split_reversal.sale_id, 5]);
    assert!(report
        .receipts
        .iter()
        .all(|r| r.shift_id == Some(second.shift_id)));
    // Journal: chronologisch mit eindeutigen IDs, Summen stimmen überein.
    let kinds: Vec<JournalKind> = report.journal.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![
            JournalKind::ShiftOpen,
            JournalKind::ShiftClose,
            JournalKind::ShiftOpen,
            JournalKind::Reversal,
            JournalKind::Reversal,
            JournalKind::Sale,
            JournalKind::ShiftClose
        ]
    );
    assert!(report
        .journal
        .windows(2)
        .all(|w| w[0].entry_id < w[1].entry_id));
    assert_eq!(
        report.journal.iter().map(|e| e.revenue_cents).sum::<i64>(),
        report.total.gross_cents
    );
    assert_eq!(
        report.journal.iter().map(|e| e.cash_cents).sum::<i64>(),
        report.cash_flow_cents
    );

    // Bericht gestern enthält die Originale.
    let yesterday = store
        .daily_report(
            &format_utc(parse_instant_ms(&from) - 86_400_000),
            &format_utc(parse_instant_ms(&to) - 86_400_000),
        )
        .unwrap();
    assert_eq!(yesterday.sales.count, 2);
    assert_eq!(yesterday.reversals.count, 0);
    assert_eq!(yesterday.total.gross_cents, 2 * total());

    assert!(store.daily_report(&to, &from).is_err());
    assert!(store.daily_report("gestern", &to).is_err());
}

fn parse_instant_ms(value: &str) -> i64 {
    let day = parse_date(&value[..10]).unwrap();
    let h: i64 = value[11..13].parse().unwrap();
    let m: i64 = value[14..16].parse().unwrap();
    let s: i64 = value[17..19].parse().unwrap();
    let ms: i64 = value[20..23].parse().unwrap();
    day * 86_400_000 + ((h * 60 + m) * 60 + s) * 1000 + ms
}

#[test]
fn search_finds_numbers_and_dates_beyond_the_first_page() {
    let db = TempDb::new("suche");
    let mut store = Store::open(&db.path).unwrap();
    store.require_shifts();
    open(&store, "s", 0);
    for i in 0..40 {
        cash_sale(&store, &format!("v{i}"));
    }
    let reversal = reverse(&store, "r1", 2).unwrap();
    // Verkäufe 1–5 liegen auf dem Vortag (Wien), Storno von 2 heute.
    drop(store);
    backdate(&db, "id <= 5", 1);
    let store = Store::open(&db.path).unwrap();

    assert!(store.list_sales_page(None).unwrap().has_more);
    // Originalnummer außerhalb der ersten Seite.
    let found = store
        .search_sales(&SalesQuery {
            number: Some("#3".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(found.sales.len(), 1);
    assert_eq!(found.sales[0].sale_id, 3);
    assert!(!found.has_more);
    // Stornonummer findet das Original mit Verknüpfung.
    let found = store
        .search_sales(&SalesQuery {
            number: Some(reversal.sale_id.to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(found.sales[0].sale_id, 2);
    assert_eq!(found.sales[0].reversed_by_sale_id, Some(reversal.sale_id));
    assert!(store
        .search_sales(&SalesQuery {
            number: Some("abc".into()),
            ..Default::default()
        })
        .is_err());
    assert!(store
        .search_sales(&SalesQuery {
            number: Some("999".into()),
            ..Default::default()
        })
        .unwrap()
        .sales
        .is_empty());

    // Datum heute (Wien): 35 neue Verkäufe + Original 2 (heute storniert).
    let conn = Connection::open(&db.path).unwrap();
    let now: String = conn
        .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| {
            r.get(0)
        })
        .unwrap();
    // Wiener Kalendertag von "jetzt" (MEZ oder MESZ).
    let date = [1, 2]
        .iter()
        .map(|hours| -> String {
            conn.query_row(&format!("SELECT date('now', '+{hours} hours')"), [], |r| {
                r.get(0)
            })
            .unwrap()
        })
        .find(|date| {
            let (from, to) = vienna_day_bounds(date).unwrap();
            now >= from && now < to
        })
        .unwrap();
    let mut query = SalesQuery {
        date: Some(date),
        ..Default::default()
    };
    let mut ids = Vec::new();
    loop {
        let page = store.search_sales(&query).unwrap();
        ids.extend(page.sales.iter().map(|s| s.sale_id));
        if !page.has_more {
            break;
        }
        query.before_id = page.sales.last().map(|s| s.sale_id);
    }
    let mut expected: Vec<i64> = (6..=40).rev().collect();
    expected.push(2);
    assert_eq!(ids, expected);

    // Beleg abrufen: Original und Storno vollständig.
    let original = store.get_receipt(2).unwrap();
    assert!(original.is_reversed && !original.is_reversal);
    let storno = store.get_receipt(reversal.sale_id).unwrap();
    assert!(storno.is_reversal);
    assert_eq!(storno.reversal_of_sale_id, Some(2));
    assert_eq!(storno.total_cents, -total());
    assert!(!storno.vat_breakdown.is_empty() && !storno.lines.is_empty());
    assert!(store.get_receipt(999).is_err());
}

#[test]
fn vienna_day_bounds_follow_daylight_saving_time() {
    assert_eq!(
        vienna_day_bounds("2026-12-19").unwrap(),
        (
            "2026-12-18T23:00:00.000Z".into(),
            "2026-12-19T23:00:00.000Z".into()
        )
    );
    assert_eq!(
        vienna_day_bounds("2026-07-01").unwrap(),
        (
            "2026-06-30T22:00:00.000Z".into(),
            "2026-07-01T22:00:00.000Z".into()
        )
    );
    // Umstellungstage 2026: 29. März (23 h) und 25. Oktober (25 h).
    assert_eq!(
        vienna_day_bounds("2026-03-29").unwrap(),
        (
            "2026-03-28T23:00:00.000Z".into(),
            "2026-03-29T22:00:00.000Z".into()
        )
    );
    assert_eq!(
        vienna_day_bounds("2026-10-25").unwrap(),
        (
            "2026-10-24T22:00:00.000Z".into(),
            "2026-10-25T23:00:00.000Z".into()
        )
    );
    assert!(vienna_day_bounds("2026-02-30").is_err());
    assert!(vienna_day_bounds("19.12.2026").is_err());
    assert_eq!(
        normalize_instant("2026-12-18T23:00:00Z").unwrap(),
        "2026-12-18T23:00:00.000Z"
    );
    assert_eq!(
        normalize_instant("2026-12-18T23:00:00.5Z").unwrap(),
        "2026-12-18T23:00:00.500Z"
    );
    assert!(normalize_instant("2026-12-18T24:00:00Z").is_err());
}

#[test]
fn dto_serializes_in_camel_case() {
    let json = serde_json::to_value(JournalEntry {
        tip_cents: 0,
        entry_id: 1,
        created_at: "t".into(),
        kind: JournalKind::CardRefund,
        shift_id: None,
        sale_id: Some(2),
        movement_id: None,
        amount_cents: -5,
        cash_cents: 0,
        revenue_cents: 0,
        legacy: false,
    })
    .unwrap();
    assert_eq!(json["kind"], "card_refund");
    assert_eq!(json["entryId"], 1);
    assert_eq!(json["revenueCents"], 0);
    let request: CashMovementRequest = serde_json::from_str(
        r#"{"requestId":"a","shiftId":1,"kind":"withdrawal","amountCents":5,"reason":"x"}"#,
    )
    .unwrap();
    assert_eq!(request.kind, CashMovementKind::Withdrawal);
    let query: SalesQuery = serde_json::from_str(r#"{"beforeId":3}"#).unwrap();
    assert_eq!(query.before_id, Some(3));
}

#[test]
fn receipt_header_is_stable_across_edits_and_restarts() {
    let db = TempDb::new("headers");
    let store = Store::open(&db.path).unwrap();
    let mut profile = store.business().unwrap();
    profile.name = "Stand West".into();
    store.save_business(&profile).unwrap();
    open(&store, "open", 0);
    let first = cash_sale(&store, "one");
    profile.name = "Stand Süd".into();
    store.save_business(&profile).unwrap();
    let second = cash_sale(&store, "two");
    let mut wrong = movement("wrong", CashMovementKind::Deposit, 10);
    wrong.shift_id = 2;
    assert!(store.cash_movement(&wrong).is_err());
    assert!(store
        .save_demo_sale(sale_request("open", 100, 100))
        .is_err());
    drop(store);
    let store = Store::open(&db.path).unwrap();
    assert_eq!(
        store.get_receipt(first.sale_id).unwrap().business.name,
        "Stand West"
    );
    assert_eq!(store.get_receipt(second.sale_id).unwrap().business, profile);
}

#[test]
fn matching_total_does_not_hide_swapped_cash_movements() {
    let db = TempDb::new("movement-match");
    let store = Store::open(&db.path).unwrap();
    let shift = open(&store, "open", 10000);
    store
        .cash_movement(&movement("a", CashMovementKind::Deposit, 500))
        .unwrap();
    store
        .cash_movement(&movement("b", CashMovementKind::Deposit, 600))
        .unwrap();
    db.exec(
        "DROP TRIGGER cash_movements_no_update;
             UPDATE cash_movements SET amount_cents = 1100 - amount_cents;",
    );
    let (from, to) = now_bounds(&db);
    assert_eq!(store.daily_report(&from, &to).unwrap_err(), INCONSISTENT);
    assert_eq!(
        store
            .close_shift(&close("close", shift.shift_id, 11100))
            .unwrap_err(),
        INCONSISTENT
    );
    assert_eq!(
        db.count("SELECT COUNT(*) FROM shifts WHERE open_slot = 1"),
        1
    );
}

#[test]
fn inconsistent_cash_split_blocks_receipt_and_reversal() {
    let db = TempDb::new("split-match");
    let store = Store::open(&db.path).unwrap();
    open(&store, "open", 10000);
    let sale = store.save_demo_sale(sale_request("one", 300, 300)).unwrap();
    db.exec("UPDATE payments SET amount_cents = amount_cents + CASE method WHEN 'cash' THEN 1 ELSE -1 END,
             tendered_cents = tendered_cents + CASE method WHEN 'cash' THEN 1 ELSE -1 END;");
    assert_eq!(store.get_receipt(sale.sale_id).unwrap_err(), INCONSISTENT);
    assert!(store.search_sales(&SalesQuery::default()).is_err());
    assert!(reverse(&store, "cancel", sale.sale_id).is_err());
    assert_eq!(db.count("SELECT COUNT(*) FROM sales"), 1);
}

/// Grenzen `now ± 1 h`, um `days` Tage in die Vergangenheit verschoben.
fn bounds_days_ago(db: &TempDb, days: i64) -> (String, String) {
    let conn = Connection::open(&db.path).unwrap();
    conn.query_row(
        &format!(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-{days} days', '-1 hour'), \
             strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-{days} days', '+1 hour')"
        ),
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

/// Befund f-mxuvp5g21yc2: Eine beim Abschluss offene Kartenerstattung bleibt
/// in Schichthistorie und Tagesbericht sichtbar und verschwindet erst mit
/// der Bestätigung, auch wenn diese in einer späteren Schicht erfolgt.
#[test]
fn open_card_refund_stays_visible_in_history_until_confirmed() {
    let db = TempDb::new("offene-erstattung");
    let mut store = Store::open(&db.path).unwrap();
    store.require_shifts();
    let first = open(&store, "s1", 1_000);
    let card = store.save_demo_sale(sale_request("karte", 0, 0)).unwrap();
    let reversal = reverse(&store, "k-storno", card.sale_id).unwrap();
    let closed = store
        .close_shift(&close("c1", first.shift_id, 1_000))
        .unwrap();
    assert_eq!(
        (closed.open_card_refund_count, closed.open_card_refund_cents),
        (1, total())
    );
    assert_eq!(
        store.list_shifts(None).unwrap().shifts,
        vec![closed.clone()]
    );
    let (from, to) = now_bounds(&db);
    let report = store.daily_report(&from, &to).unwrap();
    assert_eq!(report.shifts, vec![closed.clone()]);
    assert_eq!(report.open_card_refund_cents, total());
    assert!(report.confirmed_card_refunds.is_empty());
    let receipt = |report: &DailyReport| {
        report
            .receipts
            .iter()
            .find(|r| r.sale_id == reversal.sale_id)
            .map(|r| r.card_refund_confirmed_at.clone())
    };
    assert_eq!(receipt(&report), Some(None));

    // Bestätigung in der Folgeschicht: offen ist nichts mehr.
    let second = open(&store, "s2", 0);
    store.confirm_card_refund(reversal.sale_id).unwrap();
    let confirmed_at: String = Connection::open(&db.path)
        .unwrap()
        .query_row(
            "SELECT created_at FROM journal_entries WHERE kind = 'card_refund'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let history = store.list_shifts(None).unwrap().shifts;
    assert_eq!(
        (
            history[0].open_card_refund_count,
            history[0].open_card_refund_cents
        ),
        (0, 0)
    );
    let current = store.current_shift().unwrap().unwrap();
    assert_eq!(current.shift_id, second.shift_id);
    assert_eq!(current.open_card_refund_count, 0);
    let report = store.daily_report(&from, &to).unwrap();
    assert_eq!(report.open_card_refund_cents, 0);
    assert_eq!(report.card_refunds_confirmed_cents, total());
    assert!(report.shifts.iter().all(|s| s.open_card_refund_count == 0));
    let expected = vec![ConfirmedCardRefund {
        sale_id: reversal.sale_id,
        confirmed_at: confirmed_at.clone(),
        amount_cents: total(),
    }];
    assert_eq!(report.confirmed_card_refunds, expected);
    assert_eq!(receipt(&report), Some(Some(confirmed_at.clone())));
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["confirmedCardRefunds"][0]["amountCents"], total());
    assert_eq!(json["confirmedCardRefunds"][0]["saleId"], reversal.sale_id);
    assert!(json["receipts"][0]
        .as_object()
        .unwrap()
        .contains_key("cardRefundConfirmedAt"));

    // Storno an einem früheren Tag: die heutige Bestätigung gehört zu heute,
    // der Beleg selbst zum Storno-Tag.
    backdate(
        &db,
        &format!("id IN ({}, {})", card.sale_id, reversal.sale_id),
        2,
    );
    let today = store.daily_report(&from, &to).unwrap();
    assert!(today.receipts.is_empty());
    assert_eq!(today.confirmed_card_refunds, expected);
    let (old_from, old_to) = bounds_days_ago(&db, 2);
    let earlier = store.daily_report(&old_from, &old_to).unwrap();
    assert!(earlier.confirmed_card_refunds.is_empty());
    assert_eq!(earlier.card_refunds_confirmed_cents, 0);
    assert_eq!(receipt(&earlier), Some(Some(confirmed_at)));
}

/// Befund f-mxuvp5g2usmq: Gleichzeitige identische Aufrufe liefern dieselbe
/// Buchung, und nur der erste erhöht den Datenstand.
#[test]
fn parallel_identical_requests_book_once() {
    let db = TempDb::new("parallel");
    let store = Store::open(&db.path).unwrap();
    fn all_same<T: Send + PartialEq + std::fmt::Debug>(
        call: impl Fn() -> Result<T, String> + Sync,
    ) -> T {
        let barrier = std::sync::Barrier::new(8);
        let results: Vec<_> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        call()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let first = results[0].as_ref().unwrap();
        for result in &results {
            assert_eq!(result.as_ref().unwrap(), first);
        }
        results.into_iter().next().unwrap().unwrap()
    }
    let g0 = generation(&db);
    let shift = all_same(|| {
        store.open_shift(&OpenShiftRequest {
            cash_counts: Default::default(),
            employee_id: None,
            request_id: "auf".into(),
            opening_cents: 5_000,
        })
    });
    assert_eq!(generation(&db), g0 + 1);
    let moved = all_same(|| store.cash_movement(&movement("ein", CashMovementKind::Deposit, 700)));
    assert_eq!(moved.movements.len(), 1);
    assert_eq!(generation(&db), g0 + 2);
    let closed = all_same(|| store.close_shift(&close("zu", shift.shift_id, 5_700)));
    assert_eq!(closed.difference_cents, Some(0));
    assert_eq!(generation(&db), g0 + 3);
    let mut business = store.business().unwrap();
    business.name = "Stand Nord".into();
    all_same(|| store.save_business(&business));
    assert_eq!(generation(&db), g0 + 4);
    // Wiederholungen (auch mit Leerraum) schreiben nichts mehr.
    business.name = "  Stand Nord ".into();
    store.save_business(&business).unwrap();
    store
        .open_shift(&OpenShiftRequest {
            cash_counts: Default::default(),
            employee_id: None,
            request_id: "auf".into(),
            opening_cents: 5_000,
        })
        .unwrap();
    store
        .cash_movement(&movement("ein", CashMovementKind::Deposit, 700))
        .unwrap();
    assert_eq!(
        store
            .close_shift(&close("zu", shift.shift_id, 5_700))
            .unwrap(),
        closed
    );
    assert_eq!(generation(&db), g0 + 4);
    assert_eq!(db.count("SELECT COUNT(*) FROM shifts"), 1);
    assert_eq!(db.count("SELECT COUNT(*) FROM cash_movements"), 1);
    assert_eq!(db.count("SELECT COUNT(*) FROM journal_entries"), 3);
}

#[test]
fn tip_is_separate_from_vat_and_reversed_only_once() {
    let db = TempDb::new("tip");
    let store = Store::open(&db.path).unwrap();
    open(&store, "open", 10000);
    let mut request = sale_request("round", 300, 350);
    request.payments[0].tip_cents = 51;
    assert!(store.save_demo_sale(request.clone()).is_err());
    request.payments[0].tip_cents = 50;
    request.payments[1].tip_cents = 1;
    assert!(store.save_demo_sale(request.clone()).is_err());
    request.payments[1].tip_cents = 0;
    let sale = store.save_demo_sale(request.clone()).unwrap();
    assert_eq!(sale.change_cents, 0);
    assert_eq!(store.save_demo_sale(request.clone()).unwrap(), sale);
    request.payments[0].tip_cents = 0;
    assert!(store.save_demo_sale(request).is_err());
    let (from, to) = now_bounds(&db);
    let report = store.daily_report(&from, &to).unwrap();
    assert_eq!(
        (
            report.tip_cents,
            report.cash_flow_cents,
            report.total.gross_cents
        ),
        (50, 350, total())
    );
    assert_eq!(
        report.vat.iter().map(|v| v.total.gross_cents).sum::<i64>(),
        total()
    );
    assert_eq!(
        store.current_shift().unwrap().unwrap().expected_cents,
        10350
    );
    let rev = reverse(&store, "rev", sale.sale_id).unwrap();
    assert_eq!(
        store.get_receipt(rev.sale_id).unwrap().payments[0].tip_cents,
        -50
    );
    assert_eq!(reverse(&store, "rev", sale.sale_id).unwrap(), rev);
    store.confirm_card_refund(rev.sale_id).unwrap();
    let report = store.daily_report(&from, &to).unwrap();
    assert_eq!(
        (
            report.tip_cents,
            report.cash_flow_cents,
            report.total.gross_cents
        ),
        (0, 0, 0)
    );
    assert_eq!(
        store.current_shift().unwrap().unwrap().expected_cents,
        10000
    );
}

#[test]
fn search_by_amount_and_local_minute_across_dst() {
    let db = TempDb::new("zeitfilter");
    let store = Store::open(&db.path).unwrap();
    for i in 1..=4 {
        cash_sale(&store, &format!("zeit{i}"));
    }
    db.exec(
        "UPDATE sales SET created_at=CASE id
      WHEN 1 THEN '2026-10-25T00:15:59.999Z'
      WHEN 2 THEN '2026-10-25T01:15:00.000Z'
      WHEN 3 THEN '2026-10-25T00:16:00.000Z'
      ELSE '2026-03-29T01:15:00.000Z' END; DROP TRIGGER journal_entries_no_update;
      UPDATE journal_entries SET created_at=(SELECT created_at FROM sales WHERE id=sale_id) WHERE sale_id IS NOT NULL;",
    );
    let mut q = SalesQuery {
        time_from: Some("02:15".into()),
        time_to: Some("02:15".into()),
        amount_cents: Some(total()),
        ..Default::default()
    };
    assert!(store.search_sales(&q).is_err());
    q.date = Some("2026-10-25".into());
    assert_eq!(store.search_sales(&q).unwrap().sales.len(), 2);
    q.amount_cents = Some(total() + 1);
    assert!(store.search_sales(&q).unwrap().sales.is_empty());
    q.amount_cents = None;
    q.date = Some("2026-03-29".into());
    assert!(store.search_sales(&q).unwrap().sales.is_empty());
    q.time_to = Some("03:15".into());
    assert_eq!(store.search_sales(&q).unwrap().sales.len(), 1);
    q.time_from = Some("24:00".into());
    assert!(store.search_sales(&q).is_err());
}

#[test]
fn schema_ten_drawer_attempts_are_never_repeated() {
    let db = TempDb::new("lade");
    drop(Store::open(&db.path).unwrap());
    db.exec("DROP TABLE drawer_openings; PRAGMA user_version=10;");
    let store = Store::open(&db.path).unwrap();
    assert!(store.start_drawer("manual", None, None).unwrap());
    assert!(!store.start_drawer("manual", None, None).unwrap());
    store.finish_drawer("manual", "failed").unwrap();
    store.finish_drawer("manual", "failed").unwrap();
    assert!(store.finish_drawer("manual", "sent").is_err());
    open(&store, "start", 100);
    let sale = cash_sale(&store, "sale");
    assert!(store
        .start_drawer("cash", Some(sale.sale_id), None)
        .unwrap());
    assert!(!store
        .start_drawer("cash", Some(sale.sale_id), None)
        .unwrap());
    assert!(store
        .start_drawer("cash2", Some(sale.sale_id), None)
        .is_err());
    store.finish_drawer("cash", "sent").unwrap();
    assert!(store.start_drawer("free", None, None).unwrap());
    let shift = store.current_shift().unwrap().unwrap();
    assert_eq!(
        shift.drawer,
        DrawerCounts {
            total: 2,
            manual: 1,
            with_sale: 1
        }
    );
    assert_eq!(shift.expected_cents, 100 + total());
    let (a, b) = now_bounds(&db);
    let daily = store.daily_report(&a, &b).unwrap();
    assert_eq!(daily.drawer.total, 3);
    assert_eq!(daily.total.gross_cents, total());
}

#[test]
fn schema_ten_report_groups_and_filtered_validation() {
    let db = TempDb::new("gruppen");
    let store = Store::open(&db.path).unwrap();
    cash_sale(&store, "alt");
    drop(store);
    db.exec("ALTER TABLE sale_lines DROP COLUMN category_id; ALTER TABLE sale_lines DROP COLUMN category_label;
    DROP TABLE settings; DROP TABLE settings_requests; PRAGMA user_version=10;");
    let store = Store::open(&db.path).unwrap();
    let (from, to) = now_bounds(&db);
    let first = store.daily_report(&from, &to).unwrap();
    assert_eq!(first.groups.len(), 2);
    db.exec("UPDATE catalog_categories SET label='Neu' || label");
    reverse(&store, "storno", 1).unwrap();
    let report = store.period(&from, &to, None, false).unwrap();
    assert!(report.receipts.is_empty() && report.journal.is_empty());
    assert_eq!(report.groups.len(), 2);
    assert!(report
        .groups
        .iter()
        .all(|row| row.quantity == 0 && row.gross_cents == 0));
    db.exec("INSERT INTO employees(id,name,role,active,created_at) VALUES('a','Anna','leitung',1,CURRENT_TIMESTAMP)");
    let mut sale = sale_request("personal", total(), total());
    sale.employee_id = Some("a".into());
    store.save_demo_sale(sale).unwrap();
    let person = store.period(&from, &to, Some("a"), false).unwrap();
    assert_eq!(person.operators[0].revenue, total());
    assert_eq!(person.checked_receipts, 1);
    db.exec("UPDATE payments SET amount_cents=5 WHERE sale_id=1");
    assert!(store.period(&from, &to, Some("a"), false).is_err());
}

#[test]
#[ignore = "Zeitmessung mit 50 000 Barverkäufen"]
fn annual_report_50000() {
    let db = TempDb::new("jahr");
    let store = Store::open(&db.path).unwrap();
    cash_sale(&store, "template");
    let conn = Connection::open(&db.path).unwrap();
    conn.execute_batch("BEGIN; CREATE TEMP TABLE fixture AS
    WITH RECURSIVE seq(n) AS (SELECT 2 UNION ALL SELECT n+1 FROM seq WHERE n<50001)
    SELECT n,strftime('%Y-%m-%dT%H:%M:%fZ','2025-01-01',printf('+%d seconds',n*620)) AS stamp FROM seq;").unwrap();
    for table in [
        "sales",
        "sale_lines",
        "payments",
        "sale_vat",
        "journal_entries",
    ] {
        let mut stmt = conn
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap();
        let columns = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let values = columns
            .iter()
            .map(|name| match name.as_str() {
                "id" if table == "sales" => "n".to_string(),
                "id" => "NULL".to_string(),
                "sale_id" => "n".to_string(),
                "created_at" => "stamp".to_string(),
                "request_id" => "'fixture-'||n".to_string(),
                _ => format!("original.{name}"),
            })
            .collect::<Vec<_>>()
            .join(",");
        conn.execute_batch(&format!(
            "INSERT INTO {table} SELECT {values} FROM {table} original CROSS JOIN fixture"
        ))
        .unwrap();
    }
    conn.execute_batch("COMMIT").unwrap();
    drop(conn);
    let from = vienna_day_bounds("2025-01-01").unwrap().0;
    let to = vienna_day_bounds("2025-12-31").unwrap().1;
    let start = std::time::Instant::now();
    let report = store.period(&from, &to, None, false).unwrap();
    println!("50 000 Verkäufe: {:?}", start.elapsed());
    assert_eq!(report.checked_receipts, 50000);
    assert_eq!(report.total.gross_cents, 50000 * total());
    assert!(report.receipts.is_empty() && report.journal.is_empty());
}

#[test]
fn schema_ten_optional_cash_counts_are_atomic() {
    let db = TempDb::new("liste");
    drop(Store::open(&db.path).unwrap());
    db.exec("DROP TABLE shift_cash_counts; PRAGMA user_version=10;");
    let store = Store::open(&db.path).unwrap();
    let mut req = OpenShiftRequest {
        cash_counts: BTreeMap::from([(500, 2), (1, 3)]),
        employee_id: None,
        request_id: "open".into(),
        opening_cents: 1000,
    };
    assert!(store.open_shift(&req).is_err());
    assert!(store.current_shift().unwrap().is_none());
    req.opening_cents = 1003;
    let shift = store.open_shift(&req).unwrap();
    assert_eq!(shift.opening_counts, req.cash_counts);
    req.cash_counts = BTreeMap::from([(1, 1003)]);
    assert!(store.open_shift(&req).is_err());
    let mut close = CloseShiftRequest {
        foreign_counts: Default::default(),
        cash_counts: BTreeMap::from([(2, i64::MAX)]),
        employee_id: None,
        request_id: "close".into(),
        shift_id: shift.shift_id,
        counted_cents: 1003,
        note: String::new(),
    };
    assert!(store.close_shift(&close).is_err());
    close.cash_counts = req.cash_counts;
    assert_eq!(
        store.close_shift(&close).unwrap().closing_counts,
        close.cash_counts
    );
    assert_eq!(db.count("SELECT COUNT(*) FROM shift_cash_counts"), 3);
}

#[test]
fn schema_ten_foreign_and_mixed_shifts_reconcile_eur_change_and_refunds() {
    let db = TempDb::new("devisen");
    drop(Store::open(&db.path).unwrap());
    db.exec(include_str!("v10_fixture.sql"));
    let store = Store::open(&db.path).unwrap();
    let settings = Settings {
        currencies: vec![Currency {
            code: "USD".into(),
            name: "Dollar".into(),
            rate: 9123,
            active: true,
        }],
        ..Default::default()
    };
    store.save_settings("kurs", &settings).unwrap();
    let eur = open(&store, "start", 2000);
    cash_sale(&store, "eur");
    let eur_balance = 2000 + total();
    let first = store
        .close_shift(&close("end", eur.shift_id, eur_balance))
        .unwrap();
    assert_eq!(first.expected_cents, eur_balance);
    assert!(first.foreign.is_empty());
    let mut fx = sale_request("usd", total(), 912);
    fx.payments[0].foreign = Some(ForeignCash {
        currency: "USD".into(),
        units: 1000,
        rate: 9123,
    });
    let shift = open(&store, "start2", eur_balance);
    let mut invalid = fx.clone();
    invalid.payments[0].tendered_cents = 913;
    assert!(store.save_demo_sale(invalid).is_err());
    let sale = store.save_demo_sale(fx.clone()).unwrap();
    let mut altered = fx.clone();
    altered.payments[0].foreign.as_mut().unwrap().rate = 9124;
    assert!(store.status(&altered).is_err());
    let expected = eur_balance + total() - 912;
    assert_eq!(
        store.current_shift().unwrap().unwrap().expected_cents,
        expected
    );
    let mut req = close("end2", shift.shift_id, expected);
    assert!(store.close_shift(&req).is_err());
    req.foreign_counts.insert("USD".into(), 999);
    let closed = store.close_shift(&req).unwrap();
    assert_eq!(closed.foreign["USD"].counted_units, Some(999));
    assert_eq!(closed.foreign["USD"].units, 1000);
    let third = open(&store, "start3", expected);
    assert!(third.foreign.is_empty());
    cash_sale(&store, "eur2");
    fx.request_id = "usd2".into();
    store.save_demo_sale(fx).unwrap();
    let reversal = reverse(&store, "reverse", sale.sale_id).unwrap();
    assert!(store.get_receipt(reversal.sale_id).unwrap().payments[0]
        .foreign
        .is_none());
    let mut mixed = close("end3", third.shift_id, expected + total() - 912);
    mixed.foreign_counts.insert("USD".into(), 1000);
    let closed = store.close_shift(&mixed).unwrap();
    assert_eq!(closed.difference_cents, Some(0));
    let (a, b) = now_bounds(&db);
    let report = store.daily_report(&a, &b).unwrap();
    assert_eq!(report.foreign["USD"].units, 2000);
    assert_eq!(report.foreign["USD"].euro_cents, 1824);
    Store::verify_journal(&Connection::open(&db.path).unwrap()).unwrap();
}
