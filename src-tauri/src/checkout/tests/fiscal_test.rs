use super::*;
use crate::store::{test_card, test_time};
use serde_json::{json, Value};

#[test]
fn rksv_checkout_restart_and_independent_dep_check() {
    let dir = Directory::new();
    let path = &dir.0;
    let r = Register::default();
    let send = |data: Value| r.fiscal(path, data).unwrap();
    let status = || send(json!({"action":"status"}));
    let special =
        |kind: &str| json!({"action":"receipt","kind":kind,"requestId":format!("special-{kind}")});
    assert_eq!(status()["mode"], "setup");
    assert!(r.fiscal(path, special("start")).is_err());
    send(
        json!({"action":"configure","input":{"step":"business","registerId":"Wien-01","business":{"name":"Beispielstand","address":"Marktplatz 1","taxNumber":"ATU12345678"}}}),
    );
    send(json!({"action":"configure","input":{"step":"signer","signerId":"atrust"}}));
    send(json!({"action":"checkSigner"}));
    send(json!({"action":"configure","input":{"step":"aes"}}));
    let key = send(json!({"action":"reveal"}));
    test_card(false);
    assert!(r.fiscal(path, special("start")).is_err());
    assert!(status()["startReceipt"].is_null());
    test_card(true);
    test_time(Some("2025-11-30T12:00:00Z".parse().unwrap()));
    let start = send(special("start"));
    assert_eq!(start, send(special("start")));
    assert_eq!(start["receiptNumber"], "1");
    assert!(r.fiscal(path, special("training")).is_err());
    let check = |result: &str| json!({"action":"verify","input":{"receipt":"start","receiptNumber":"1","checkedOn":"2025-11-30","result":result,"checkedBy":"Test","note":"Gerätetest"}});
    assert!(r.fiscal(path, check("ok")).is_err());
    send(json!({"action":"register","input":{"registeredOn":"2025-11-30","reference":"Test"}}));
    send(check("failed"));
    assert_eq!(status()["mode"], "setup");
    let mut req = bosna("blocked");
    req.payments[0].confirmed = false;
    assert!(r
        .reserve(path, req, None)
        .unwrap_err()
        .contains("Inbetriebnahme"));
    send(check("ok"));
    assert_eq!(status()["mode"], "production");
    assert!(r.fiscal(path, json!({"action":"reveal"})).is_err());
    assert!(r.fiscal(path, special("annual")).is_err());
    send(special("monthly"));
    test_time(Some("2025-12-31T12:00:00Z".parse().unwrap()));
    send(special("annual"));
    assert_eq!(status()["annualVerificationPending"]["receiptNumber"], "3");
    send(
        json!({"action":"verify","input":{"receipt":"annual","receiptNumber":"3","checkedOn":"2025-12-31","result":"ok","checkedBy":"Test","note":""}}),
    );
    test_time(Some("2026-02-01T10:00:00Z".parse().unwrap()));
    let mut overdue = bosna("overdue");
    overdue.payments[0].confirmed = false;
    assert!(r
        .reserve(path, overdue, None)
        .unwrap_err()
        .contains("2026-01"));
    test_time(Some("2026-01-01T10:00:00Z".parse().unwrap()));
    let training = send(special("training"));
    assert_eq!(training["totalCents"], 100);
    send(special("zero"));
    reserve_cash(&r, path, "sale", None);
    // Ein Fehler nach der Signatur darf weder den Umsatz noch die Kette fortschreiben.
    let ledger = path.join("demo.sqlite3");
    sql(&ledger,"CREATE TRIGGER stop_fiscal BEFORE INSERT ON fiscal_receipts BEGIN SELECT RAISE(ABORT,'Störung'); END;");
    assert!(r.save(bosna("sale"), None).is_err());
    assert_eq!(count(&ledger, "SELECT COUNT(*) FROM sales"), 0);
    assert_eq!(count(&ledger, "SELECT COUNT(*) FROM fiscal_receipts"), 5);
    sql(&ledger, "DROP TRIGGER stop_fiscal");
    assert!(r.recover(path).unwrap().unwrap().result.is_none());
    let sale = r.save(bosna("sale"), None).unwrap();
    let first = r.get_receipt(path, sale.sale_id).unwrap().fiscal.unwrap();
    assert_eq!(first["receiptId"], "6");
    assert_eq!(first["kind"], "sale");
    let cancel = ReverseSaleRequest {
        employee_id: None,
        request_id: "cancel".into(),
        sale_id: sale.sale_id,
        reason: "Test".into(),
    };
    let reversal = r.reverse_sale(path, cancel.clone()).unwrap();
    assert_eq!(
        r.reverse_sale(path, cancel).unwrap().sale_id,
        reversal.sale_id
    );
    assert_eq!(
        r.get_receipt(path, reversal.sale_id)
            .unwrap()
            .fiscal
            .unwrap()["kind"],
        "reversal"
    );
    reserve_cash(&r, path, "offline", Some("sale".into()));
    test_card(false);
    let offline = r.save(bosna("offline"), None).unwrap();
    let search = |n: &str| {
        r.search_sales(
            path,
            SalesQuery {
                number: Some(n.into()),
                ..Default::default()
            },
        )
        .unwrap()
        .sales
    };
    assert!(search("1").is_empty());
    assert!(search("S-1").is_empty());
    assert!(search("V-2").is_empty());
    assert!(search("2").is_empty());
    assert_eq!(search("6")[0].sale_id, sale.sale_id);
    assert_eq!(
        search("7")[0]
            .reversal
            .as_ref()
            .unwrap()
            .fiscal_number
            .as_deref(),
        Some("7")
    );
    assert_eq!(search("V-3")[0].sale_id, offline.sale_id);
    assert_eq!(search("S-2")[0].sale_id, sale.sale_id);
    assert_eq!(status()["outage"]["unsignedReceipts"], 1);
    assert!(r.fiscal(path, special("collective")).is_err());
    drop(r);
    let r = Register::default();
    assert_eq!(
        r.recover(path).unwrap().unwrap().result.unwrap().sale_id,
        offline.sale_id
    );
    let send = |data: Value| r.fiscal(path, data).unwrap();
    assert_eq!(
        r.get_receipt(path, offline.sale_id)
            .unwrap()
            .fiscal
            .unwrap()["signatureFailed"],
        true
    );
    assert_eq!(
        r.get_receipt(path, sale.sale_id).unwrap().fiscal.unwrap(),
        first
    );
    test_time(None);
    test_card(true);
    let recovery = send(special("collective"));
    assert_eq!(send(special("collective")), recovery);
    assert_eq!(recovery["receiptNumber"], "9");
    assert_eq!(send(json!({"action":"findSpecial","number":"9"})), recovery);
    assert!(r
        .fiscal(path, json!({"action":"findSpecial","number":"6"}))
        .unwrap_err()
        .contains("Vorgang Nr. 1"));
    assert!(send(json!({"action":"status"}))["outage"].is_null());
    let export = send(json!({"action":"export"}));
    assert_eq!(export["receiptCount"], 9);
    let db = Connection::open(path.join("demo.sqlite3")).unwrap();
    let codes: Vec<String> = db
        .prepare("SELECT json_extract(receipt,'$.qrCode') FROM fiscal_receipts ORDER BY number")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let qr = path.join("qr.json");
    let aes = path.join("test-aes");
    fs::write(&qr, json!(codes).to_string()).unwrap();
    fs::write(&aes, key.as_str().unwrap()).unwrap();
    let result = std::process::Command::new("node")
        .arg("../tests/rksv/rksv-pruefung.mjs")
        .arg("--dep")
        .arg(export["path"].as_str().unwrap())
        .arg("--qr")
        .arg(qr)
        .arg("--aes-schluessel")
        .arg(aes)
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&result.stdout));
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    db.execute_batch(
        "DROP TRIGGER fiscal_no_update; UPDATE fiscal_receipts SET receipt='{}' WHERE number=6",
    )
    .unwrap();
    assert!(r.fiscal(path, json!({"action":"export"})).is_err());
    drop(r);
    assert!(Register::default().recover(path).is_err());
}

#[test]
fn annual_replacement_survives_restart_then_next_year_and_closing() {
    let dir = Directory::new();
    let path = &dir.0;
    let r = Register::default();
    let receipt = |kind: &str, id: &str| json!({"action":"receipt","kind":kind,"requestId":id});
    let status = json!({"action":"status"});
    let send = |data: Value| r.fiscal(path, data).unwrap();
    test_time(Some("2025-12-31T12:00:00Z".parse().unwrap()));
    send(
        json!({"action":"configure","input":{"step":"business","registerId":"Wien-02","business":{"name":"Beispielstand","address":"Marktplatz 1","taxNumber":"ATU12345678"}}}),
    );
    send(json!({"action":"configure","input":{"step":"signer","signerId":"atrust"}}));
    send(json!({"action":"checkSigner"}));
    send(json!({"action":"configure","input":{"step":"aes"}}));
    let key = send(json!({"action":"reveal"}));
    send(receipt("start", "start"));
    send(json!({"action":"register","input":{"registeredOn":"2025-12-31","reference":"Test"}}));
    let verify = |n: &str, day: &str, result: &str| json!({"action":"verify","input":{"receipt":if n=="1"{"start"}else{"annual"},"receiptNumber":n,"checkedOn":day,"result":result,"checkedBy":"Test","note":if result=="ok"{""}else{"Prüfung negativ"}}});
    send(verify("1", "2025-12-31", "ok"));
    let original = send(receipt("annual", "first"));
    assert_eq!(original["period"], "2025-12");
    let replace = json!({"action":"receipt","kind":"annual","replaces":"2","requestId":"replace"});
    assert!(r.fiscal(path, replace.clone()).is_err());
    send(verify("2", "2025-12-31", "failed"));
    assert!(r.fiscal(path, replace.clone()).is_err());
    drop(r);
    test_time(Some("2026-01-03T11:00:00Z".parse().unwrap()));
    let r = Register::default();
    let send = |data: Value| r.fiscal(path, data).unwrap();
    assert_eq!(
        send(status.clone())["annualVerification"]["note"],
        "Prüfung negativ"
    );
    send(receipt("collective", "recover"));
    test_card(false);
    assert!(r.fiscal(path, replace.clone()).is_err());
    test_card(true);
    let replacement = send(replace.clone());
    assert_eq!(replacement["period"], "2025-12");
    assert_eq!(replacement["replaces"], "2");
    assert_eq!(replacement["receiptNumber"], "4");
    drop(r);
    let r = Register::default();
    let send = |data: Value| r.fiscal(path, data).unwrap();
    assert_eq!(send(replace), replacement);
    assert_eq!(
        send(status.clone())["annualVerificationPending"],
        replacement
    );
    assert_eq!(send(json!({"action":"findSpecial","number":"2"})), original);
    assert!(r.fiscal(path, verify("2", "2026-01-03", "ok")).is_err());
    send(verify("4", "2026-01-03", "ok"));
    test_time(Some("2026-12-31T12:00:00Z".parse().unwrap()));
    for month in 1..=11 {
        let monthly = send(receipt("monthly", &format!("month-{month}")));
        assert_eq!(monthly["period"], format!("2026-{month:02}"));
        assert_eq!(
            send(json!({"action":"findSpecial","number":monthly["receiptNumber"]})),
            monthly
        );
    }
    let annual = send(receipt("annual", "second"));
    assert_eq!(annual["period"], "2026-12");
    let closing = json!({"action":"receipt","kind":"closing","requestId":"close","confirmRegisterId":"Wien-02"});
    assert!(r.fiscal(path, closing.clone()).is_err());
    send(verify("16", "2026-12-31", "ok"));
    assert!(r.fiscal(path, receipt("closing", "close")).is_err());
    test_card(false);
    assert!(r.fiscal(path, closing.clone()).is_err());
    test_card(true);
    let last = send(closing.clone());
    assert_eq!(last["receiptNumber"], "17");
    assert_eq!(last["kind"], "closing");
    assert_eq!(last["signatureFailed"], false);
    drop(r);
    let r = Register::default();
    let send = |data: Value| r.fiscal(path, data).unwrap();
    let state = send(status);
    assert_eq!(state["mode"], "closed");
    assert_eq!(state["annualVerifications"].as_array().unwrap().len(), 3);
    assert_eq!(state["annualVerification"]["checkedBy"], "Test");
    assert!(state["annualVerification"]["recordedAt"].is_string());
    assert_eq!(send(closing), last);
    assert!(r.fiscal(path, receipt("zero", "late")).is_err());
    assert!(r
        .fiscal(path, json!({"action":"outage","reason":"test"}))
        .is_err());
    assert!(r
        .open_shift(
            path,
            OpenShiftRequest {
                cash_counts: Default::default(),
                employee_id: None,
                request_id: "open".into(),
                opening_cents: 0
            }
        )
        .is_err());
    let export = send(json!({"action":"export"}));
    assert_eq!(export["receiptCount"], 17);
    let aes = path.join("test-key");
    fs::write(&aes, key.as_str().unwrap()).unwrap();
    let result = std::process::Command::new("node")
        .arg("../tests/rksv/rksv-pruefung.mjs")
        .arg("--dep")
        .arg(export["path"].as_str().unwrap())
        .arg("--aes-schluessel")
        .arg(aes)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    test_time(None);
}
