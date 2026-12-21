//! Regressionstests für Speicher, Migration, Integrität und Erstattungen.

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
        bundle_id: None,
        bundle_instance: None,
        bundle_name: None,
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
        foreign: None,
        method: PaymentMethod::Cash,
        amount_cents,
        tendered_cents,
        tip_cents: 0,
        confirmed: true,
    }
}

fn card(amount_cents: i64) -> Payment {
    Payment {
        foreign: None,
        method: PaymentMethod::Card,
        amount_cents,
        tendered_cents: amount_cents,
        tip_cents: 0,
        confirmed: true,
    }
}

fn request(request_id: &str, lines: Vec<SaleLine>) -> SaleRequest {
    SaleRequest {
        employee_id: None,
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
        bundle_id: None,
        bundle_instance: None,
        bundle_name: None,
        product_id: "bosna".into(),
        name: "Bosna".into(),
        unit_price_cents: i64::MAX / 2,
        quantity: 1,
        line_id: "a".into(),
        extras: vec![],
        note: String::new(),
        vat_rate: 200,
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
                foreign: None,
                method: PaymentMethod::Card,
                amount_cents: total,
                tendered_cents: total,
                tip_cents: 0,
                confirmed: false,
            }],
        ),
        (
            "card-tendered-too-high",
            vec![Payment {
                foreign: None,
                method: PaymentMethod::Card,
                amount_cents: total,
                tendered_cents: total + 1,
                tip_cents: 0,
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
        bundle_id: None,
        bundle_instance: None,
        bundle_name: None,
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
    let total =
        (updated.lines[0].unit_price_cents * updated.lines[0].quantity) - updated.discount_cents;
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
    let total =
        (repeated.lines[0].unit_price_cents * repeated.lines[0].quantity) - repeated.discount_cents;
    retry.payments = vec![cash(total, total)];
    assert!(store.save_demo_sale(retry).is_err());
}

#[test]
fn mixed_vat_and_discount_remainder_are_cent_accurate() {
    // Reine Rechenprüfung unabhängig vom aktuellen Kataloginhalt.
    let lines = vec![
        SaleLine {
            bundle_id: None,
            bundle_instance: None,
            bundle_name: None,
            product_id: "a".into(),
            name: "A".into(),
            unit_price_cents: 100,
            quantity: 1,
            line_id: "a".into(),
            extras: vec![],
            note: String::new(),
            vat_rate: 100,
        },
        SaleLine {
            bundle_id: None,
            bundle_instance: None,
            bundle_name: None,
            product_id: "b".into(),
            name: "B".into(),
            unit_price_cents: 100,
            quantity: 1,
            line_id: "b".into(),
            extras: vec![],
            note: String::new(),
            vat_rate: 200,
        },
        SaleLine {
            bundle_id: None,
            bundle_instance: None,
            bundle_name: None,
            product_id: "c".into(),
            name: "C".into(),
            unit_price_cents: 100,
            quantity: 1,
            line_id: "c".into(),
            extras: vec![],
            note: String::new(),
            vat_rate: 200,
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
    assert_eq!(by_rate, vec![(100, 97, 88, 9), (200, 196, 163, 33)]);
    assert_eq!(contained_vat(100, 100).unwrap(), 9);
    assert_eq!(contained_vat(100, 200).unwrap(), 17);
    // Kaufmännische Rundung exakt bei 0,5 Cent: 55 * 10 / 110 = 5,0.
    assert_eq!(contained_vat(55, 100).unwrap(), 5);
    // 45 Cent * 10 / 110 = 4,0909 -> 4.
    assert_eq!(contained_vat(45, 100).unwrap(), 4);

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
    let gross = (food.unit_price_cents + food.extras.iter().map(|e| e.price_cents).sum::<i64>())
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
        employee_id: None,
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
        employee_id: None,
        request_id: "rev-2".into(),
        sale_id: sale.sale_id,
        reason: "nochmal".into(),
    };
    assert!(store.reverse_sale(&second).is_err());
    // Ein Storno kann nicht storniert werden.
    let reverse_reversal = ReverseSaleRequest {
        employee_id: None,
        request_id: "rev-3".into(),
        sale_id: reversal.sale_id,
        reason: "falsch".into(),
    };
    assert!(store.reverse_sale(&reverse_reversal).is_err());
    // Fremde Buchungs-ID darf nicht als Storno wiederverwendet werden.
    let conflicting = ReverseSaleRequest {
        employee_id: None,
        request_id: "sale-1".into(),
        sale_id: sale.sale_id,
        reason: "anderer Grund".into(),
    };
    assert!(store.reverse_sale(&conflicting).is_err());
    // Unbekannter Verkauf und leere Begründung werden abgelehnt.
    assert!(store
        .reverse_sale(&ReverseSaleRequest {
            employee_id: None,
            request_id: "rev-unknown".into(),
            sale_id: 999,
            reason: "test".into(),
        })
        .is_err());
    assert!(store
        .reverse_sale(&ReverseSaleRequest {
            employee_id: None,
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

fn exec(db: &TempDb, sql: &str) {
    Connection::open(&db.path)
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

fn count(db: &TempDb, sql: &str) -> i64 {
    Connection::open(&db.path)
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

fn split_request(request_id: &str) -> SaleRequest {
    let mut req = sample_request(request_id);
    let total = sample_total();
    let cash_part = total / 3;
    req.payments = vec![cash(cash_part, cash_part + 80), card(total - cash_part)];
    req
}

fn parked(id: &str, name: &str) -> ParkedOrder {
    ParkedOrder {
        id: id.into(),
        name: name.into(),
        lines: vec![
            product_line("kaesekrainer", "k1", 1),
            product_line("radler", "r1", 2),
        ],
        note: "ohne Senf".into(),
        discount_cents: 20,
    }
}

fn parked_sale_request(request_id: &str, order: &ParkedOrder, split: bool) -> SaleRequest {
    let gross: i64 = order
        .lines
        .iter()
        .map(|line| line.unit_price_cents * line.quantity)
        .sum();
    let total = gross - order.discount_cents;
    let mut req = request(request_id, order.lines.clone());
    req.note = order.note.clone();
    req.discount_cents = order.discount_cents;
    req.parked_order_id = Some(order.id.clone());
    req.payments = if split {
        vec![cash(100, 200), card(total - 100)]
    } else {
        vec![cash(total, total)]
    };
    req
}

#[test]
fn unconfirmed_cash_is_rejected_for_cash_and_split() {
    let db = TempDb::new("unconfirmed-cash");
    let store = Store::open(&db.path).unwrap();
    store.park_order(&parked("park-cash", "Tisch 3")).unwrap();
    let total = sample_total();

    let mut cash_only = sample_request("cash-unconfirmed");
    cash_only.payments[0].confirmed = false;
    let error = store.save_demo_sale(cash_only).unwrap_err();
    assert!(error.contains("Baranteil"), "{error}");

    let mut split = split_request("split-cash-unconfirmed");
    split.payments[0].confirmed = false;
    assert!(store.save_demo_sale(split).is_err());

    let mut split_card = split_request("split-card-unconfirmed");
    split_card.payments[1].confirmed = false;
    assert!(store.save_demo_sale(split_card).is_err());

    // Auch aus einer Parkbestellung heraus wird nichts gebucht oder entfernt.
    let mut from_park =
        parked_sale_request("park-unconfirmed", &parked("park-cash", "Tisch 3"), true);
    from_park.payments[0].confirmed = false;
    assert!(store.save_demo_sale(from_park).is_err());
    assert!(store.get_parked_order("park-cash").unwrap().is_some());
    assert_eq!(count(&db, "SELECT COUNT(*) FROM sales"), 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM payments"), 0);

    // Bestätigte Anteile werden angenommen.
    let mut ok = sample_request("cash-confirmed");
    ok.payments = vec![cash(total, total + 10)];
    assert_eq!(store.save_demo_sale(ok).unwrap().change_cents, 10);
}

#[test]
fn every_positive_sale_is_flagged_as_tax_cash_sale_independent_of_payment() {
    let db = TempDb::new("bar-flag");
    let store = Store::open(&db.path).unwrap();
    let total = sample_total();
    store.save_demo_sale(sample_request("cash")).unwrap();
    let mut card_only = sample_request("card");
    card_only.payments = vec![card(total)];
    store.save_demo_sale(card_only).unwrap();
    store.save_demo_sale(split_request("split")).unwrap();

    let sales = store.list_sales().unwrap();
    assert_eq!(sales.len(), 3);
    assert!(sales.iter().all(|sale| sale.is_demo_bar_sale));
    // Zahlungsart und tatsächlicher Bargeldfluss bleiben getrennt erkennbar.
    assert_eq!(sales[0].payments[0].method, PaymentMethod::Cash);
    assert_eq!(sales[1].payments[0].method, PaymentMethod::Card);
    assert_eq!(sales[1].change_cents, 0);
    assert_eq!(sales[2].payments.len(), 2);
    assert_eq!(sales[2].change_cents, 80);

    // Auch die negative Gegenbuchung gehört zum steuerlichen Barumsatz.
    let reversal = store
        .reverse_sale(&ReverseSaleRequest {
            employee_id: None,
            request_id: "rev-card".into(),
            sale_id: sales[1].sale_id,
            reason: "Fehlbon".into(),
        })
        .unwrap();
    let sales = store.list_sales().unwrap();
    let storno = sales
        .iter()
        .find(|s| s.sale_id == reversal.sale_id)
        .unwrap();
    assert!(storno.is_demo_bar_sale);
}

#[test]
fn journal_migration_accepts_only_exact_phase_one_shape() {
    let food = catalog::product("kaesekrainer").unwrap();
    let legacy_line = serde_json::json!({
        "productId": food.product_id,
        "name": food.name,
        "unitPriceCents": food.unit_price_cents,
        "quantity": 2
    });
    let legacy = serde_json::json!({ "requestId": "old", "lines": [legacy_line.clone()] });
    let parsed = parse_journal_request(&legacy.to_string()).unwrap();
    assert_eq!(parsed.payments.len(), 1);
    assert_eq!(parsed.payments[0].method, PaymentMethod::Cash);
    assert!(parsed.payments[0].confirmed);
    assert_eq!(parsed.payments[0].amount_cents, food.unit_price_cents * 2);

    let mut with_line_id = legacy_line.clone();
    with_line_id["lineId"] = "l1".into();
    let mut with_extras = legacy_line.clone();
    with_extras["extras"] = serde_json::json!([]);
    let mut with_vat = legacy_line.clone();
    with_vat["vatRate"] = 20.into();
    let mut missing_quantity = legacy_line.clone();
    missing_quantity.as_object_mut().unwrap().remove("quantity");
    let damaged = vec![
        serde_json::json!({ "requestId": "x", "lines": [with_line_id] }),
        serde_json::json!({ "requestId": "x", "lines": [with_extras] }),
        serde_json::json!({ "requestId": "x", "lines": [with_vat] }),
        serde_json::json!({ "requestId": "x", "lines": [missing_quantity] }),
        serde_json::json!({ "requestId": "x", "lines": [] }),
        serde_json::json!({ "requestId": "x", "lines": [legacy_line.clone()], "discountCents": 10 }),
        serde_json::json!({ "requestId": "x", "lines": [legacy_line.clone()], "note": "" }),
        serde_json::json!({ "requestId": "x", "lines": [legacy_line.clone()], "parkedOrderId": "p1" }),
        serde_json::json!({ "requestId": "x", "lines": [legacy_line.clone()], "payments": [] }),
        serde_json::json!({ "requestId": "x", "lines": [legacy_line.clone()], "payments": null }),
        serde_json::json!({ "lines": [legacy_line.clone()] }),
    ];
    for value in damaged {
        assert!(
            parse_journal_request(&value.to_string()).is_err(),
            "beschädigte Anfrage wurde akzeptiert: {value}"
        );
    }

    // Beschädigter offener Phase-2-Kartenvorgang ohne Zahlungsdaten bleibt gesperrt.
    let mut open_card = serde_json::to_value(split_request("open-card")).unwrap();
    open_card.as_object_mut().unwrap().remove("payments");
    let error = parse_journal_request(&open_card.to_string()).unwrap_err();
    assert!(error.contains("Zahlungsdaten"), "{error}");

    // Ein vollständiger Phase-2-Vorgang wird unverändert gelesen.
    let complete = split_request("complete");
    let parsed = parse_journal_request(&serde_json::to_string(&complete).unwrap()).unwrap();
    assert_eq!(parsed, complete);
}

#[test]
fn recovery_and_reversal_lock_inconsistent_stored_details() {
    let tamperings = [
        ("missing-vat", "DELETE FROM sale_vat WHERE sale_id = 1 AND vat_permille = (SELECT MIN(vat_permille) FROM sale_vat WHERE sale_id = 1)"),
        ("vat-cent", "UPDATE sale_vat SET vat_cents = vat_cents + 1, net_cents = net_cents - 1 WHERE sale_id = 1"),
        ("extra-vat-row", "INSERT INTO sale_vat (sale_id, vat_permille, gross_cents, net_cents, vat_cents) VALUES (1, 13, 0, 0, 0)"),
        ("change-cent", "UPDATE payments SET change_cents = change_cents + 1 WHERE sale_id = 1 AND method = 'cash'"),
        ("line-gross", "UPDATE sale_lines SET line_total_cents = line_total_cents + 1 WHERE sale_id = 1 AND line_index = 0"),
        ("line-discount", "UPDATE sale_lines SET discount_cents = discount_cents + 1, discounted_gross_cents = discounted_gross_cents - 1 WHERE sale_id = 1 AND line_index = 0"),
        ("line-vat-rate", "UPDATE sale_lines SET vat_permille = 130 WHERE sale_id = 1 AND line_index = 0"),
        ("header-change", "UPDATE sales SET change_cents = change_cents + 1 WHERE id = 1"),
        ("missing-payment", "DELETE FROM payments WHERE sale_id = 1 AND method = 'card'"),
        ("unconfirmed-cash", "UPDATE payments SET confirmed = 0 WHERE sale_id = 1 AND method = 'cash'"),
        ("missing-line", "DELETE FROM sale_lines WHERE sale_id = 1 AND line_index = 1"),
        ("refund-on-original", "UPDATE payments SET refund_status = 'open' WHERE sale_id = 1 AND method = 'card'"),
    ];
    for (name, sql) in tamperings {
        let db = TempDb::new(name);
        let mut req = split_request("sale");
        req.discount_cents = 7;
        let total = sample_total() - 7;
        let cash_part = total / 3;
        req.payments = vec![cash(cash_part, cash_part + 80), card(total - cash_part)];
        {
            let store = Store::open(&db.path).unwrap();
            store.save_demo_sale(req.clone()).unwrap();
            assert!(store.status(&req).unwrap().is_some());
        }
        exec(&db, sql);
        let store = Store::open(&db.path).unwrap();
        assert!(store.status(&req).is_err(), "{name}: status bestätigt");
        assert!(
            store.save_demo_sale(req.clone()).is_err(),
            "{name}: Wiederholung bestätigt"
        );
        let error = store
            .reverse_sale(&ReverseSaleRequest {
                employee_id: None,
                request_id: format!("rev-{name}"),
                sale_id: 1,
                reason: "Prüfung".into(),
            })
            .unwrap_err();
        assert!(error.contains("gesperrt"), "{name}: {error}");
        assert_eq!(count(&db, "SELECT COUNT(*) FROM sales"), 1, "{name}");
    }
}

#[test]
fn historical_sales_are_verified_with_stored_prices_and_rates() {
    let db = TempDb::new("historic");
    let req = sample_request("historic");
    {
        let store = Store::open(&db.path).unwrap();
        store.save_demo_sale(req.clone()).unwrap();
    }
    // Historischer Snapshot mit einem Preis und Steuersatz, die vom heutigen
    // Katalog abweichen, aber in sich vollständig konsistent sind.
    let mut lines = req.lines.clone();
    lines[0].unit_price_cents += 10;
    lines[0].vat_rate = 130;
    let recomputed = calculate_order(&lines, "", 0).unwrap();
    {
        let conn = Connection::open(&db.path).unwrap();
        conn.execute(
            "UPDATE sale_lines SET unit_price_cents = ?1, vat_permille = 130, line_total_cents = ?2, \
             discounted_gross_cents = ?2 WHERE sale_id = 1 AND line_index = 0",
            params![lines[0].unit_price_cents, recomputed.lines[0].gross_cents],
        )
        .unwrap();
        conn.execute(
            "UPDATE sales SET total_cents = ?1 WHERE id = 1",
            params![recomputed.total_cents],
        )
        .unwrap();
        conn.execute(
            "UPDATE payments SET amount_cents = ?1, tendered_cents = ?1 WHERE sale_id = 1",
            params![recomputed.total_cents],
        )
        .unwrap();
        conn.execute("DELETE FROM sale_vat WHERE sale_id = 1", [])
            .unwrap();
        for row in &recomputed.vat_breakdown {
            conn.execute(
                "INSERT INTO sale_vat (sale_id, vat_permille, gross_cents, net_cents, vat_cents) \
                 VALUES (1, ?1, ?2, ?3, ?4)",
                params![row.vat_rate, row.gross_cents, row.net_cents, row.vat_cents],
            )
            .unwrap();
        }
    }
    // Nachträgliche Änderungen an Beleg und Zahlungen widersprechen dem Journal.
    {
        let store = Store::open(&db.path).unwrap();
        assert!(store.list_sales().is_err());
        assert!(store
            .reverse_sale(&ReverseSaleRequest {
                employee_id: None,
                request_id: "rev-mismatch".into(),
                sale_id: 1,
                reason: "Reklamation".into(),
            })
            .is_err());
    }
    // Ein echter Altbestand ohne Journal erhält dagegen bei der Migration
    // den zum historischen Preis passenden Eintrag.
    exec(&db, "DROP TABLE journal_entries; PRAGMA user_version=6;");
    let store = Store::open(&db.path).unwrap();
    let rev = store
        .reverse_sale(&ReverseSaleRequest {
            employee_id: None,
            request_id: "rev-historic".into(),
            sale_id: 1,
            reason: "Reklamation".into(),
        })
        .unwrap();
    assert_eq!(rev.total_cents, -recomputed.total_cents);
    let sales = store.list_sales().unwrap();
    assert_eq!(sales[1].lines[0].vat_rate, 130);
    assert_eq!(
        sales[1]
            .vat_breakdown
            .iter()
            .map(|v| v.gross_cents)
            .sum::<i64>(),
        -recomputed.total_cents
    );
}

#[test]
fn card_reversal_records_open_refund_until_confirmed() {
    let db = TempDb::new("card-refund");
    let total = sample_total();
    let cash_part = total / 3;
    let card_part = total - cash_part;
    let reversal_request = ReverseSaleRequest {
        employee_id: None,
        request_id: "rev-split".into(),
        sale_id: 1,
        reason: "Falsche Bestellung".into(),
    };
    let reversal_id;
    let original_before;
    {
        let store = Store::open(&db.path).unwrap();
        store.save_demo_sale(split_request("split")).unwrap();
        original_before = store.list_sales().unwrap()[0].clone();
        reversal_id = store.reverse_sale(&reversal_request).unwrap().sale_id;

        let sales = store.list_sales().unwrap();
        let storno = &sales[1];
        assert_eq!(storno.payments[0].method, PaymentMethod::Cash);
        assert!(storno.payments[0].confirmed);
        assert_eq!(storno.payments[1].method, PaymentMethod::Card);
        assert_eq!(storno.payments[1].amount_cents, -card_part);
        // Keine Bestätigung aus dem Original übernommen.
        assert!(!storno.payments[1].confirmed);
        let info = sales[0].reversal.clone().unwrap();
        assert_eq!(info.sale_id, reversal_id);
        assert_eq!(info.card_refund_cents, card_part);
        assert!(!info.card_refund_confirmed);
        assert_eq!(info.reason, "Falsche Bestellung");
        assert_eq!(info.total_cents, -total);
        assert_eq!(sales[0].payments, original_before.payments);
    }

    // Neustart: offene Erstattung bleibt sichtbar.
    let store = Store::open(&db.path).unwrap();
    let page = store.list_sales_page(None).unwrap();
    let info = page.sales[0].reversal.clone().unwrap();
    assert!(!info.card_refund_confirmed);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM payments WHERE refund_status = 'open'"
        ),
        1
    );

    // Fehler beim Bestätigen lässt die Erstattung offen und unverändert.
    exec(
        &db,
        "CREATE TRIGGER fail_refund BEFORE UPDATE ON payments \
         BEGIN SELECT RAISE(ABORT, 'simulierter Schreibfehler'); END;",
    );
    assert!(store.confirm_card_refund(reversal_id).is_err());
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM payments WHERE refund_status = 'open' AND confirmed = 0 AND refund_confirmed_at IS NULL"),
        1
    );
    exec(&db, "DROP TRIGGER fail_refund;");
    drop(store);

    // Wiederaufnahme nach Neustart: Bestätigung gelingt genau einmal.
    let store = Store::open(&db.path).unwrap();
    // Nur gültige Gegenbuchungen mit Kartenanteil sind bestätigbar.
    assert!(store.confirm_card_refund(1).is_err());
    assert!(store.confirm_card_refund(999).is_err());
    assert!(store.confirm_card_refund(0).is_err());
    store.confirm_card_refund(reversal_id).unwrap();
    let confirmed_at: String = Connection::open(&db.path)
        .unwrap()
        .query_row(
            "SELECT refund_confirmed_at FROM payments WHERE sale_id = ?1 AND method = 'card'",
            [reversal_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!confirmed_at.is_empty());
    store.confirm_card_refund(reversal_id).unwrap();
    drop(store);

    let store = Store::open(&db.path).unwrap();
    let again: String = Connection::open(&db.path)
        .unwrap()
        .query_row(
            "SELECT refund_confirmed_at FROM payments WHERE sale_id = ?1 AND method = 'card'",
            [reversal_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(again, confirmed_at);
    let sales = store.list_sales().unwrap();
    assert!(sales[0].reversal.as_ref().unwrap().card_refund_confirmed);
    assert!(sales[1].payments[1].confirmed);
    // Original bleibt unverändert, das Storno ist weiterhin idempotent.
    assert_eq!(sales[0].payments, original_before.payments);
    assert_eq!(sales[0].lines, original_before.lines);
    assert_eq!(
        store.reverse_sale(&reversal_request).unwrap().sale_id,
        reversal_id
    );

    // Reines Bar-Storno hat keine Kartenerstattung.
    store.save_demo_sale(sample_request("cash-only")).unwrap();
    let cash_rev = store
        .reverse_sale(&ReverseSaleRequest {
            employee_id: None,
            request_id: "rev-cash".into(),
            sale_id: 3,
            reason: "Irrtum".into(),
        })
        .unwrap();
    assert!(store.confirm_card_refund(cash_rev.sale_id).is_err());
    let page = store.list_sales_page(None).unwrap();
    let info = page.sales[0].reversal.clone().unwrap();
    assert_eq!(info.card_refund_cents, 0);
    assert!(!info.card_refund_confirmed);
}

/// Baut eine Datenbank im Phase-2-Format (vor 0003) mit Bar-, Karten- und
/// Splitverkauf sowie einem Kartenstorno, das die Bestätigung übernommen hat.
fn build_phase_two_database(db: &TempDb) -> (i64, i64) {
    let total = sample_total();
    {
        let store = Store::open(&db.path).unwrap();
        store.save_demo_sale(sample_request("p2-cash")).unwrap();
        let mut card_only = sample_request("p2-card");
        card_only.payments = vec![card(total)];
        store.save_demo_sale(card_only).unwrap();
        store.save_demo_sale(split_request("p2-split")).unwrap();
        store
            .reverse_sale(&ReverseSaleRequest {
                employee_id: None,
                request_id: "p2-rev".into(),
                sale_id: 3,
                reason: "Alt-Storno".into(),
            })
            .unwrap();
    }
    exec(
        db,
        "UPDATE sales SET is_demo_bar_sale = 0 WHERE request_id IN ('p2-card', 'p2-split', 'p2-rev'); \
         UPDATE payments SET confirmed = 1 WHERE sale_id = 4 AND method = 'card'; \
         ALTER TABLE payments DROP COLUMN refund_confirmed_at; \
         ALTER TABLE payments DROP COLUMN refund_status; \
         PRAGMA user_version = 0;",
    );
    (3, 4)
}

#[test]
fn migrates_phase_two_flags_and_card_reversals_conservatively() {
    let db = TempDb::new("phase-two");
    let (original_id, reversal_id) = build_phase_two_database(&db);
    let original_payments_before = count(
        &db,
        "SELECT SUM(amount_cents * 10 + confirmed) FROM payments WHERE sale_id = 3",
    );

    for _ in 0..2 {
        let store = Store::open(&db.path).unwrap();
        let sales = store.list_sales().unwrap();
        assert_eq!(sales.len(), 4);
        assert!(sales.iter().all(|sale| sale.is_demo_bar_sale));
        let storno = sales.iter().find(|s| s.sale_id == reversal_id).unwrap();
        let card_refund = storno
            .payments
            .iter()
            .find(|p| p.method == PaymentMethod::Card)
            .unwrap();
        assert!(!card_refund.confirmed);
        let info = sales
            .iter()
            .find(|s| s.sale_id == original_id)
            .unwrap()
            .reversal
            .clone()
            .unwrap();
        assert!(!info.card_refund_confirmed);
        assert!(info.card_refund_cents > 0);
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM payments WHERE refund_status = 'unknown'"
            ),
            1
        );
        assert_eq!(count(&db, "PRAGMA user_version"), SCHEMA_VERSION);
        assert_eq!(
            count(
                &db,
                "SELECT SUM(amount_cents * 10 + confirmed) FROM payments WHERE sale_id = 3"
            ),
            original_payments_before
        );
    }

    let store = Store::open(&db.path).unwrap();
    store.confirm_card_refund(reversal_id).unwrap();
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM payments WHERE refund_status = 'confirmed' AND refund_confirmed_at IS NOT NULL"),
        1
    );
}

#[test]
fn failed_migration_leaves_database_unchanged_and_can_be_retried() {
    let db = TempDb::new("migration-fail");
    build_phase_two_database(&db);
    exec(
        &db,
        "CREATE TRIGGER fail_migration BEFORE UPDATE ON sales \
         BEGIN SELECT RAISE(ABORT, 'simulierter Migrationsabbruch'); END;",
    );
    assert!(Store::open(&db.path).is_err());
    // Nichts teilweise migriert: keine neuen Spalten, alte Werte und Version.
    let conn = Connection::open(&db.path).unwrap();
    assert!(!table_has_column(&conn, "payments", "refund_status").unwrap());
    drop(conn);
    assert_eq!(count(&db, "PRAGMA user_version"), 0);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM sales WHERE is_demo_bar_sale = 0"),
        3
    );
    assert_eq!(
        count(
            &db,
            "SELECT confirmed FROM payments WHERE sale_id = 4 AND method = 'card'"
        ),
        1
    );

    exec(&db, "DROP TRIGGER fail_migration;");
    let store = Store::open(&db.path).unwrap();
    assert_eq!(store.list_sales().unwrap().len(), 4);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM payments WHERE refund_status = 'unknown' AND confirmed = 0"
        ),
        1
    );
}

#[test]
fn park_names_and_reversal_reasons_need_visible_text() {
    let db = TempDb::new("visible");
    let store = Store::open(&db.path).unwrap();
    store.save_demo_sale(sample_request("sale")).unwrap();
    let invisible = [
        "",
        "   ",
        "\t\n",
        "\u{200B}",
        "\u{FEFF}",
        "\u{200D}",
        " \u{200B}\u{200D}\u{FEFF} ",
        "\u{0301}",
        "\u{0301}\u{0308}",
        "\u{2060}",
        "\u{00AD}",
        "\u{3000}",
        "\u{E000}",
        "\u{0007}",
    ];
    for value in invisible {
        assert!(
            store.park_order(&parked("p-invisible", value)).is_err(),
            "Parkname {value:?} angenommen"
        );
        assert!(
            store
                .reverse_sale(&ReverseSaleRequest {
                    employee_id: None,
                    request_id: "rev-invisible".into(),
                    sale_id: 1,
                    reason: value.into(),
                })
                .is_err(),
            "Stornogrund {value:?} angenommen"
        );
    }
    assert!(store.list_parked_orders().unwrap().is_empty());
    assert_eq!(count(&db, "SELECT COUNT(*) FROM sales"), 1);

    store
        .park_order(&parked("p-ok", "e\u{0301} Tisch"))
        .unwrap();
    store
        .park_order(&parked("p-emoji", "👨\u{200D}🍳"))
        .unwrap();
    store
        .reverse_sale(&ReverseSaleRequest {
            employee_id: None,
            request_id: "rev-ok".into(),
            sale_id: 1,
            reason: "  Kunde storniert  ".into(),
        })
        .unwrap();
    let sales = store.list_sales().unwrap();
    assert_eq!(sales[1].reversal_reason.as_deref(), Some("Kunde storniert"));
}

#[test]
fn discard_parked_order_removes_only_unpaid_order() {
    let db = TempDb::new("discard");
    let store = Store::open(&db.path).unwrap();
    let keep = parked("keep", "Bleibt");
    let drop_me = parked("drop", "Weg");
    let sold = parked("sold", "Bezahlt");
    store.park_order(&keep).unwrap();
    store.park_order(&drop_me).unwrap();
    store.park_order(&sold).unwrap();
    store
        .save_demo_sale(parked_sale_request("sale-sold", &sold, false))
        .unwrap();
    let sales_before = store.list_sales().unwrap();

    store.discard_parked_order("drop").unwrap();
    // Idempotent: erneutes Verwerfen ist ohne Wirkung.
    store.discard_parked_order("drop").unwrap();
    // Eine bereits abgerechnete Park-ID verändert keine Verkäufe.
    store.discard_parked_order("sold").unwrap();
    assert!(store.discard_parked_order("").is_err());
    assert!(store.discard_parked_order("  ").is_err());
    assert!(store.discard_parked_order("a\u{0000}b").is_err());
    drop(store);

    let store = Store::open(&db.path).unwrap();
    let remaining = store.list_parked_orders().unwrap();
    assert_eq!(remaining, vec![keep]);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM parked_order_lines WHERE parked_id = 'drop'"
        ),
        0
    );
    assert_eq!(store.list_sales().unwrap(), sales_before);
    // Verworfene Parkbestellung kann nicht mehr abgerechnet werden.
    assert!(store
        .save_demo_sale(parked_sale_request("sale-dropped", &drop_me, false))
        .is_err());
}

#[test]
fn sales_page_is_bounded_stable_and_resolves_reversals() {
    let db = TempDb::new("page");
    let store = Store::open(&db.path).unwrap();
    for index in 0..65 {
        store
            .save_demo_sale(sample_request(&format!("sale-{index}")))
            .unwrap();
    }
    // Storno des ältesten Verkaufs (Seite 3) und eines neuen (Seite 1).
    let old_rev = store
        .reverse_sale(&ReverseSaleRequest {
            employee_id: None,
            request_id: "rev-old".into(),
            sale_id: 1,
            reason: "Alt".into(),
        })
        .unwrap();
    store
        .reverse_sale(&ReverseSaleRequest {
            employee_id: None,
            request_id: "rev-new".into(),
            sale_id: 65,
            reason: "Neu".into(),
        })
        .unwrap();

    let first = store.list_sales_page(None).unwrap();
    assert_eq!(first.sales.len(), SALES_PAGE_SIZE);
    assert!(first.has_more);
    assert_eq!(first.sales[0].sale_id, 65);
    assert!(first.sales.iter().all(|sale| !sale.is_reversal));
    assert!(first.sales.windows(2).all(|w| w[0].sale_id > w[1].sale_id));
    assert_eq!(first.sales[0].reversal.as_ref().unwrap().reason, "Neu");

    // Ein neuer Verkauf zwischen den Seiten verschiebt die Fortsetzung nicht.
    store.save_demo_sale(sample_request("sale-late")).unwrap();
    let second = store
        .list_sales_page(Some(first.sales.last().unwrap().sale_id))
        .unwrap();
    assert_eq!(second.sales.len(), SALES_PAGE_SIZE);
    assert!(second.has_more);
    assert_eq!(second.sales[0].sale_id, 35);
    let third = store
        .list_sales_page(Some(second.sales.last().unwrap().sale_id))
        .unwrap();
    assert_eq!(third.sales.len(), 5);
    assert!(!third.has_more);
    let oldest = third.sales.last().unwrap();
    assert_eq!(oldest.sale_id, 1);
    let info = oldest.reversal.as_ref().unwrap();
    assert_eq!(info.sale_id, old_rev.sale_id);
    assert_eq!(info.total_cents, -sample_total());
    assert!(oldest.is_reversed);
    assert_eq!(oldest.reversed_by_sale_id, Some(old_rev.sale_id));
    assert!(store.list_sales_page(Some(1)).unwrap().sales.is_empty());

    let json = serde_json::to_value(&third).unwrap();
    assert!(json.get("hasMore").is_some());
    let reversal = &json["sales"][4]["reversal"];
    for key in [
        "saleId",
        "createdAt",
        "totalCents",
        "reason",
        "cardRefundCents",
        "cardRefundConfirmed",
    ] {
        assert!(reversal.get(key).is_some(), "{key} fehlt");
    }
    assert!(json["sales"][0]["reversal"].is_null());
}

#[test]
fn interrupted_park_update_keeps_previous_version_after_restart() {
    let db = TempDb::new("park-abort");
    let original = parked("park", "Tisch 7");
    {
        let store = Store::open(&db.path).unwrap();
        store.park_order(&original).unwrap();
    }
    exec(
        &db,
        "CREATE TRIGGER fail_park BEFORE INSERT ON parked_order_lines WHEN NEW.line_index = 1 \
         BEGIN SELECT RAISE(ABORT, 'simulierter Abbruch'); END;",
    );
    let mut updated = original.clone();
    updated.name = "Tisch 7 neu".into();
    updated.lines[0].quantity = 4;
    {
        let store = Store::open(&db.path).unwrap();
        assert!(store.park_order(&updated).is_err());
    }
    let store = Store::open(&db.path).unwrap();
    assert_eq!(store.get_parked_order("park").unwrap(), Some(original));
    exec(&db, "DROP TRIGGER fail_park;");
    store.park_order(&updated).unwrap();
    store.park_order(&updated).unwrap();
    assert_eq!(store.list_parked_orders().unwrap(), vec![updated]);
}

#[test]
fn interrupted_split_sale_and_park_removal_roll_back_and_retry_once() {
    for (name, trigger) in [
        (
            "split-part",
            "CREATE TRIGGER fail_step BEFORE INSERT ON payments WHEN NEW.payment_index = 1 \
             BEGIN SELECT RAISE(ABORT, 'simulierter Abbruch'); END;",
        ),
        (
            "park-removal",
            "CREATE TRIGGER fail_step BEFORE DELETE ON parked_orders \
             BEGIN SELECT RAISE(ABORT, 'simulierter Abbruch'); END;",
        ),
        (
            "vat-write",
            "CREATE TRIGGER fail_step BEFORE INSERT ON sale_vat \
             BEGIN SELECT RAISE(ABORT, 'simulierter Abbruch'); END;",
        ),
    ] {
        let db = TempDb::new(name);
        let order = parked("park-split", "Tisch 9");
        let req = parked_sale_request("split-sale", &order, true);
        {
            let store = Store::open(&db.path).unwrap();
            store.park_order(&order).unwrap();
        }
        exec(&db, trigger);
        {
            let store = Store::open(&db.path).unwrap();
            assert!(store.save_demo_sale(req.clone()).is_err(), "{name}");
        }
        // Neustart: kein halber Verkauf, Parkbestellung vollständig erhalten.
        let store = Store::open(&db.path).unwrap();
        assert!(store.status(&req).unwrap().is_none(), "{name}");
        for table in ["sales", "sale_lines", "payments", "sale_vat"] {
            assert_eq!(
                count(&db, &format!("SELECT COUNT(*) FROM {table}")),
                0,
                "{name} {table}"
            );
        }
        assert_eq!(
            store.get_parked_order("park-split").unwrap(),
            Some(order.clone())
        );

        exec(&db, "DROP TRIGGER fail_step;");
        let first = store.save_demo_sale(req.clone()).unwrap();
        let again = store.save_demo_sale(req.clone()).unwrap();
        assert_eq!(first, again, "{name}");
        assert_eq!(count(&db, "SELECT COUNT(*) FROM sales"), 1, "{name}");
        assert_eq!(count(&db, "SELECT COUNT(*) FROM payments"), 2, "{name}");
        assert!(store.get_parked_order("park-split").unwrap().is_none());
    }
}

#[test]
fn interrupted_reversal_preserves_original_and_retries_once() {
    for (name, trigger) in [
        (
            "rev-vat",
            "CREATE TRIGGER fail_rev BEFORE INSERT ON sale_vat WHEN NEW.gross_cents < 0 \
             BEGIN SELECT RAISE(ABORT, 'simulierter Abbruch'); END;",
        ),
        (
            "rev-card",
            "CREATE TRIGGER fail_rev BEFORE INSERT ON payments WHEN NEW.amount_cents < 0 AND NEW.method = 'card' \
             BEGIN SELECT RAISE(ABORT, 'simulierter Abbruch'); END;",
        ),
    ] {
        let db = TempDb::new(name);
        let request = ReverseSaleRequest {
            employee_id: None,
            request_id: "rev".into(),
            sale_id: 1,
            reason: "Abbruchtest".into(),
        };
        let original = {
            let store = Store::open(&db.path).unwrap();
            store.save_demo_sale(split_request("sale")).unwrap();
            store.list_sales().unwrap()
        };
        exec(&db, trigger);
        {
            let store = Store::open(&db.path).unwrap();
            assert!(store.reverse_sale(&request).is_err(), "{name}");
        }
        let store = Store::open(&db.path).unwrap();
        assert_eq!(store.list_sales().unwrap(), original, "{name}");
        assert_eq!(store.reversal_id(1).unwrap(), None);

        exec(&db, "DROP TRIGGER fail_rev;");
        let reversal = store.reverse_sale(&request).unwrap();
        assert_eq!(store.reverse_sale(&request).unwrap(), reversal);
        let sales = store.list_sales().unwrap();
        assert_eq!(sales.len(), 2, "{name}");
        let storno = &sales[1];
        assert_eq!(storno.lines.len(), original[0].lines.len());
        assert_eq!(storno.payments.len(), 2);
        assert_eq!(storno.vat_breakdown.len(), original[0].vat_breakdown.len());
        assert_eq!(sales[0].payments, original[0].payments);
        assert_eq!(sales[0].lines, original[0].lines);
    }
}

#[test]
fn takeaway_vat_and_ayran_are_exact_through_discount_and_reversal() {
    let db = TempDb::new("takeaway");
    let store = Store::open(&db.path).unwrap();
    let bread = product_line("kornspitz", "b", 1);
    let milk = product_line("ayran", "a", 1);
    assert_eq!((bread.vat_rate, milk.vat_rate), (49, 100));
    let mut service = bread.clone();
    service
        .extras
        .push(catalog::product("kornspitz").unwrap().extras[0].clone());
    {
        let conn = store.conn.lock().unwrap();
        assert!(catalog::check_lines(&conn, &[service.clone()], &[]).is_err());
        service.vat_rate = 100;
        catalog::check_lines(&conn, &[service], &[]).unwrap();
    }
    let mut order = payable_request("reduced", vec![bread, milk, product_line("cola", "c", 1)]);
    assert_eq!(
        parse_journal_request(&serde_json::to_string(&order).unwrap()).unwrap(),
        order
    );
    for discount in [0, 76] {
        order.request_id = format!("original-{discount}");
        order.discount_cents = discount;
        order.payments = vec![cash(760 - discount, 1000)];
        let sale = store.save_demo_sale(order.clone()).unwrap();
        store
            .reverse_sale(&ReverseSaleRequest {
                employee_id: None,
                request_id: format!("reverse-{discount}"),
                sale_id: sale.sale_id,
                reason: "Retour".into(),
            })
            .unwrap();
        let rows = store.list_sales().unwrap();
        let taxes = |i: usize| {
            rows[i]
                .vat_breakdown
                .iter()
                .map(|g| g.vat_cents)
                .collect::<Vec<_>>()
        };
        let expected = if discount == 0 {
            vec![10, 23, 48]
        } else {
            vec![9, 20, 44]
        };
        assert_eq!(taxes(rows.len() - 2), expected);
        assert_eq!(
            taxes(rows.len() - 1),
            expected.iter().map(|v| -v).collect::<Vec<_>>()
        );
    }
}

// ---------------------------------------------------------------------------
// Phase 3: lokaler Katalog
// ---------------------------------------------------------------------------

fn find<'a>(catalog: &'a mut catalog::Catalog, id: &str) -> &'a mut catalog::CatalogProduct {
    catalog
        .products
        .iter_mut()
        .find(|product| product.product_id == id)
        .unwrap()
}

fn langos() -> catalog::CatalogProduct {
    catalog::CatalogProduct {
        open_price: false,
        product_id: "langos".into(),
        name: "Lángos".into(),
        unit_price_cents: 550,
        category_id: "speisen".into(),
        vat_rate: 100,
        extras: vec![
            catalog::CatalogExtra {
                id: "knoblauch".into(),
                name: "Knoblauch".into(),
                price_cents: 30,
            },
            catalog::CatalogExtra {
                id: "kaese".into(),
                name: "Käse".into(),
                price_cents: 120,
            },
        ],
        button_label: "Lángos 🔥".into(),
        button_color: "rose".into(),
        button_art: "auto".into(),
        visible: true,
        archived: false,
        vat_rate_with_extras: 200,
    }
}

fn catalog_line(product: &catalog::CatalogProduct, line_id: &str, extras: &[usize]) -> SaleLine {
    let extras: Vec<LineExtra> = extras
        .iter()
        .map(|&index| LineExtra {
            id: product.extras[index].id.clone(),
            name: product.extras[index].name.clone(),
            price_cents: product.extras[index].price_cents,
        })
        .collect();
    SaleLine {
        bundle_id: None,
        bundle_instance: None,
        bundle_name: None,
        product_id: product.product_id.clone(),
        name: product.name.clone(),
        unit_price_cents: product.unit_price_cents,
        quantity: 1,
        line_id: line_id.into(),
        vat_rate: if extras.is_empty() {
            product.vat_rate
        } else {
            product.vat_rate_with_extras
        },
        extras,
        note: String::new(),
    }
}

#[test]
fn catalog_is_seeded_once_and_changes_survive_restart() {
    let db = TempDb::new("catalog-seed");
    let mut expected = catalog::seed();
    {
        let store = Store::open(&db.path).unwrap();
        let loaded = store.get_catalog().unwrap();
        assert_eq!(loaded, expected);
        assert_eq!(count(&db, "PRAGMA user_version"), SCHEMA_VERSION);

        // Umbenennen, Umsortieren, neue Kategorie, Tastenanpassung, neuer Artikel.
        expected.categories.swap(0, 2);
        expected.categories[0].label = "Snacks".into();
        expected.categories.push(catalog::CatalogCategory {
            id: "aktion".into(),
            label: " Aktion ".into(),
        });
        let mut product = langos();
        product.category_id = "aktion".into();
        expected.products.insert(0, product);
        let cola = find(&mut expected, "cola");
        cola.button_label = "Coke".into();
        cola.button_color = "blue".into();
        cola.visible = false;
        cola.unit_price_cents = 310;
        find(&mut expected, "radler").archived = true;
        let saved = store.save_catalog(expected.clone()).unwrap();
        assert_eq!(saved.revision, 2);
        expected.revision = 2;
        expected.categories[3].label = "Aktion".into();
        assert_eq!(saved, expected);
    }
    for _ in 0..2 {
        let store = Store::open(&db.path).unwrap();
        assert_eq!(store.get_catalog().unwrap(), expected);
    }
    // Auch eine erneut durchlaufene Migration (Version zurückgesetzt) befüllt nicht neu.
    exec(&db, "PRAGMA user_version = 4;");
    let store = Store::open(&db.path).unwrap();
    assert_eq!(store.get_catalog().unwrap(), expected);
}

#[test]
fn catalog_save_checks_revision_and_rolls_back_invalid_or_failed_writes() {
    let db = TempDb::new("catalog-rollback");
    let store = Store::open(&db.path).unwrap();
    let original = store.get_catalog().unwrap();

    let mut stale = original.clone();
    stale.revision = 7;
    let error = store.save_catalog(stale).unwrap_err();
    assert!(error.contains("zwischenzeitlich geändert"), "{error}");

    let mut removed = original.clone();
    removed
        .products
        .retain(|product| product.product_id != "bosna");
    assert!(store
        .save_catalog(removed)
        .unwrap_err()
        .contains("nur archiviert"));

    let mut unused_category = original.clone();
    unused_category.categories.remove(2);
    assert!(store
        .save_catalog(unused_category)
        .unwrap_err()
        .contains("existiert nicht"));

    // Simulierter Schreibabbruch mitten im Ersetzen.
    exec(
        &db,
        "CREATE TRIGGER fail_catalog BEFORE INSERT ON catalog_extras WHEN NEW.id = 'butter' \
         BEGIN SELECT RAISE(ABORT, 'simulierter Abbruch'); END;",
    );
    let mut changed = original.clone();
    find(&mut changed, "bosna").unit_price_cents = 999;
    assert!(store.save_catalog(changed.clone()).is_err());
    assert_eq!(store.get_catalog().unwrap(), original);
    exec(&db, "DROP TRIGGER fail_catalog;");

    let saved = store.save_catalog(changed.clone()).unwrap();
    assert_eq!(saved.revision, original.revision + 1);
    // Zweites Speichern mit veralteter Revision wird abgelehnt.
    assert!(store.save_catalog(changed).is_err());
    drop(store);
    assert_eq!(Store::open(&db.path).unwrap().get_catalog().unwrap(), saved);
}

#[test]
fn phase_two_database_gets_catalog_without_touching_history() {
    let db = TempDb::new("catalog-migrate");
    {
        let store = Store::open(&db.path).unwrap();
        store.save_demo_sale(sample_request("before")).unwrap();
        store.park_order(&parked("p", "Tisch")).unwrap();
    }
    exec(
        &db,
        "DROP TABLE catalog_bundle_items; DROP TABLE catalog_bundles;
         ALTER TABLE sale_lines DROP COLUMN bundle_id; ALTER TABLE sale_lines DROP COLUMN bundle_instance;
         ALTER TABLE sale_lines DROP COLUMN bundle_name; ALTER TABLE sale_lines DROP COLUMN open_price;
         ALTER TABLE parked_order_lines DROP COLUMN bundle_id; ALTER TABLE parked_order_lines DROP COLUMN bundle_instance;
         ALTER TABLE parked_order_lines DROP COLUMN bundle_name;
         DROP TABLE catalog_extras; DROP TABLE catalog_products; DROP TABLE catalog_categories; \
         DROP TABLE catalog_meta; PRAGMA user_version = 4;",
    );
    let before = count(&db, "SELECT SUM(total_cents) FROM sales");
    let store = Store::open(&db.path).unwrap();
    assert_eq!(store.get_catalog().unwrap(), catalog::seed());
    assert_eq!(count(&db, "SELECT SUM(total_cents) FROM sales"), before);
    let order = store.get_parked_order("p").unwrap().unwrap();
    assert_eq!(order, parked("p", "Tisch"));
    store
        .save_demo_sale(parked_sale_request("after", &order, false))
        .unwrap();
}

#[test]
fn failed_catalog_migration_keeps_previous_schema() {
    let db = TempDb::new("catalog-migrate-fail");
    {
        Store::open(&db.path).unwrap();
    }
    exec(
        &db,
        "DROP TABLE catalog_bundle_items; DROP TABLE catalog_bundles;
         ALTER TABLE sale_lines DROP COLUMN bundle_id; ALTER TABLE sale_lines DROP COLUMN bundle_instance;
         ALTER TABLE sale_lines DROP COLUMN bundle_name; ALTER TABLE sale_lines DROP COLUMN open_price;
         ALTER TABLE parked_order_lines DROP COLUMN bundle_id; ALTER TABLE parked_order_lines DROP COLUMN bundle_instance;
         ALTER TABLE parked_order_lines DROP COLUMN bundle_name;
         DROP TABLE catalog_extras; DROP TABLE catalog_products; DROP TABLE catalog_categories; \
         DROP TABLE catalog_meta; PRAGMA user_version = 4; \
         CREATE TABLE catalog_extras (sabotage INTEGER);",
    );
    assert!(Store::open(&db.path).is_err());
    assert_eq!(count(&db, "PRAGMA user_version"), 4);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('catalog_meta', 'catalog_products')"
        ),
        0
    );
    exec(&db, "DROP TABLE catalog_extras;");
    assert_eq!(
        Store::open(&db.path).unwrap().get_catalog().unwrap(),
        catalog::seed()
    );
}

#[test]
fn new_product_sells_immediately_with_extras_and_configured_vat() {
    let db = TempDb::new("catalog-new-product");
    let store = Store::open(&db.path).unwrap();
    let mut catalog = store.get_catalog().unwrap();
    let product = langos();
    let plain = catalog_line(&product, "plain", &[]);
    // Vor dem Anlegen unbekannt.
    let error = store
        .save_demo_sale(payable_request("too-early", vec![plain.clone()]))
        .unwrap_err();
    assert!(error.contains("nicht mehr im aktiven Sortiment"), "{error}");

    catalog.products.push(product.clone());
    store.save_catalog(catalog).unwrap();

    let extra = catalog_line(&product, "extra", &[1, 0]);
    let sale = store
        .save_demo_sale(payable_request(
            "langos",
            vec![plain.clone(), extra.clone()],
        ))
        .unwrap();
    assert_eq!(sale.total_cents, 550 + 550 + 150);
    let record = store.list_sales().unwrap().pop().unwrap();
    let rates: Vec<i64> = record
        .vat_breakdown
        .iter()
        .map(|row| row.vat_rate)
        .collect();
    assert_eq!(rates, vec![100, 200]);
    assert_eq!(record.lines[1].extras, extra.extras);

    // Falscher Steuersatz, falscher Preis, fremdes Extra.
    let mut wrong_vat = plain.clone();
    wrong_vat.vat_rate = 200;
    let mut wrong_price = plain.clone();
    wrong_price.unit_price_cents = 1;
    let mut foreign_extra = plain.clone();
    foreign_extra.extras.push(LineExtra {
        id: "butter".into(),
        name: "Butter".into(),
        price_cents: 50,
    });
    foreign_extra.vat_rate = 200;
    for (index, line) in [wrong_vat, wrong_price, foreign_extra]
        .into_iter()
        .enumerate()
    {
        let error = store
            .save_demo_sale(payable_request(&format!("bad-{index}"), vec![line]))
            .unwrap_err();
        assert!(error.starts_with("Position 1:"), "{error}");
    }

    // Archivierte Artikel sind nicht mehr verkaufbar, die Historie bleibt.
    let mut catalog = store.get_catalog().unwrap();
    find(&mut catalog, "langos").archived = true;
    store.save_catalog(catalog).unwrap();
    assert!(store
        .save_demo_sale(payable_request("archived", vec![plain]))
        .is_err());
    assert_eq!(store.list_sales().unwrap().pop().unwrap(), record);
}

#[test]
fn parked_lines_keep_original_terms_after_catalog_changes() {
    let db = TempDb::new("catalog-parked");
    let store = Store::open(&db.path).unwrap();
    let order = ParkedOrder {
        id: "tisch".into(),
        name: "Tisch 4".into(),
        lines: vec![
            product_line("bosna", "b", 2),
            {
                let mut bread = product_line("kornspitz", "k", 1);
                bread.extras = catalog::product("kornspitz").unwrap().extras[1..2].to_vec();
                bread.vat_rate = 100;
                bread
            },
            product_line("cola", "c", 1),
        ],
        note: String::new(),
        discount_cents: 0,
    };
    store.park_order(&order).unwrap();
    store.park_order(&parked("andere", "Andere")).unwrap();

    // Preis-, Namens-, Steuer- und Extrasänderung sowie Archivierung.
    let mut catalog = store.get_catalog().unwrap();
    find(&mut catalog, "bosna").unit_price_cents = 590;
    let bread = find(&mut catalog, "kornspitz");
    bread.name = "Kornspitz XL".into();
    bread.extras[1].price_cents = 70;
    bread.vat_rate_with_extras = 200;
    find(&mut catalog, "cola").archived = true;
    store.save_catalog(catalog).unwrap();
    drop(store);

    let store = Store::open(&db.path).unwrap();
    let stored = store.get_parked_order("tisch").unwrap().unwrap();
    assert_eq!(stored, order);

    // Unverändert neu parken, auch zusammen mit einem neuen Artikel.
    let mut updated = stored.clone();
    let mut fresh = product_line("bosna", "neu", 1);
    fresh.unit_price_cents = 590;
    updated.lines.push(fresh);
    store.park_order(&updated).unwrap();

    // Erfundene historische Konditionen und Mengenerhöhung werden abgelehnt.
    let mut invented = updated.clone();
    invented.lines[0].unit_price_cents = 300;
    let mut more = updated.clone();
    more.lines[0].quantity = 3;
    let mut new_line_old_price = updated.clone();
    new_line_old_price
        .lines
        .push(product_line("bosna", "erfunden", 1));
    for bad in [invented, more, new_line_old_price] {
        let error = store.park_order(&bad).unwrap_err();
        assert!(error.starts_with("Position "), "{error}");
    }
    // Fremde Park-ID: gespeicherte Positionen einer anderen Bestellung zählen nicht.
    let mut stolen = updated.clone();
    stolen.id = "andere".into();
    assert!(store.park_order(&stolen).is_err());
    let mut copied = updated.clone();
    copied.id = "kopie".into();
    assert!(store.park_order(&copied).is_err());
    let mut fake_sale = parked_sale_request("ohne-park", &updated, false);
    fake_sale.parked_order_id = None;
    fake_sale.lines[0].quantity = 2;
    assert!(store.save_demo_sale(fake_sale).is_err());

    // Geringere Menge zu Originalkonditionen ist erlaubt.
    let mut fewer = updated.clone();
    fewer.lines[0].quantity = 1;
    store.park_order(&fewer).unwrap();
    assert_eq!(store.get_parked_order("tisch").unwrap().unwrap(), fewer);

    // Wiederaufnahme und Verkauf mit den gespeicherten Originalpositionen.
    let gross: i64 = fewer
        .lines
        .iter()
        .map(|line| {
            (line.unit_price_cents + line.extras.iter().map(|e| e.price_cents).sum::<i64>())
                * line.quantity
        })
        .sum();
    let mut sale = parked_sale_request("tisch-sale", &fewer, false);
    sale.payments = vec![cash(gross, gross)];
    let result = store.save_demo_sale(sale.clone()).unwrap();
    assert_eq!(result.total_cents, 490 + 270 + 290 + 590);
    assert_eq!(store.save_demo_sale(sale).unwrap(), result);
    assert!(store.get_parked_order("tisch").unwrap().is_none());
    let record = store.list_sales().unwrap().pop().unwrap();
    assert_eq!(record.lines[1].name, "Kornspitz");
    assert_eq!(record.lines[1].vat_rate, 100);
}

#[test]
fn history_reversal_and_retries_ignore_later_catalog_changes() {
    let db = TempDb::new("catalog-history");
    let store = Store::open(&db.path).unwrap();
    let request = split_request("hist");
    let sale = store.save_demo_sale(request.clone()).unwrap();
    let before = store.list_sales().unwrap();

    let mut catalog = store.get_catalog().unwrap();
    for product in &mut catalog.products {
        product.unit_price_cents += 100;
        product.name.push_str(" neu");
        product.vat_rate = 200;
        product.vat_rate_with_extras = 200;
        product.extras.clear();
        product.archived = true;
    }
    store.save_catalog(catalog).unwrap();
    drop(store);

    let store = Store::open(&db.path).unwrap();
    assert_eq!(store.list_sales().unwrap(), before);
    assert_eq!(store.status(&request).unwrap(), Some(sale.clone()));
    assert_eq!(store.save_demo_sale(request).unwrap(), sale);
    let reversal = ReverseSaleRequest {
        employee_id: None,
        request_id: "hist-rev".into(),
        sale_id: sale.sale_id,
        reason: "Reklamation".into(),
    };
    let reversed = store.reverse_sale(&reversal).unwrap();
    assert_eq!(store.reverse_sale(&reversal).unwrap(), reversed);
    store.confirm_card_refund(reversed.sale_id).unwrap();
    assert_eq!(store.list_sales().unwrap()[0].lines, before[0].lines);
}

#[test]
fn history_checks_refund_amount_and_supports_legacy_reason() {
    let db = TempDb::new("legacy-reason");
    let (_, reversal) = build_phase_two_database(&db);
    exec(
        &db,
        "UPDATE sales SET reversal_reason=char(8203) WHERE is_reversal=1",
    );
    let store = Store::open(&db.path).unwrap();
    let page = store.list_sales_page(None).unwrap();
    assert!(page.sales[0]
        .reversal
        .as_ref()
        .unwrap()
        .reason
        .contains("Altbestand"));
    store.confirm_card_refund(reversal).unwrap();
    assert!(
        store.list_sales_page(None).unwrap().sales[0]
            .reversal
            .as_ref()
            .unwrap()
            .card_refund_confirmed
    );
    exec(
        &db,
        "UPDATE payments SET amount_cents=amount_cents-1 WHERE sale_id=4 AND method='card'",
    );
    assert!(store.list_sales_page(None).is_err());
}

// ---------------------------------------------------------------------------
// Phase 3 Nachbesserung: Schemaversion und Generationszähler
// ---------------------------------------------------------------------------

fn generation(db: &TempDb) -> i64 {
    count(
        db,
        "SELECT generation FROM ledger_generation WHERE slot = 1",
    )
}

/// Befund f-mxu9y01cnkge: Eine neuere Schemaversion mit zusätzlicher,
/// befüllter Produktspalte wird weder geöffnet noch durch einen
/// Katalogersatz überschrieben.
#[test]
fn newer_schema_with_extra_column_is_never_written() {
    let db = TempDb::new("downgrade");
    let products = {
        let store = Store::open(&db.path).unwrap();
        store.get_catalog().unwrap().products.len() as i64
    };
    exec(
        &db,
        &format!(
            "ALTER TABLE catalog_products ADD COLUMN barcode TEXT; \
             UPDATE catalog_products SET barcode = 'EAN-' || product_id; \
             PRAGMA user_version = {};",
            SCHEMA_VERSION + 1
        ),
    );
    let before = fs::read(&db.path).unwrap();
    assert_eq!(Store::open(&db.path).err().unwrap(), NEWER_SCHEMA);
    assert_eq!(fs::read(&db.path).unwrap(), before);
    assert_eq!(count(&db, "PRAGMA user_version"), SCHEMA_VERSION + 1);
    assert_eq!(
        count(&db, "SELECT COUNT(barcode) FROM catalog_products"),
        products
    );

    // Eine während des Betriebs angehobene Version sperrt den Katalogersatz.
    exec(&db, &format!("PRAGMA user_version = {SCHEMA_VERSION};"));
    let store = Store::open(&db.path).unwrap();
    let mut catalog = store.get_catalog().unwrap();
    catalog.products[0].visible = false;
    assert_eq!(
        store.save_catalog(catalog.clone()).unwrap_err(),
        NEWER_SCHEMA
    );
    exec(
        &db,
        &format!("PRAGMA user_version = {};", SCHEMA_VERSION + 1),
    );
    let generation_before = generation(&db);
    assert_eq!(store.save_catalog(catalog).unwrap_err(), NEWER_SCHEMA);
    assert_eq!(
        count(&db, "SELECT COUNT(barcode) FROM catalog_products"),
        products
    );
    assert_eq!(generation(&db), generation_before);
}

/// Befund f-mxu9y01c65hw (Verkaufsdatei): jede dauerhafte Änderung erhöht
/// den Generationszähler in derselben Transaktion, Wiederholungen und
/// abgelehnte Änderungen nicht.
#[test]
fn every_durable_change_advances_ledger_generation_once() {
    let db = TempDb::new("generation");
    let store = Store::open(&db.path).unwrap();
    assert_eq!(generation(&db), 0);
    let mut expected = 0;
    let mut step = |label: &str| {
        expected += 1;
        assert_eq!(generation(&db), expected, "{label}");
    };

    let mut catalog = store.get_catalog().unwrap();
    catalog.products[0].button_color = "blue".into();
    store.save_catalog(catalog.clone()).unwrap();
    step("Sortiment");
    assert!(store.save_catalog(catalog).is_err());
    assert_eq!(generation(&db), 1, "veraltete Revision");

    store.park_order(&parked("p", "Otto")).unwrap();
    step("Parken");
    store.discard_parked_order("p").unwrap();
    step("Verwerfen");

    let mut request = sample_request("g-card");
    request.payments = vec![card(sample_total())];
    let sale = store.save_demo_sale(request.clone()).unwrap();
    step("Verkauf");
    store.save_demo_sale(request).unwrap();
    assert_eq!(generation(&db), 4, "idempotente Wiederholung");

    let reversal = ReverseSaleRequest {
        employee_id: None,
        request_id: "g-rev".into(),
        sale_id: sale.sale_id,
        reason: "Retour".into(),
    };
    let reversed = store.reverse_sale(&reversal).unwrap();
    step("Storno");
    store.reverse_sale(&reversal).unwrap();
    store.confirm_card_refund(reversed.sale_id).unwrap();
    step("Erstattung");
    store.confirm_card_refund(reversed.sale_id).unwrap();
    assert_eq!(
        generation(&db),
        6,
        "bestätigte Erstattung bleibt unverändert"
    );
}

/// Gespeicherte Anfrage als JSON-Objekt, wie sie Journal und Reservierung ablegen.
fn stored_value(request: &SaleRequest) -> serde_json::Value {
    serde_json::to_value(request).unwrap()
}

/// Phase-2-Form: Zahlungen kannten noch kein `tipCents`.
fn without_tips(mut value: serde_json::Value) -> serde_json::Value {
    for payment in value["payments"].as_array_mut().unwrap() {
        payment.as_object_mut().unwrap().remove("tipCents");
    }
    value
}

fn parse_both(value: &serde_json::Value) -> [Result<SaleRequest, String>; 2] {
    let json = value.to_string();
    [
        parse_journal_request(&json),
        parse_reservation_request(&json),
    ]
}

#[test]
fn stored_requests_require_explicit_parked_reference() {
    let order = sample_request("park-ref");

    // Fehlende Parkreferenz wird in Journal und Reservierung gesperrt.
    let mut missing = stored_value(&order);
    missing.as_object_mut().unwrap().remove("parkedOrderId");
    for result in parse_both(&missing) {
        let error = result.unwrap_err();
        assert!(error.contains("keine Parkreferenz"), "{error}");
    }

    // Ausdrücklich gespeichertes JSON-null bleibt zulässig.
    let explicit_null = stored_value(&order);
    assert!(explicit_null["parkedOrderId"].is_null());
    for result in parse_both(&explicit_null) {
        assert_eq!(result.unwrap(), order);
    }

    let duplicate = explicit_null
        .to_string()
        .replacen('{', r#"{"parkedOrderId":"park-7","#, 1);
    assert!(parse_journal_request(&duplicate).is_err());
    assert!(parse_reservation_request(&duplicate).is_err());

    // Gültige Park-ID wird unverändert übernommen.
    let mut with_park = order.clone();
    with_park.parked_order_id = Some("park-7".into());
    for result in parse_both(&stored_value(&with_park)) {
        assert_eq!(result.unwrap(), with_park);
    }

    // Leere, unsichtbare, zu lange oder falsch typisierte Referenzen sind gesperrt.
    let invalid_refs = [
        serde_json::json!(""),
        serde_json::json!("   "),
        serde_json::json!("park\u{7}"),
        serde_json::json!("\u{200b}"),
        serde_json::json!("p".repeat(MAX_ID_LEN + 1)),
        serde_json::json!(7),
        serde_json::json!(false),
        serde_json::json!([]),
        serde_json::json!({ "id": "park-7" }),
    ];
    for reference in invalid_refs {
        let mut value = stored_value(&order);
        value["parkedOrderId"] = reference.clone();
        for result in parse_both(&value) {
            let error = result.unwrap_err();
            assert!(
                error.contains("ungültige Parkreferenz"),
                "{reference}: {error}"
            );
        }
    }
}

#[test]
fn reservation_has_no_phase_one_exception() {
    let food = catalog::product("kaesekrainer").unwrap();
    let legacy = serde_json::json!({
        "requestId": "old",
        "lines": [{
            "productId": food.product_id,
            "name": food.name,
            "unitPriceCents": food.unit_price_cents,
            "quantity": 1
        }]
    });
    assert!(parse_journal_request(&legacy.to_string()).is_ok());
    let error = parse_reservation_request(&legacy.to_string()).unwrap_err();
    assert!(error.starts_with("Gespeicherte Reservierung"), "{error}");
    assert!(error.contains("Zahlungsdaten"), "{error}");
}

#[test]
fn stored_requests_reject_damaged_lines_and_payments() {
    let base = stored_value(&split_request("damaged"));
    type Damage = fn(&mut serde_json::Value);
    let damages: Vec<(&str, Damage)> = vec![
        ("ohne requestId", |v| {
            v.as_object_mut().unwrap().remove("requestId");
        }),
        ("requestId als Zahl", |v| v["requestId"] = 5.into()),
        ("ohne note", |v| {
            v.as_object_mut().unwrap().remove("note");
        }),
        ("ohne discountCents", |v| {
            v.as_object_mut().unwrap().remove("discountCents");
        }),
        ("Rabatt als Kommazahl", |v| v["discountCents"] = 0.5.into()),
        ("lines fehlt", |v| {
            v.as_object_mut().unwrap().remove("lines");
        }),
        ("lines leer", |v| v["lines"] = serde_json::json!([])),
        ("lines als Objekt", |v| v["lines"] = serde_json::json!({})),
        ("Position null", |v| v["lines"][0] = serde_json::Value::Null),
        ("Position ohne lineId", |v| {
            v["lines"][0].as_object_mut().unwrap().remove("lineId");
        }),
        ("Position ohne vatRate", |v| {
            v["lines"][1].as_object_mut().unwrap().remove("vatRate");
        }),
        ("Position ohne extras", |v| {
            v["lines"][0].as_object_mut().unwrap().remove("extras");
        }),
        ("Position ohne Menge", |v| {
            v["lines"][0].as_object_mut().unwrap().remove("quantity");
        }),
        ("Preis in Euro statt Cent", |v| {
            v["lines"][0]["unitPriceCents"] = 4.9.into()
        }),
        ("Menge als Text", |v| v["lines"][0]["quantity"] = "2".into()),
        ("payments fehlt", |v| {
            v.as_object_mut().unwrap().remove("payments");
        }),
        ("payments null", |v| v["payments"] = serde_json::Value::Null),
        ("payments leer", |v| v["payments"] = serde_json::json!([])),
        ("payments als Objekt", |v| {
            v["payments"] = serde_json::json!({ "method": "cash" })
        }),
        ("Zahlung null", |v| {
            v["payments"][0] = serde_json::Value::Null
        }),
        ("Zahlung ohne Betrag", |v| {
            v["payments"][0]
                .as_object_mut()
                .unwrap()
                .remove("amountCents");
        }),
        ("Zahlung ohne Bestätigung", |v| {
            v["payments"][1]
                .as_object_mut()
                .unwrap()
                .remove("confirmed");
        }),
        ("Zahlung ohne Methode", |v| {
            v["payments"][1].as_object_mut().unwrap().remove("method");
        }),
        ("Zahlung ohne gegebenen Betrag", |v| {
            v["payments"][0]
                .as_object_mut()
                .unwrap()
                .remove("tenderedCents");
        }),
        ("Betrag als Kommazahl", |v| {
            v["payments"][1]["amountCents"] = 12.5.into()
        }),
        ("unbekannte Zahlungsart", |v| {
            v["payments"][0]["method"] = "voucher".into()
        }),
        ("Trinkgeld null", |v| {
            v["payments"][0]["tipCents"] = serde_json::Value::Null
        }),
        ("kein Objekt", |v| *v = serde_json::json!([1, 2])),
    ];
    for (name, damage) in damages {
        let mut value = base.clone();
        damage(&mut value);
        for result in parse_both(&value) {
            assert!(result.is_err(), "{name} wurde akzeptiert: {value}");
        }
    }
    for broken in ["", "{", "null", "\"text\""] {
        assert!(parse_journal_request(broken).is_err());
        assert!(parse_reservation_request(broken).is_err());
    }
}

#[test]
fn phase_two_payments_without_tips_keep_parked_references() {
    let db = TempDb::new("phase-two-open");
    let ayran = ParkedOrder {
        id: "park-ayran".into(),
        name: "Tisch Ayran".into(),
        lines: vec![product_line("ayran", "a1", 2)],
        note: String::new(),
        discount_cents: 0,
    };
    let kornspitz = ParkedOrder {
        id: "park-kornspitz".into(),
        name: "Kornspitz to go".into(),
        lines: vec![product_line("kornspitz", "k1", 3)],
        note: String::new(),
        discount_cents: 0,
    };
    // Ayran für 5,00 € mit 10,00 € bar bezahlt, Kornspitz mit Karte.
    let mut cash_order = parked_sale_request("open-cash", &ayran, false);
    cash_order.payments = vec![cash(500, 1000)];
    let mut card_order = parked_sale_request("open-card", &kornspitz, false);
    card_order.payments = vec![card(660)];

    let cash_json = without_tips(stored_value(&cash_order)).to_string();
    let card_json = without_tips(stored_value(&card_order)).to_string();
    assert!(!cash_json.contains("tipCents"));
    {
        let store = Store::open(&db.path).unwrap();
        store.park_order(&ayran).unwrap();
        store.park_order(&kornspitz).unwrap();
    }
    for _restart in 0..3 {
        let store = Store::open(&db.path).unwrap();
        for (json, original) in [(&cash_json, &cash_order), (&card_json, &card_order)] {
            let journal = parse_journal_request(json).unwrap();
            let reservation = parse_reservation_request(json).unwrap();
            assert_eq!(&journal, original);
            assert_eq!(journal, reservation);
            assert_eq!(journal.payments[0].tip_cents, 0);
            let result = match store.status(&journal).unwrap() {
                Some(done) => done,
                None => store.save_demo_sale(journal.clone()).unwrap(),
            };
            assert_eq!(result.request_id, original.request_id);
        }
        let sales = store.list_sales().unwrap();
        assert_eq!(sales.len(), 2, "keine Doppelbuchung nach Neustart");
        assert!(store.list_parked_orders().unwrap().is_empty());
        let cash_sale = sales.iter().find(|s| s.request_id == "open-cash").unwrap();
        assert_eq!(cash_sale.total_cents, 500);
        assert_eq!(cash_sale.change_cents, 500);
        assert_eq!(cash_sale.parked_order_id.as_deref(), Some("park-ayran"));
        let card_sale = sales.iter().find(|s| s.request_id == "open-card").unwrap();
        assert_eq!(card_sale.total_cents, 660);
        assert_eq!(card_sale.change_cents, 0);
        assert_eq!(card_sale.parked_order_id.as_deref(), Some("park-kornspitz"));
    }
}

#[test]
fn interrupted_bosna_card_reservation_books_exactly_once() {
    let db = TempDb::new("bosna-resume");
    let bosna = ParkedOrder {
        id: "park-bosna".into(),
        name: "Bosna Theke".into(),
        lines: vec![product_line("bosna", "b1", 1)],
        note: String::new(),
        discount_cents: 0,
    };
    let mut order = parked_sale_request("bosna-card", &bosna, false);
    order.payments = vec![card(490)];
    let reservation_json = serde_json::to_string(&order).unwrap();
    {
        let store = Store::open(&db.path).unwrap();
        store.park_order(&bosna).unwrap();
    }
    // Neustart vor der Buchung: Reservierung ist lesbar, aber noch nicht gebucht.
    {
        let store = Store::open(&db.path).unwrap();
        let reservation = parse_reservation_request(&reservation_json).unwrap();
        assert!(store.status(&reservation).unwrap().is_none());
        let saved = store.save_demo_sale(reservation).unwrap();
        assert_eq!(saved.total_cents, 490);
        assert_eq!(saved.change_cents, 0);
    }
    // Wiederholte Neustarts dürfen nicht erneut buchen.
    for _ in 0..3 {
        let store = Store::open(&db.path).unwrap();
        let reservation = parse_reservation_request(&reservation_json).unwrap();
        let status = store.status(&reservation).unwrap().unwrap();
        assert_eq!(status.total_cents, 490);
        let again = store.save_demo_sale(reservation).unwrap();
        assert_eq!(again.sale_id, status.sale_id);
        let sales = store.list_sales().unwrap();
        assert_eq!(sales.len(), 1);
        assert_eq!(sales[0].payments.len(), 1);
        assert_eq!(sales[0].payments[0].method, PaymentMethod::Card);
        assert_eq!(sales[0].payments[0].amount_cents, 490);
        assert!(store.get_parked_order("park-bosna").unwrap().is_none());
    }

    // Dieselbe Reservierung ohne Parkreferenz bleibt vor der Buchung gesperrt.
    let mut damaged = stored_value(&order);
    damaged.as_object_mut().unwrap().remove("parkedOrderId");
    assert!(parse_reservation_request(&damaged.to_string()).is_err());
}

/// Auch der interne AUTOINCREMENT-Stand muss beim Symbol-Upgrade gleich bleiben.
fn non_catalog_dump(db: &TempDb) -> Vec<String> {
    let conn = Connection::open(&db.path).unwrap();
    let tables: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND name NOT LIKE 'catalog_%' AND name <> 'ledger_generation' \
             ORDER BY name",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(tables.iter().any(|t| t == "fiscal_receipts"));
    table_contents(&conn, tables)
}

fn table_contents(conn: &Connection, tables: Vec<String>) -> Vec<String> {
    let mut dump = Vec::new();
    for table in tables {
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{table}\"")).unwrap();
        let columns = stmt.column_count();
        let mut rows: Vec<String> = stmt
            .query_map([], |row| {
                (0..columns)
                    .map(|i| row.get::<_, rusqlite::types::Value>(i))
                    .collect::<Result<Vec<_>, _>>()
                    .map(|values| format!("{table}: {values:?}"))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        rows.sort();
        dump.extend(rows);
    }
    dump
}

fn art_of<'a>(catalog: &'a catalog::Catalog, id: &str) -> &'a str {
    &catalog
        .products
        .iter()
        .find(|product| product.product_id == id)
        .unwrap()
        .button_art
}

/// Phase 11: Ein Schema-9-Katalog erhält `button_art = 'auto'`, ohne dass
/// sich Artikel, Reihenfolge, Verkäufe oder Parkbestellungen ändern.
#[test]
fn schema_nine_catalog_migrates_to_automatic_button_art() {
    let db = TempDb::new("button-art-migrate");
    let customized = {
        let store = Store::open(&db.path).unwrap();
        store.save_demo_sale(sample_request("vorher")).unwrap();
        store.park_order(&parked("p", "Tisch 3")).unwrap();
        let mut catalog = store.get_catalog().unwrap();
        catalog.products.swap(0, 3);
        catalog.categories.swap(0, 1);
        let cola = find(&mut catalog, "cola");
        cola.name = "Coca-Cola 0,5 l".into();
        cola.button_color = "blue".into();
        cola.button_label = "Coke".into();
        catalog.products.push(langos());
        store.save_catalog(catalog).unwrap()
    };
    // Zustand einer Programmversion mit Schema 9 nachbilden.
    exec(
        &db,
        "ALTER TABLE catalog_products DROP COLUMN button_art; PRAGMA user_version = 9;",
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM pragma_table_info('catalog_products') WHERE name = 'button_art'"
        ),
        0
    );
    let before = non_catalog_dump(&db);
    let generation_before = generation(&db);

    let store = Store::open(&db.path).unwrap();
    assert_eq!(count(&db, "PRAGMA user_version"), SCHEMA_VERSION);

    let migrated = store.get_catalog().unwrap();
    // Gleiche Daten, Reihenfolge und Revision; jedes Symbol auf Automatik.
    assert_eq!(migrated, customized);
    assert!(migrated.products.iter().all(|p| p.button_art == "auto"));
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM catalog_products WHERE button_art <> 'auto'"
        ),
        0
    );
    assert_eq!(non_catalog_dump(&db), before);
    assert_eq!(generation(&db), generation_before);
    assert_eq!(
        store.get_parked_order("p").unwrap().unwrap(),
        parked("p", "Tisch 3")
    );
    // Erneutes Öffnen migriert nicht doppelt.
    drop(store);
    assert_eq!(
        Store::open(&db.path).unwrap().get_catalog().unwrap(),
        customized
    );
}

/// Phase 11: Manuelle Symbole bleiben nach Umbenennen und vollständigem
/// Neustart erhalten, „Automatisch“ setzt dauerhaft zurück, unbekannte
/// Schlüssel werden abgelehnt und Verkaufs-, Park- sowie Fiskaldaten bleiben
/// unberührt.
#[test]
fn manual_button_art_survives_rename_and_restart_and_resets_to_auto() {
    let db = TempDb::new("button-art");
    {
        let store = Store::open(&db.path).unwrap();
        store.save_demo_sale(sample_request("verkauf")).unwrap();
        store.park_order(&parked("p", "Otto")).unwrap();
        let catalog = store.get_catalog().unwrap();
        assert!(catalog.products.iter().all(|p| p.button_art == "auto"));
    }
    let history = non_catalog_dump(&db);

    // Manuelle Wahl für einen bestehenden und einen neuen Artikel.
    {
        let store = Store::open(&db.path).unwrap();
        let mut catalog = store.get_catalog().unwrap();
        find(&mut catalog, "cola").button_art = "almdudler".into();
        let mut product = langos();
        product.button_art = "kornspitz".into();
        catalog.products.push(product);
        let saved = store.save_catalog(catalog).unwrap();
        assert_eq!(art_of(&saved, "cola"), "almdudler");
        assert_eq!(art_of(&saved, "langos"), "kornspitz");
        assert_eq!(art_of(&saved, "bosna"), "auto");
    }
    // Umbenennen nach dem Neustart; das Symbol bleibt unverändert.
    {
        let store = Store::open(&db.path).unwrap();
        let mut catalog = store.get_catalog().unwrap();
        assert_eq!(art_of(&catalog, "cola"), "almdudler");
        find(&mut catalog, "cola").name = "Hauslimonade".into();
        find(&mut catalog, "langos").name = "Brotfladen".into();
        let saved = store.save_catalog(catalog).unwrap();
        assert_eq!(art_of(&saved, "cola"), "almdudler");
    }
    let renamed = {
        let store = Store::open(&db.path).unwrap();
        let catalog = store.get_catalog().unwrap();
        assert_eq!(find(&mut catalog.clone(), "cola").name, "Hauslimonade");
        assert_eq!(art_of(&catalog, "cola"), "almdudler");
        assert_eq!(art_of(&catalog, "langos"), "kornspitz");
        catalog
    };

    // Unbekannte Schlüssel ändern nichts, auch nicht am Datenstand.
    {
        let store = Store::open(&db.path).unwrap();
        let generation_before = generation(&db);
        for bad in ["pizza", "monogram", "Cola", "", " kaffee"] {
            let mut catalog = store.get_catalog().unwrap();
            find(&mut catalog, "cola").button_art = bad.into();
            let error = store.save_catalog(catalog).unwrap_err();
            assert!(error.contains("Tastensymbol"), "{bad}: {error}");
        }
        assert_eq!(generation(&db), generation_before);
        assert_eq!(store.get_catalog().unwrap(), renamed);
    }
    // Auch die Datenbank selbst lässt keinen unbekannten Schlüssel zu.
    assert!(Connection::open(&db.path)
        .unwrap()
        .execute_batch("UPDATE catalog_products SET button_art = 'pizza' WHERE product_id = 'cola'")
        .is_err());

    // „Automatisch“ dauerhaft wiederherstellen.
    {
        let store = Store::open(&db.path).unwrap();
        let mut catalog = store.get_catalog().unwrap();
        find(&mut catalog, "cola").button_art = "auto".into();
        store.save_catalog(catalog).unwrap();
    }
    for _ in 0..2 {
        let store = Store::open(&db.path).unwrap();
        let catalog = store.get_catalog().unwrap();
        assert_eq!(art_of(&catalog, "cola"), "auto");
        assert_eq!(art_of(&catalog, "langos"), "kornspitz");
    }
    assert_eq!(non_catalog_dump(&db), history);
}

/// Eine Datenbank mit Schema 10, aber ohne Symbolspalte, stammt nicht von
/// dieser Version und wird nicht beschrieben.
#[test]
fn schema_ten_without_button_art_is_rejected_unchanged() {
    let db = TempDb::new("button-art-missing");
    {
        Store::open(&db.path).unwrap();
    }
    exec(&db, "ALTER TABLE catalog_products DROP COLUMN button_art;");
    let before = fs::read(&db.path).unwrap();
    assert_eq!(Store::open(&db.path).err().unwrap(), NEWER_SCHEMA);
    assert_eq!(fs::read(&db.path).unwrap(), before);
}

/// Vollständiger Inhalt aller Tabellen samt Schema, Sortiment, Generation
/// und internem AUTOINCREMENT-Stand, ohne Migration nur lesend geöffnet.
fn untouched_dump(path: &Path) -> (i64, Vec<String>) {
    let conn =
        Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    let mut dump: Vec<String> = conn
        .prepare("SELECT type || ' ' || name || ': ' || IFNULL(sql, '') FROM sqlite_master")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    dump.extend(table_contents(&conn, tables));
    dump.sort();
    (version, dump)
}

/// RKSV-Testkasse mit Startbeleg, zwei signierten Barverkäufen, einer
/// Parkbestellung und einem angepassten Sortiment auf Schema 9 zurücksetzen.
fn schema_nine_register(dir: &Path) -> catalog::Catalog {
    use crate::backup::fiscal_tests::{commission, sell};
    let reg = crate::checkout::Register::default();
    commission(&reg, dir);
    sell(&reg, dir, "v1", None);
    sell(&reg, dir, "v2", Some("v1"));
    reg.park_order(dir, parked("p", "Tisch 9")).unwrap();
    let mut catalog = reg.get_catalog(dir).unwrap();
    catalog.products.swap(0, 2);
    let cola = find(&mut catalog, "cola");
    cola.name = "Hauslimo".into();
    cola.button_color = "green".into();
    catalog.products.push(langos());
    let saved = reg.save_catalog(dir, catalog).unwrap();
    drop(reg);
    test_card(false);

    let ledger = dir.join("demo.sqlite3");
    let conn = Connection::open(&ledger).unwrap();
    conn.execute_batch(
        "ALTER TABLE catalog_products DROP COLUMN button_art; PRAGMA user_version = 9;",
    )
    .unwrap();
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    drop(conn);
    let conn = Connection::open(&ledger).unwrap();
    assert!(!table_has_column(&conn, "catalog_products", "button_art").unwrap());
    for (table, at_least) in [
        ("sales", 2),
        ("journal_entries", 3),
        ("fiscal_receipts", 3),
        ("fiscal_events", 1),
        ("parked_orders", 1),
    ] {
        let rows: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert!(rows >= at_least, "{table}: {rows}");
    }
    saved
}

const MIGRATION_INTERRUPTED: i32 = 73;

/// Ausschließlich im isolierten Testprozess. Ein Prozessende ohne Destruktoren
/// verhindert, dass die Transaktion vor dem Neustart sauber zurückgerollt wird.
pub(super) fn migration_step(point: &str, conn: &Connection) -> Result<(), String> {
    let Ok(fault) = std::env::var("IMBUSS_MIGRATION_FAULT") else {
        return Ok(());
    };
    if point != fault && !(point == "vor-abschluss" && fault == "speicher-voll") {
        return Ok(());
    }
    assert!(!conn.is_autocommit());
    assert!(table_has_column(conn, "catalog_products", "button_art").unwrap());
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        version,
        if point == "vor-abschluss" {
            SCHEMA_VERSION
        } else {
            9
        }
    );
    if fault != "speicher-voll" {
        conn.cache_flush().unwrap();
        std::process::exit(MIGRATION_INTERRUPTED);
    }

    // Keine weitere SQLite-Seite zulassen. Der Schreibversuch in derselben
    // Transaktion muss mit SQLITE_FULL scheitern.
    let pages: i64 = conn
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    conn.pragma_update(None, "max_page_count", pages).unwrap();
    let error = conn
        .execute_batch(
            "CREATE TABLE ballast (data BLOB);
         INSERT INTO ballast VALUES (zeroblob(1048576));",
        )
        .unwrap_err();
    assert_eq!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DiskFull)
    );
    Err("SQLITE_FULL".into())
}

/// Befund f-mxw0d1ghc3nw: Abbruch nach ALTER TABLE und vor COMMIT sowie
/// SQLite-Speicherfehler hinterlassen den vollständigen Schema-9-Stand.
#[test]
fn interrupted_migration_from_schema_nine_keeps_previous_state() {
    const TEST: &str = "store::tests::interrupted_migration_from_schema_nine_keeps_previous_state";
    if let Some(path) = std::env::var_os("IMBUSS_MIGRATION_DB") {
        let error = Store::open(Path::new(&path))
            .err()
            .expect("Fehlerinjektion fehlt");
        assert_eq!(error, "SQLITE_FULL");
        return;
    }
    let base = std::env::temp_dir().join(format!(
        "imbuss-migration-9-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&base);
    let customized = schema_nine_register(&base);
    let source = base.join("demo.sqlite3");
    let (version, original) = untouched_dump(&source);
    assert_eq!(version, 9);

    for (label, code) in [
        ("symbolspalte-angelegt", MIGRATION_INTERRUPTED),
        ("vor-abschluss", MIGRATION_INTERRUPTED),
        ("speicher-voll", 0),
    ] {
        let db = TempDb::new(label);
        fs::copy(&source, &db.path).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([TEST, "--exact", "--test-threads=1", "--nocapture"])
            .env("IMBUSS_MIGRATION_DB", &db.path)
            .env("IMBUSS_MIGRATION_FAULT", label)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{label}: {output:?}");

        // Kontrolle ohne Migration: Schema 9, keine Symbolspalte, alles gleich.
        let (version, after) = untouched_dump(&db.path);
        assert_eq!(version, 9, "{label}");
        assert_eq!(after, original, "{label}");
        let conn = Connection::open(&db.path).unwrap();
        assert!(
            !table_has_column(&conn, "catalog_products", "button_art").unwrap(),
            "{label}"
        );
        drop(conn);

        // Normaler Neustart migriert sauber.
        let generation_before = generation(&db);
        let sequences = count(&db, "SELECT SUM(seq) FROM sqlite_sequence");
        let before = non_catalog_dump(&db);
        let store = Store::open(&db.path).unwrap();
        assert_eq!(count(&db, "PRAGMA user_version"), SCHEMA_VERSION, "{label}");
        let migrated = store.get_catalog().unwrap();
        assert_eq!(migrated, customized, "{label}");
        assert!(migrated.products.iter().all(|p| p.button_art == "auto"));
        assert_eq!(art_of(&migrated, "langos"), "auto");
        assert_eq!(generation(&db), generation_before, "{label}");
        assert_eq!(
            count(&db, "SELECT SUM(seq) FROM sqlite_sequence"),
            sequences,
            "{label}"
        );
        assert_eq!(non_catalog_dump(&db), before, "{label}");
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'ballast'"
            ),
            0
        );
        drop(store);
        assert_eq!(
            Store::open(&db.path).unwrap().get_catalog().unwrap(),
            customized
        );
    }
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn schema_ten_settings_migration_and_replay() {
    let db = TempDb::new("einstellungen");
    drop(Store::open(&db.path).unwrap());
    exec(
        &db,
        "DROP TABLE settings_requests; DROP TABLE settings; PRAGMA user_version=10;",
    );
    let before = generation(&db);
    let store = Store::open(&db.path).unwrap();
    assert_eq!(generation(&db), before);
    assert_eq!(store.get_settings().unwrap(), Settings::default());
    let custom = serde_json::from_str(r#"{"keyboard":"always"}"#).unwrap();
    store.save_settings("a", &custom).unwrap();
    store.save_settings("b", &Settings::default()).unwrap();
    drop(store);
    let store = Store::open(&db.path).unwrap();
    assert!(store.settings_saved("a", &custom).unwrap());
    store.save_settings("a", &custom).unwrap();
    assert_eq!(store.get_settings().unwrap(), Settings::default());
    assert!(store.save_settings("a", &Settings::default()).is_err());
    assert_eq!(generation(&db), before + 2);
}

#[test]
fn schema_ten_employees_migration_preserves_generation() {
    let db = TempDb::new("personal");
    drop(Store::open(&db.path).unwrap());
    exec(&db,"ALTER TABLE sales DROP COLUMN employee_id; ALTER TABLE sales DROP COLUMN employee_name;
        ALTER TABLE cash_movements DROP COLUMN employee_id; ALTER TABLE cash_movements DROP COLUMN employee_name;
        ALTER TABLE shifts DROP COLUMN opened_by_id; ALTER TABLE shifts DROP COLUMN opened_by_name;
        ALTER TABLE shifts DROP COLUMN closed_by_id; ALTER TABLE shifts DROP COLUMN closed_by_name;
        DROP TABLE employees; DROP TABLE employee_requests; DROP TABLE settings; DROP TABLE settings_requests;
        PRAGMA user_version=10;");
    let before = generation(&db);
    let store = Store::open(&db.path).unwrap();
    assert!(store.employees().unwrap().is_empty());
    assert_eq!(generation(&db), before);
    assert_eq!(count(&db, "PRAGMA user_version"), SCHEMA_VERSION);
}

#[test]
fn schema_ten_time_entries_append_only_and_sequence() {
    let db = TempDb::new("zeiten");
    drop(Store::open(&db.path).unwrap());
    exec(&db,"DROP TABLE time_entries; DROP TABLE settings; DROP TABLE settings_requests; PRAGMA user_version=10;");
    let store = Store::open(&db.path).unwrap();
    store.save_employee(&serde_json::from_value(serde_json::json!({"requestId":"admin","id":"a","active":true,"role":"leitung","name":"Anna"})).unwrap()).unwrap();
    let record = |id: &str, kind: &str| {
        store.record_time(
            &serde_json::from_value(
                serde_json::json!({"requestId":id,"recordedById":"a","employeeId":"a","kind":kind}),
            )
            .unwrap(),
        )
    };
    assert!(record("p", "break_start").is_err());
    record("a1", "in").unwrap();
    record("a1", "in").unwrap();
    assert!(record("double", "in").is_err());
    record("p", "break_start").unwrap();
    assert!(record("a2", "out").is_err());
    record("pe", "break_end").unwrap();
    record("a2", "out").unwrap();
    let correction = |note: &str| {
        store.record_time(&serde_json::from_value(serde_json::json!({"requestId":"fix","employeeId":"a","recordedById":"a","kind":"in","replacesId":1,"at":"2025-03-29T22:00:00.000Z","note":note})).unwrap())
    };
    assert!(correction("").is_err());
    correction("Nachtrag").unwrap();
    assert_eq!(store.time_entries("a").unwrap().len(), 4);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM time_entries"), 5);
    let conn = Connection::open(&db.path).unwrap();
    assert!(conn
        .execute("UPDATE time_entries SET note='x'", [])
        .is_err());
    assert!(conn.execute("DELETE FROM time_entries", []).is_err());
}

#[test]
fn schema_ten_offers_preserve_parked_prices_and_reject_partial_bundles() {
    let db = TempDb::new("aktionen");
    drop(Store::open(&db.path).unwrap());
    exec(&db,"DROP TABLE catalog_bundle_items; DROP TABLE catalog_bundles;
 ALTER TABLE catalog_products DROP COLUMN open_price;
 ALTER TABLE sale_lines DROP COLUMN open_price;
 ALTER TABLE sale_lines DROP COLUMN bundle_id; ALTER TABLE sale_lines DROP COLUMN bundle_instance; ALTER TABLE sale_lines DROP COLUMN bundle_name;
 ALTER TABLE parked_order_lines DROP COLUMN bundle_id; ALTER TABLE parked_order_lines DROP COLUMN bundle_instance; ALTER TABLE parked_order_lines DROP COLUMN bundle_name;
 DROP TABLE settings; DROP TABLE settings_requests; PRAGMA user_version=10;");
    let store = Store::open(&db.path).unwrap();
    let mut cat = store.get_catalog().unwrap();
    let product = find(&mut cat, "bosna");
    product.open_price = true;
    product.extras.clear();
    let mut free = product_line("bosna", "free", 1);
    free.name = "Sonderwunsch".into();
    free.unit_price_cents = 313;
    let mut order = parked("combo", "Menü");
    order.note.clear();
    order.discount_cents = 0;
    let mut items = vec![];
    for l in &mut order.lines {
        l.bundle_id = Some("aktion".into());
        l.bundle_instance = Some("eins".into());
        l.bundle_name = Some("Menü".into());
        l.quantity = 1;
        l.unit_price_cents = 200;
        l.extras.clear();
        items.push(catalog::BundleItem {
            product_id: l.product_id.clone(),
            name: l.name.clone(),
            price_cents: l.unit_price_cents,
            vat_rate: l.vat_rate,
        });
    }
    cat.bundles.push(catalog::Bundle {
        id: "aktion".into(),
        name: "Menü".into(),
        button_label: "".into(),
        category_id: cat.categories[0].id.clone(),
        button_color: "auto".into(),
        button_art: "auto".into(),
        visible: true,
        archived: false,
        price_cents: 400,
        items,
    });
    let mut cat = store.save_catalog(cat).unwrap();
    assert_eq!(cat, store.get_catalog().unwrap());
    store
        .save_demo_sale(payable_request("free", vec![free.clone()]))
        .unwrap();
    free.vat_rate = 200;
    assert!(store
        .save_demo_sale(payable_request("fake", vec![free]))
        .is_err());
    store.park_order(&order).unwrap();
    assert_eq!(
        store.get_parked_order("combo").unwrap().unwrap().lines,
        order.lines
    );
    let mut partial = order.lines.clone();
    partial.pop();
    assert!(store
        .save_demo_sale(payable_request("partial", partial))
        .is_err());
    cat.bundles[0].archived = true;
    store.save_catalog(cat).unwrap();
    let mut sale = payable_request("sale", order.lines);
    assert!(store.save_demo_sale(sale.clone()).is_err());
    sale.parked_order_id = Some("combo".into());
    store.save_demo_sale(sale.clone()).unwrap();
    let mut changed = sale.clone();
    changed.lines[0].bundle_instance = Some("zwei".into());
    assert!(store.status(&changed).is_err());
    let report = store
        .daily_report("2000-01-01T00:00:00Z", "2099-01-01T00:00:00Z")
        .unwrap();
    assert_eq!(report.bundles[0].quantity, 1);
    assert_eq!(report.bundles[0].gross_cents, 400);
    assert_eq!(report.open_prices[0].gross_cents, 313);
}
