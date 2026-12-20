//! Übernahme offener Zahlungen aus dem Phase-2-Bestand (Stand fb0d360):
//! echte Phase-2-Verkaufsdatei (Schema 0001 + 0002, `user_version = 2`) und
//! Journal mit genau einer `checkout`-Zeile im damaligen JSON-Format. Nach dem
//! Upgrade entsteht genau ein Verkauf, nur die zugehörige Parkbestellung
//! verschwindet, Beträge und Zahlungen bleiben gleich und keine Karte wird
//! erneut verlangt, auch nach Abbrüchen und mehreren Neustarts.
use super::recovery_test::crash_at;
use super::*;
use crate::store::SaleLine;
use serde_json::{json, Value};

const LEDGER: &str = "demo.sqlite3";
const JOURNAL: &str = "checkout.sqlite3";

/// Bereits in Phase 2 gebuchter Barverkauf (Ayran 20 %, 5 € gegeben).
const PHASE_TWO_SALE: &str = "
INSERT INTO sales (id, request_id, created_at, is_demo_bar_sale, total_cents, note,
    discount_cents, change_cents, parked_order_id)
VALUES (1, 'p2-vorher', '2026-12-18T10:00:00.000Z', 1, 250, '', 0, 250, NULL);
INSERT INTO sale_lines (sale_id, line_index, line_id, product_id, name, unit_price_cents,
    quantity, extras_json, note, vat_rate, line_total_cents, discount_cents, discounted_gross_cents)
VALUES (1, 0, 'a1', 'ayran', 'Ayran', 250, 1, '[]', '', 20, 250, 0, 250);
INSERT INTO payments (sale_id, payment_index, method, amount_cents, tendered_cents, confirmed, change_cents)
VALUES (1, 0, 'cash', 250, 500, 1, 250);
INSERT INTO sale_vat (sale_id, vat_rate, gross_cents, net_cents, vat_cents) VALUES (1, 20, 250, 208, 42);
";

/// Eine fremde Parkbestellung, die nie entfernt werden darf.
const OTHER_PARKED: &str = "
INSERT INTO parked_orders VALUES ('p2-andere', 'Tisch 9', '', 0,
    '2026-12-18T10:05:00.000Z', '2026-12-18T10:05:00.000Z');
INSERT INTO parked_order_lines VALUES ('p2-andere', 0, 'x1', 'bosna', 'Bosna', 490, 1, '[]', '', 10);
";

struct Line {
    id: &'static str,
    product: &'static str,
    name: &'static str,
    price: i64,
    quantity: i64,
    butter: bool,
    /// Steuersatz in Prozent wie in Phase 2 gespeichert.
    old_rate: i64,
    /// Erwarteter Satz in Promille nach dem Upgrade.
    new_rate: i64,
}

struct Pay {
    card: bool,
    amount: i64,
    tendered: i64,
}

struct Case {
    name: &'static str,
    lines: Vec<Line>,
    payments: Vec<Pay>,
    parked: Option<&'static str>,
    total: i64,
    change: i64,
}

fn ayran(id: &'static str, quantity: i64) -> Line {
    Line {
        id,
        product: "ayran",
        name: "Ayran",
        price: 250,
        quantity,
        butter: false,
        old_rate: 20,
        new_rate: 100,
    }
}

fn kornspitz(id: &'static str, quantity: i64, butter: bool) -> Line {
    Line {
        id,
        product: "kornspitz",
        name: "Kornspitz",
        price: 220,
        quantity,
        butter,
        old_rate: 10,
        new_rate: if butter { 100 } else { 49 },
    }
}

fn bosna_line(id: &'static str) -> Line {
    Line {
        id,
        product: "bosna",
        name: "Bosna",
        price: 490,
        quantity: 1,
        butter: false,
        old_rate: 10,
        new_rate: 100,
    }
}

fn cash(amount: i64, tendered: i64) -> Pay {
    Pay {
        card: false,
        amount,
        tendered,
    }
}

fn card(amount: i64) -> Pay {
    Pay {
        card: true,
        amount,
        tendered: amount,
    }
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "ayran-bar",
            lines: vec![ayran("l1", 2)],
            payments: vec![cash(500, 1000)],
            parked: None,
            total: 500,
            change: 500,
        },
        Case {
            name: "ayran-kornspitz-karte-geparkt",
            lines: vec![ayran("l1", 1), kornspitz("l2", 1, false)],
            payments: vec![card(470)],
            parked: Some("p2-tisch"),
            total: 470,
            change: 0,
        },
        Case {
            name: "kornspitz-butter-bar-geparkt",
            lines: vec![kornspitz("l1", 2, true)],
            payments: vec![cash(540, 600)],
            parked: Some("p2-butter"),
            total: 540,
            change: 60,
        },
        Case {
            name: "kornspitz-karte",
            lines: vec![kornspitz("l1", 1, true), kornspitz("l2", 1, false)],
            payments: vec![card(490)],
            parked: None,
            total: 490,
            change: 0,
        },
        Case {
            name: "ayran-kornspitz-geteilt-geparkt",
            lines: vec![ayran("l1", 1), kornspitz("l2", 1, true)],
            payments: vec![card(300), cash(220, 250)],
            parked: Some("p2-geteilt"),
            total: 520,
            change: 30,
        },
        Case {
            name: "bosna-karte-geparkt",
            lines: vec![bosna_line("l1")],
            payments: vec![card(490)],
            parked: Some("p2-bosna"),
            total: 490,
            change: 0,
        },
    ]
}

fn butter() -> Value {
    json!([{ "id": "butter", "name": "Butter", "priceCents": 50 }])
}

/// Journalanfrage genau in der Serialisierung von fb0d360.
fn phase_two_json(case: &Case, request_id: &str) -> String {
    let lines: Vec<Value> = case
        .lines
        .iter()
        .map(|l| {
            json!({
                "productId": l.product,
                "name": l.name,
                "unitPriceCents": l.price,
                "quantity": l.quantity,
                "lineId": l.id,
                "extras": if l.butter { butter() } else { json!([]) },
                "note": "",
                "vatRate": l.old_rate,
            })
        })
        .collect();
    let payments: Vec<Value> = case
        .payments
        .iter()
        .map(|p| {
            json!({
                "method": if p.card { "card" } else { "cash" },
                "amountCents": p.amount,
                "tenderedCents": p.tendered,
                "confirmed": true,
            })
        })
        .collect();
    json!({
        "requestId": request_id,
        "lines": lines,
        "note": "",
        "discountCents": 0,
        "payments": payments,
        "parkedOrderId": case.parked,
    })
    .to_string()
}

/// Legt einen Phase-2-Bestand mit offener Zahlung `case` an.
fn phase_two(dir: &Path, case: &Case, prior_sale: bool) -> String {
    fs::create_dir_all(dir).unwrap();
    let mut ledger = format!(
        "{}{}{}",
        include_str!("../../../migrations/0001_init.sql"),
        include_str!("../../../migrations/0002_orders_payments.sql"),
        OTHER_PARKED
    );
    if prior_sale {
        ledger += PHASE_TWO_SALE;
    }
    if let Some(parked) = case.parked {
        ledger += &format!(
            "INSERT INTO parked_orders VALUES ('{parked}', 'Theke', '', 0, \
             '2026-12-18T11:00:00.000Z', '2026-12-18T11:00:00.000Z');"
        );
        for (index, l) in case.lines.iter().enumerate() {
            let extras = if l.butter {
                butter().to_string()
            } else {
                "[]".into()
            };
            ledger += &format!(
                "INSERT INTO parked_order_lines VALUES ('{parked}', {index}, '{}', '{}', '{}', {}, {}, '{extras}', '', {});",
                l.id, l.product, l.name, l.price, l.quantity, l.old_rate
            );
        }
    }
    ledger += "PRAGMA user_version = 2;";
    sql(&dir.join(LEDGER), &ledger);
    let request = phase_two_json(case, "p2-offen");
    let journal = Connection::open(dir.join(JOURNAL)).unwrap();
    journal
        .execute_batch(
            "PRAGMA synchronous=EXTRA;
             CREATE TABLE IF NOT EXISTS checkout (
                 slot INTEGER PRIMARY KEY CHECK(slot=1), request TEXT NOT NULL
             );",
        )
        .unwrap();
    journal
        .execute(
            "INSERT INTO checkout(slot, request) VALUES(1, ?1)",
            [&request],
        )
        .unwrap();
    request
}

fn sales(dir: &Path) -> i64 {
    count(&dir.join(LEDGER), "SELECT COUNT(*) FROM sales")
}

fn parked(dir: &Path, id: &str) -> i64 {
    Connection::open(dir.join(LEDGER))
        .unwrap()
        .query_row(
            "SELECT (SELECT COUNT(*) FROM parked_orders WHERE id=?1) \
                  + (SELECT COUNT(*) FROM parked_order_lines WHERE parked_id=?1)",
            [id],
            |r| r.get(0),
        )
        .unwrap()
}

/// Alle gespeicherten Werte des Phase-2-Verkaufs als vergleichbarer Text.
fn prior_sale(dir: &Path) -> String {
    Connection::open(dir.join(LEDGER))
        .unwrap()
        .query_row(
            "SELECT (SELECT group_concat(request_id||'|'||created_at||'|'||total_cents||'|'||change_cents||'|'||ifnull(parked_order_id,'-')) FROM sales WHERE id=1) \
             || '#' || (SELECT group_concat(product_id||'|'||unit_price_cents||'|'||quantity||'|'||vat_permille||'|'||line_total_cents) FROM sale_lines WHERE sale_id=1) \
             || '#' || (SELECT group_concat(method||'|'||amount_cents||'|'||tendered_cents||'|'||confirmed||'|'||change_cents) FROM payments WHERE sale_id=1) \
             || '#' || (SELECT group_concat(vat_permille||'|'||gross_cents||'|'||net_cents||'|'||vat_cents) FROM sale_vat WHERE sale_id=1)",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

const PRIOR: &str =
    "p2-vorher|2026-12-18T10:00:00.000Z|250|250|-#ayran|250|1|200|250#cash|250|500|1|250#200|250|208|42";

/// Gebuchte Zahlungsanteile des offenen Vorgangs.
fn booked_payments(dir: &Path) -> Vec<(String, i64, i64, bool)> {
    let conn = Connection::open(dir.join(LEDGER)).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT p.method, p.amount_cents, p.tendered_cents, p.confirmed FROM payments p \
             JOIN sales s ON s.id=p.sale_id WHERE s.request_id='p2-offen' ORDER BY p.payment_index",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    rows
}

fn expected_payments(case: &Case) -> Vec<(String, i64, i64, bool)> {
    case.payments
        .iter()
        .map(|p| {
            let method = if p.card { "card" } else { "cash" };
            (method.to_string(), p.amount, p.tendered, true)
        })
        .collect()
}

/// Der wiederaufgenommene Vorgang entspricht unverändert der Altanfrage;
/// nur die Steuersätze folgen der Migration 0004.
fn assert_open_request(case: &Case, request: &SaleRequest, context: &str) {
    assert_eq!(request.request_id, "p2-offen", "{context}");
    assert_eq!(request.parked_order_id.as_deref(), case.parked, "{context}");
    assert_eq!(request.discount_cents, 0, "{context}");
    let lines: Vec<(&str, &str, i64, i64, usize, i64)> = request
        .lines
        .iter()
        .map(|l: &SaleLine| {
            (
                l.line_id.as_str(),
                l.product_id.as_str(),
                l.unit_price_cents,
                l.quantity,
                l.extras.len(),
                l.vat_rate,
            )
        })
        .collect();
    let expected: Vec<_> = case
        .lines
        .iter()
        .map(|l| {
            (
                l.id,
                l.product,
                l.price,
                l.quantity,
                usize::from(l.butter),
                l.new_rate,
            )
        })
        .collect();
    assert_eq!(lines, expected, "{context}");
    let payments: Vec<_> = request
        .payments
        .iter()
        .map(|p| {
            let method = if p.method == PaymentMethod::Card {
                "card"
            } else {
                "cash"
            };
            assert_eq!(p.tip_cents, 0, "{context}");
            (
                method.to_string(),
                p.amount_cents,
                p.tendered_cents,
                p.confirmed,
            )
        })
        .collect();
    assert_eq!(payments, expected_payments(case), "{context}");
}

/// Prüft den abgeschlossenen Zustand: genau ein neuer Verkauf mit
/// unveränderten Beträgen, nur die eigene Parkbestellung ist entfernt.
fn assert_completed(dir: &Path, case: &Case, prior: bool, context: &str) {
    let base = i64::from(prior);
    assert_eq!(sales(dir), base + 1, "{context}");
    assert_eq!(
        count(
            &dir.join(LEDGER),
            "SELECT COUNT(*) FROM sales WHERE request_id='p2-offen' AND is_reversal=0"
        ),
        1,
        "{context}"
    );
    let (total, change, parked_ref): (i64, i64, Option<String>) = Connection::open(
        dir.join(LEDGER),
    )
    .unwrap()
    .query_row(
        "SELECT total_cents, change_cents, parked_order_id FROM sales WHERE request_id='p2-offen'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .unwrap();
    assert_eq!(
        (total, change, parked_ref.as_deref()),
        (case.total, case.change, case.parked),
        "{context}"
    );
    assert_eq!(booked_payments(dir), expected_payments(case), "{context}");
    if let Some(id) = case.parked {
        assert_eq!(parked(dir, id), 0, "{context}");
    }
    assert_eq!(parked(dir, "p2-andere"), 2, "{context}");
    if prior {
        assert_eq!(prior_sale(dir), PRIOR, "{context}");
    }
    let (known, pending, ledger) = generations(dir);
    assert!(pending.is_none() && known == ledger, "{context}");
}

#[test]
fn open_phase_two_payments_complete_once_after_upgrade() {
    let base = Directory::new();
    for case in cases() {
        for prior in [true, false] {
            let context = format!("{} vorher={prior}", case.name);
            let dir = base.0.join(context.replace([' ', '='], "-"));
            let original = phase_two(&dir, &case, prior);
            let mut open = None;
            // Mehrere Neustarts vor dem Abschluss ändern nichts.
            for restart in 0..3 {
                let register = Register::default();
                let current = register
                    .recover(&dir)
                    .unwrap_or_else(|e| panic!("{context} Start {restart}: {e}"))
                    .unwrap();
                assert!(!current.reserved && !current.card_confirmed, "{context}");
                assert_eq!(current.result, None, "{context}");
                assert_open_request(&case, &current.request, &context);
                assert_eq!(sales(&dir), i64::from(prior), "{context}");
                if let Some(id) = case.parked {
                    assert!(parked(&dir, id) > 0, "{context}");
                }
                // Bis zur Buchung bleibt die Altanfrage im Journal unverändert.
                let stored: String = Connection::open(dir.join(JOURNAL))
                    .unwrap()
                    .query_row("SELECT request FROM checkout", [], |r| r.get(0))
                    .unwrap();
                assert_eq!(stored, original, "{context}");
                open = Some(current.request);
            }
            let request = open.unwrap();
            let register = Register::default();
            register.recover(&dir).unwrap();
            // Kein neuer Kartenvorgang: weder Reservierung noch Bestätigung.
            let result = register.save(request.clone(), None).unwrap();
            assert_eq!(
                (result.total_cents, result.change_cents),
                (case.total, case.change),
                "{context}"
            );
            assert_completed(&dir, &case, prior, &context);
            // Identische Wiederholung: gleiches Ergebnis, keine neue Zahlung.
            assert_eq!(register.save(request.clone(), None).unwrap(), result);
            assert_completed(&dir, &case, prior, &context);
            drop(register);
            for _ in 0..2 {
                let register = Register::default();
                let current = register.recover(&dir).unwrap().unwrap();
                assert_eq!(current.request, request, "{context}");
                assert_eq!(current.result.as_ref(), Some(&result), "{context}");
                assert_eq!(register.save(request.clone(), None).unwrap(), result);
                assert_completed(&dir, &case, prior, &context);
            }
            // Der Betrieb geht mit dem nächsten Verkauf normal weiter.
            let register = Register::default();
            register.recover(&dir).unwrap();
            reserve_cash(&register, &dir, "danach", Some("p2-offen".into()));
            register.save(bosna("danach"), None).unwrap();
            assert_eq!(sales(&dir), i64::from(prior) + 2, "{context}");
            assert_eq!(parked(&dir, "p2-andere"), 2, "{context}");
        }
    }
}

/// Eine bereits in Phase 2 gebuchte Journalanfrage bleibt mit ihren
/// damaligen Steuersätzen bestehen; nichts wird erneut gebucht.
#[test]
fn booked_phase_two_journal_stays_unchanged() {
    let dir = Directory::new();
    let case = Case {
        name: "gebucht",
        lines: vec![ayran("a1", 1)],
        payments: vec![cash(250, 500)],
        parked: None,
        total: 250,
        change: 250,
    };
    phase_two(&dir.0, &case, true);
    let booked = phase_two_json(&case, "p2-vorher");
    sql(
        &dir.0.join(JOURNAL),
        &format!("UPDATE checkout SET request='{booked}'"),
    );
    for _ in 0..2 {
        let register = Register::default();
        let current = register.recover(&dir.0).unwrap().unwrap();
        assert_eq!(current.request.lines[0].vat_rate, 200);
        let result = current.result.unwrap();
        assert_eq!((result.sale_id, result.total_cents), (1, 250));
        assert_eq!(sales(&dir.0), 1);
        assert_eq!(prior_sale(&dir.0), PRIOR);
    }
}

/// Abbruch an jeder Grenze von Migration, Paarbildung und Buchung, danach
/// mehrere Neustarts: genau ein Verkauf, keine erneute Kartenbestätigung.
#[test]
fn interrupted_upgrade_resumes_exactly_once_across_restarts() {
    let base = Directory::new();
    for case in cases() {
        let mut covered = std::collections::BTreeSet::new();
        for n in 1.. {
            let context = format!("{} Abbruch {n}", case.name);
            let dir = base.0.join(context.replace(' ', "-"));
            phase_two(&dir, &case, true);
            let (point, _) = crash_at(n, || {
                let register = Register::default();
                let open = register.recover(&dir).unwrap().unwrap();
                register.save(open.request, None).unwrap();
            });
            let Some(point) = point else {
                assert_completed(&dir, &case, true, &context);
                break;
            };
            covered.insert(point);
            let context = format!("{context} bei {point}");
            // Neustarts vor dem Abschluss lassen den Stand unverändert.
            for _ in 0..2 {
                let register = Register::default();
                let open = register
                    .recover(&dir)
                    .unwrap_or_else(|e| panic!("{context}: {e}"))
                    .unwrap();
                assert!(!open.reserved, "{context}");
                assert_open_request(&case, &open.request, &context);
                assert!(sales(&dir) <= 2, "{context}");
            }
            let register = Register::default();
            let open = register.recover(&dir).unwrap().unwrap();
            let result = match open.result {
                Some(result) => result,
                None => {
                    assert_eq!(sales(&dir), 1, "{context}");
                    register.save(open.request.clone(), None).unwrap()
                }
            };
            assert_eq!(result.total_cents, case.total, "{context}");
            assert_eq!(register.save(open.request, None).unwrap(), result);
            drop(register);
            let register = Register::default();
            let again = register.recover(&dir).unwrap().unwrap();
            assert_eq!(again.result, Some(result), "{context}");
            assert_completed(&dir, &case, true, &context);
        }
        for point in [
            "verkaufsdatei-migriert",
            "paar-journal",
            "verkauf-vorbereitet",
            "verkauf-gespeichert",
            "verankert",
        ] {
            assert!(covered.contains(point), "{}: {point}", case.name);
        }
    }
}

/// Nicht eindeutig zuordenbare oder beschädigte Phase-2-Anfragen werden
/// nicht übernommen und erzeugen keinen Verkauf.
#[test]
fn ambiguous_or_damaged_phase_two_requests_stay_blocked() {
    let base = Directory::new();
    let parked = || Case {
        name: "geparkt",
        lines: vec![ayran("l1", 1), kornspitz("l2", 1, true)],
        payments: vec![card(520)],
        parked: Some("p2-tisch"),
        total: 520,
        change: 0,
    };
    type Damage = (&'static str, &'static str, &'static str);
    let damages: [Damage; 7] = [
        // Parkbestellung fehlt.
        ("ohne-park", LEDGER, "DELETE FROM parked_order_lines WHERE parked_id='p2-tisch'; DELETE FROM parked_orders WHERE id='p2-tisch';"),
        // Parkbestellung weicht ab.
        ("andere-menge", LEDGER, "UPDATE parked_order_lines SET quantity=2 WHERE parked_id='p2-tisch' AND line_index=0;"),
        // Fremde Parkbestellung referenziert.
        ("fremder-park", JOURNAL, "UPDATE checkout SET request=json_set(request,'$.parkedOrderId','p2-andere');"),
        // Buchungs-ID bereits für einen anderen Verkauf verwendet.
        ("benutzte-id", JOURNAL, "UPDATE checkout SET request=json_set(request,'$.requestId','p2-vorher');"),
        // Kartenzahlung ohne Terminalbestätigung.
        ("unbestaetigt", JOURNAL, "UPDATE checkout SET request=json_set(request,'$.payments[0].confirmed',json('false'));"),
        // Abweichender Preis.
        ("preis", JOURNAL, "UPDATE checkout SET request=json_set(request,'$.lines[0].unitPriceCents',240);"),
        // Fehlende Parkreferenz: kein Phase-2-Format.
        ("ohne-referenz", JOURNAL, "UPDATE checkout SET request=json_remove(request,'$.parkedOrderId');"),
    ];
    for (name, file, statement) in damages {
        let dir = base.0.join(name);
        phase_two(&dir, &parked(), true);
        sql(&dir.join(file), statement);
        for _ in 0..2 {
            let register = Register::default();
            assert_eq!(register.recover(&dir).unwrap_err(), LEGACY, "{name}");
            assert!(register.save(bosna("x"), None).is_err(), "{name}");
        }
        assert_eq!(sales(&dir), 1, "{name}");
        assert_eq!(prior_sale(&dir), PRIOR, "{name}");
        assert!(!dir.join(control::MARKER).exists(), "{name}");
    }

    // Moderne Anfrage (mit tipCents) ohne Buchung bleibt ein fremdes Journal.
    let dir = base.0.join("modern");
    phase_two(&dir, &parked(), true);
    sql(
        &dir.join(JOURNAL),
        "UPDATE checkout SET request=json_set(request,'$.payments[0].tipCents',0);",
    );
    assert_eq!(Register::default().recover(&dir).unwrap_err(), LEGACY);
    assert_eq!(sales(&dir), 1);
}

/// Reservierungen werden strikt gelesen: Eine fehlende Parkreferenz sperrt
/// vor der Buchung, ein ausdrücklich gespeicherter Nullwert bleibt gültig.
#[test]
fn damaged_reservation_is_blocked_before_booking() {
    let dir = Directory::new();
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    ensure_shift(&register, &dir.0);
    register.reserve(&dir.0, card_request("res"), None).unwrap();
    register.confirm_card(&dir.0, "res").unwrap();
    drop(register);
    let journal = dir.0.join(JOURNAL);
    let original: String = Connection::open(&journal)
        .unwrap()
        .query_row("SELECT request FROM reservation", [], |r| r.get(0))
        .unwrap();
    assert!(original.contains("\"parkedOrderId\":null"));
    for statement in [
        "UPDATE reservation SET request=json_remove(request,'$.parkedOrderId');",
        "UPDATE reservation SET request=json_set(request,'$.payments[0].tipCents',json('null'));",
        "UPDATE reservation SET request=json_remove(request,'$.lines[0].vatRate');",
    ] {
        sql(&journal, statement);
        for _ in 0..2 {
            let register = Register::default();
            assert_eq!(
                register.recover(&dir.0).unwrap_err(),
                UNKNOWN,
                "{statement}"
            );
            assert!(register.save(planned(&card_request("res")), None).is_err());
        }
        assert_eq!(sales(&dir.0), 0, "{statement}");
        let restore = Connection::open(&journal).unwrap();
        restore
            .execute("UPDATE reservation SET request=?1", [&original])
            .unwrap();
    }
    let register = Register::default();
    let open = register.recover(&dir.0).unwrap().unwrap();
    assert!(open.reserved && open.card_confirmed);
    assert_eq!(open.request.parked_order_id, None);
    register.save(planned(&card_request("res")), None).unwrap();
    assert_eq!(sales(&dir.0), 1);
}

/// Auch spätere, anpassbare Kassen speicherten noch kein Trinkgeld.
/// Ein individuell konfigurierter Ayran behält seinen gültigen Satz.
#[test]
fn later_checkout_without_tip_preserves_custom_rate() {
    let dir = Directory::new();
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    let mut catalog = register.get_catalog(&dir.0).unwrap();
    let product = catalog
        .products
        .iter_mut()
        .find(|p| p.product_id == "ayran")
        .unwrap();
    product.vat_rate = 200;
    product.vat_rate_with_extras = 200;
    register.save_catalog(&dir.0, catalog).unwrap();
    let json = phase_two_json(&cases()[0], "eigener-ayran");
    let request = parse_journal_request(&json).unwrap();
    let mut reserved = request.clone();
    reserved.payments[0].confirmed = false;
    ensure_shift(&register, &dir.0);
    register.reserve(&dir.0, reserved, None).unwrap();
    drop(register);

    // Zahlung liegt bereits im Journal, der Verkauf fehlt noch.
    let journal = Connection::open(dir.0.join(JOURNAL)).unwrap();
    journal
        .execute("INSERT INTO checkout VALUES(1, ?1)", [json])
        .unwrap();
    journal.execute("DELETE FROM reservation", []).unwrap();
    drop(journal);
    let register = Register::default();
    let open = register.recover(&dir.0).unwrap().unwrap();
    assert_eq!(open.request, request);
    assert!(!open.migrated);
    assert_eq!(register.save(open.request, None).unwrap().total_cents, 500);
    assert_eq!(
        count(&dir.0.join(LEDGER), "SELECT vat_permille FROM sale_lines"),
        200
    );
}
