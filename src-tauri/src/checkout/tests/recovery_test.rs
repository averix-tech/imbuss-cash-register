//! Absturzfestigkeit des Schreibpfads und Schutz vor veralteten Kassenständen.
use super::*;
use crate::store::{test_card, test_time, SaleLine};
use serde_json::{json, Value};
use std::{
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::Once,
};

const CRASH: &str = "simulierter Prozessabbruch";

/// Unterdrückt nur die Ausgabe der simulierten Abbrüche.
fn quiet_crashes() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let simulated = info
                .payload()
                .downcast_ref::<String>()
                .is_some_and(|m| m.starts_with(CRASH));
            if !simulated {
                default(info);
            }
        }));
    });
}

/// Führt `flow` aus und bricht an der `n`-ten Commit-Grenze hart ab (wie ein
/// beendeter Prozess: keine weiteren Schreibzugriffe dieser Instanz).
/// Liefert die Grenze oder `None`, wenn der Ablauf vorher fertig war, sowie
/// alle bis dahin passierten Grenzen.
pub(super) fn crash_at(n: usize, flow: impl FnOnce()) -> (Option<&'static str>, Vec<&'static str>) {
    quiet_crashes();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&seen);
    set_boundary(Some(Box::new(move |point| {
        log.borrow_mut().push(point);
        if log.borrow().len() == n {
            panic!("{CRASH} bei {point}");
        }
    })));
    let outcome = catch_unwind(AssertUnwindSafe(flow));
    set_boundary(None);
    let seen = seen.borrow().clone();
    match outcome {
        Ok(()) => (None, seen),
        Err(panic) => {
            let simulated = panic
                .downcast_ref::<String>()
                .is_some_and(|m| m.starts_with(CRASH));
            if !simulated {
                resume_unwind(panic);
            }
            (seen.last().copied(), seen)
        }
    }
}

fn control_state(dir: &Path) -> Value {
    serde_json::from_slice(&fs::read(dir.join(control::FILE)).unwrap()).unwrap()
}

/// Paar abgeschlossen und Kontrollstand auf demselben Stand.
fn assert_settled(dir: &Path, context: &str) {
    let (known, pending, ledger) = generations(dir);
    assert!(pending.is_none() && known == ledger, "{context}");
    assert_eq!(
        control_state(dir)["state"]["generation"],
        json!(ledger),
        "{context}"
    );
}

fn sales_with(dir: &Path, request_id: &str) -> i64 {
    count(
        &dir.join("demo.sqlite3"),
        &format!("SELECT COUNT(*) FROM sales WHERE request_id='{request_id}'"),
    )
}

/// Kartenzahlung: Reservierung, Terminalbestätigung, Buchung. Ein Abbruch an
/// jeder Commit-Grenze (Journal, Verkaufsdatei, Generationswechsel,
/// Verankerung, Kontrollstand) wird beim Neustart eindeutig fortgesetzt:
/// genau ein Verkauf, eine bestätigte Karte wird nie erneut verlangt, eine
/// identische Wiederholung schreibt nichts.
#[test]
fn crash_at_every_commit_boundary_of_card_sale_is_recovered_exactly_once() {
    let base = Directory::new();
    let request = card_request("karte");
    let booked = planned(&request);
    let mut covered = std::collections::BTreeSet::new();
    for n in 1.. {
        let dir = base.0.join(format!("abbruch-{n}"));
        let register = Register::default();
        register.recover(&dir).unwrap();
        ensure_shift(&register, &dir);
        let (point, seen) = crash_at(n, || {
            register.reserve(&dir, request.clone(), None).unwrap();
            register.confirm_card(&dir, "karte").unwrap();
            register.save(booked.clone(), None).unwrap();
        });
        drop(register);
        let Some(point) = point else {
            assert_eq!(sales_with(&dir, "karte"), 1);
            break;
        };
        covered.insert(point);
        let context = format!("Abbruch {n} bei {point}");
        let card_committed = seen.contains(&"karte-bestaetigt");
        let register = Register::default();
        let open = register
            .recover(&dir)
            .unwrap_or_else(|e| panic!("{context}: {e}"));
        let result = match open {
            None => {
                assert!(!seen.contains(&"reserviert"), "{context}");
                register.reserve(&dir, request.clone(), None).unwrap();
                register.confirm_card(&dir, "karte").unwrap();
                register.save(booked.clone(), None).unwrap()
            }
            Some(c) if c.reserved => {
                assert_eq!(c.request, request, "{context}");
                // Eine bereits gespeicherte Terminalbestätigung bleibt erhalten.
                assert!(c.card_confirmed || !card_committed, "{context}");
                if !c.card_confirmed {
                    register.confirm_card(&dir, "karte").unwrap();
                }
                register.save(booked.clone(), None).unwrap()
            }
            Some(c) => {
                // Vorgang im Journal, Buchung erfolgt oder offen: ohne neue
                // Kartenbestätigung mit derselben Anfrage fortsetzen.
                assert_eq!(c.request, booked, "{context}");
                assert!(card_committed, "{context}");
                let result = register.save(booked.clone(), None).unwrap();
                if let Some(earlier) = c.result {
                    assert_eq!(earlier, result, "{context}");
                }
                result
            }
        };
        assert_eq!(sales_with(&dir, "karte"), 1, "{context}");
        assert_eq!(
            count(
                &dir.join("demo.sqlite3"),
                "SELECT COUNT(*) FROM payments WHERE method='card' AND confirmed=1"
            ),
            1,
            "{context}"
        );
        assert_settled(&dir, &context);
        // Identische Wiederholung (verlorene Bestätigung): gleiches Ergebnis,
        // kein neuer Datenstand.
        let before = generations(&dir);
        assert_eq!(register.save(booked.clone(), None).unwrap(), result);
        assert_eq!(generations(&dir), before, "{context}");
        // Eine abweichende Anfrage übernimmt die Bestätigung nicht.
        let mut other = booked.clone();
        other.payments[0].method = PaymentMethod::Cash;
        assert!(register.save(other, None).is_err(), "{context}");
        drop(register);
        let register = Register::default();
        let again = register.recover(&dir).unwrap().unwrap();
        assert_eq!(again.result, Some(result), "{context}");
        assert_settled(&dir, &context);
    }
    for expected in [
        "reserviert",
        "generation-verkaufsdatei",
        "generation-abgeschlossen",
        "karte-bestaetigt",
        "verkauf-vorbereitet",
        "verkauf-gespeichert",
        "verankert",
        "kontrolle-zwischendatei",
        "kontrolle-ersetzt",
    ] {
        assert!(covered.contains(expected), "{expected}: {covered:?}");
    }
}

/// Storno über den allgemeinen Änderungsweg: Abbruch an jeder Grenze,
/// danach liefert die Wiederholung derselben Buchungs-ID genau ein Storno.
#[test]
fn crash_at_every_commit_boundary_of_reversal_keeps_one_reversal() {
    let base = Directory::new();
    let reversal = ReverseSaleRequest {
        employee_id: None,
        request_id: "storno".into(),
        sale_id: 1,
        reason: "Retour".into(),
    };
    let mut covered = std::collections::BTreeSet::new();
    for n in 1.. {
        let dir = base.0.join(format!("storno-{n}"));
        let register = Register::default();
        register.recover(&dir).unwrap();
        reserve_cash(&register, &dir, "bar", None);
        register.save(bosna("bar"), None).unwrap();
        let (point, _) = crash_at(n, || {
            register.reverse_sale(&dir, reversal.clone()).unwrap();
        });
        drop(register);
        let Some(point) = point else { break };
        covered.insert(point);
        let context = format!("Abbruch {n} bei {point}");
        let register = Register::default();
        register
            .recover(&dir)
            .unwrap_or_else(|e| panic!("{context}: {e}"));
        let first = register.reverse_sale(&dir, reversal.clone()).unwrap();
        let second = register.reverse_sale(&dir, reversal.clone()).unwrap();
        assert_eq!(first, second, "{context}");
        assert_eq!(sales_with(&dir, "storno"), 1, "{context}");
        assert_eq!(
            count(&dir.join("demo.sqlite3"), "SELECT COUNT(*) FROM sales"),
            2
        );
        assert_settled(&dir, &context);
    }
    for expected in [
        "aenderung-vorgemerkt",
        "aenderung-gespeichert",
        "generation-abgeschlossen",
        "kontrolle-zwischendatei",
        "kontrolle-ersetzt",
    ] {
        assert!(covered.contains(expected), "{expected}: {covered:?}");
    }
}

/// Großer Kartenvorgang, dessen Journaleintrag neue Seiten braucht.
fn large_card_request(id: &str) -> SaleRequest {
    let product = catalog::product("bosna").unwrap();
    let lines: Vec<SaleLine> = (0..40)
        .map(|i| SaleLine {
            bundle_id: None,
            bundle_instance: None,
            bundle_name: None,
            product_id: "bosna".into(),
            name: "Bosna".into(),
            unit_price_cents: product.unit_price_cents,
            quantity: 1,
            line_id: format!("zeile-{i}"),
            extras: Vec::new(),
            note: "ohne Zwiebel, extra scharf, bitte gut einpacken".into(),
            vat_rate: product.vat_rate,
        })
        .collect();
    let total = product.unit_price_cents * lines.len() as i64;
    let mut request = card_request(id);
    request.lines = lines;
    request.payments[0].amount_cents = total;
    request.payments[0].tendered_cents = total;
    request
}

/// Begrenzt das Journal der laufenden Sitzung auf seine aktuelle Größe
/// (SQLITE_FULL bei jedem Wachstum) oder hebt die Grenze wieder auf.
fn journal_limit(register: &Register, full: bool) {
    let state = register.0.lock().unwrap();
    let journal = &state.session.as_ref().unwrap().journal;
    let pages: i64 = if full {
        journal
            .query_row("PRAGMA main.page_count", [], |r| r.get(0))
            .unwrap()
    } else {
        1 << 30
    };
    journal
        .query_row(&format!("PRAGMA main.max_page_count={pages}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap();
}

/// SQLITE_FULL im Journal: keine Erfolgsmeldung, eindeutige Anweisung,
/// nichts gebucht; nach Freigabe von Speicher wird die bereits bestätigte
/// Kartenzahlung ohne erneute Belastung genau einmal gebucht.
#[test]
fn storage_exhaustion_never_reports_unbooked_sale_and_keeps_card_confirmation() {
    let dir = Directory::new();
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    ensure_shift(&register, &dir.0);
    let request = large_card_request("voll");
    let booked = planned(&request);

    // Reservierung bei vollem Speicher: klare Meldung, nichts vorgemerkt.
    journal_limit(&register, true);
    assert_eq!(
        register.reserve(&dir.0, request.clone(), None).unwrap_err(),
        FULL
    );
    assert!(register.recover(&dir.0).unwrap().is_none());
    register.reserve(&dir.0, request.clone(), None).unwrap();
    register.confirm_card(&dir.0, "voll").unwrap();
    // Wiederholte Terminalbestätigung schreibt keinen neuen Stand.
    let before = generations(&dir.0);
    register.confirm_card(&dir.0, "voll").unwrap();
    assert_eq!(generations(&dir.0), before);

    journal_limit(&register, true);
    assert_eq!(register.save(booked.clone(), None).unwrap_err(), FULL);
    assert_eq!(sales_with(&dir.0, "voll"), 0);
    // Gesperrt bis zum Abgleich, keine Erfolgsmeldung.
    assert_eq!(register.save(booked.clone(), None).unwrap_err(), UNKNOWN);
    drop(register);

    let register = Register::default();
    let open = register.recover(&dir.0).unwrap().unwrap();
    assert!(open.reserved && open.card_confirmed && open.result.is_none());
    let result = register.save(booked.clone(), None).unwrap();
    assert_eq!(sales_with(&dir.0, "voll"), 1);
    assert_settled(&dir.0, "nach Speicherfreigabe");

    // Bestätigung verloren und Speicher wieder voll: die Wiederholung liest
    // nur und liefert dieselbe Buchung.
    journal_limit(&register, true);
    assert_eq!(register.save(booked, None).unwrap(), result);
}

/// Speichererschöpfung der Verkaufsdatei nach vorgemerktem Journalvorgang
/// (Dateigrößenlimit in einem Kindprozess, wie ein voller Datenträger).
#[cfg(unix)]
#[test]
fn ledger_write_failure_after_prepare_is_resumed_without_new_card_charge() {
    const NAME: &str = "checkout::tests::recovery_test::ledger_write_failure_after_prepare_is_resumed_without_new_card_charge";
    if let Ok(dir) = std::env::var("IMBUSS_LEDGER_FULL_DIR") {
        let dir = PathBuf::from(dir);
        let register = Register::default();
        register.recover(&dir).unwrap();
        set_boundary(Some(Box::new(|point| {
            if point == "verkauf-vorbereitet" {
                // SAFETY: Nur in diesem Kindprozess; Schreibfehler statt Signal.
                unsafe {
                    libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
                    let mut limit = std::mem::zeroed::<libc::rlimit>();
                    assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut limit), 0);
                    limit.rlim_cur = 1;
                    assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &limit), 0);
                }
            }
        })));
        let outcome = register.save(planned(&card_request("kind")), None);
        set_boundary(None);
        match outcome {
            Ok(_) => println!("IMBUSS-ERGEBNIS gebucht"),
            Err(e) => println!("IMBUSS-ERGEBNIS fehler {e}"),
        }
        return;
    }
    let dir = Directory::new();
    {
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        ensure_shift(&register, &dir.0);
        register
            .reserve(&dir.0, card_request("kind"), None)
            .unwrap();
        register.confirm_card(&dir.0, "kind").unwrap();
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([NAME, "--exact", "--nocapture", "--test-threads=1"])
        .env("IMBUSS_LEDGER_FULL_DIR", &dir.0)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(
        stdout.contains(&format!("IMBUSS-ERGEBNIS fehler {IO}"))
            || stdout.contains(&format!("IMBUSS-ERGEBNIS fehler {FULL}")),
        "{stdout}"
    );
    assert_eq!(sales_with(&dir.0, "kind"), 0);
    let register = Register::default();
    let open = register.recover(&dir.0).unwrap().unwrap();
    // Der vorgemerkte Vorgang trägt die bestätigte Kartenzahlung.
    assert!(!open.reserved && open.result.is_none());
    assert_eq!(open.request, planned(&card_request("kind")));
    let result = register.save(open.request, None).unwrap();
    assert_eq!(result.sale_id, 1);
    assert_eq!(sales_with(&dir.0, "kind"), 1);
    assert_settled(&dir.0, "nach Kindprozess");
}

/// Vollständiger Rollback (beide Dateien gemeinsam älter) wird am
/// Kontrollstand erkannt, teilweiser am Paar. Der neueste Stand und ein
/// nur unterbrochen aktualisierter Kontrollstand bleiben nutzbar.
#[test]
fn consistent_older_pair_is_detected_and_interrupted_control_update_is_completed() {
    let dir = Directory::new();
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    reserve_cash(&register, &dir.0, "a", None);
    register.save(bosna("a"), None).unwrap();
    let old = dir.0.join("alt");
    register.backup(&dir.0, &old).unwrap();
    reserve_cash(&register, &dir.0, "b", Some("a".into()));
    register.save(bosna("b"), None).unwrap();
    let new = dir.0.join("neu");
    register.backup(&dir.0, &new).unwrap();
    drop(register);

    assert_eq!(
        assess_restore(&old, Some(&dir.0)).unwrap().verdict,
        RestoreVerdict::Stale
    );
    assert_eq!(
        assess_restore(&new, Some(&dir.0)).unwrap().verdict,
        RestoreVerdict::Current
    );
    let fresh = assess_restore(&old, None).unwrap();
    assert_eq!(fresh.verdict, RestoreVerdict::Fresh);
    assert!(fresh.productive_without_evidence && !fresh.requires_evidence);

    // Vollständiger Rollback auf das ältere, in sich konsistente Paar.
    restore(
        &dir.0,
        &old.join("demo.sqlite3"),
        &old.join("checkout.sqlite3"),
    );
    assert_eq!(
        Register::default().recover(&dir.0).unwrap_err(),
        control::STALE
    );
    assert_eq!(
        Register::default().recover_trial(&dir.0).unwrap_err(),
        control::STALE
    );
    // Auch das Löschen der Einrichtungsmarke ändert daran nichts.
    fs::remove_file(dir.0.join(control::MARKER)).unwrap();
    assert_eq!(
        Register::default().recover(&dir.0).unwrap_err(),
        control::STALE
    );
    // Teilweiser Rollback: nur die Verkaufsdatei älter.
    restore(
        &dir.0,
        &old.join("demo.sqlite3"),
        &new.join("checkout.sqlite3"),
    );
    assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
    // Neuester Stand: wieder produktiv, Marke wird nachgetragen.
    restore(
        &dir.0,
        &new.join("demo.sqlite3"),
        &new.join("checkout.sqlite3"),
    );
    let register = Register::default();
    assert_eq!(
        register
            .recover(&dir.0)
            .unwrap()
            .unwrap()
            .request
            .request_id,
        "b"
    );
    assert_eq!(
        register.continuity(&dir.0).unwrap().mode,
        ContinuityMode::Productive
    );
    assert!(dir.0.join(control::MARKER).is_file());

    // Unterbrochene Aktualisierung: Kontrollstand einen Schritt zurück und
    // eine halb geschriebene Zwischendatei bleiben unschädlich.
    let saved_control = fs::read(dir.0.join(control::FILE)).unwrap();
    reserve_cash(&register, &dir.0, "c", Some("b".into()));
    drop(register);
    fs::write(dir.0.join(control::FILE), &saved_control).unwrap();
    fs::write(dir.0.join("register.control.neu"), b"{\"version\":1,\"sta").unwrap();
    let register = Register::default();
    assert!(register.recover(&dir.0).unwrap().unwrap().reserved);
    assert_settled(&dir.0, "nach unterbrochener Aktualisierung");
    register.save(bosna("c"), None).unwrap();
    drop(register);

    // Kontrollstand aus der Zukunft (Paar älter als bestätigt): gesperrt.
    let mut ahead = control_state(&dir.0);
    let generation = ahead["state"]["generation"].as_i64().unwrap();
    ahead["state"]["generation"] = json!(generation + 1);
    fs::write(dir.0.join(control::FILE), ahead.to_string()).unwrap();
    assert_eq!(
        Register::default().recover(&dir.0).unwrap_err(),
        control::STALE
    );
    // Fremde Paarkennung im Kontrollstand.
    ahead["state"]["generation"] = json!(generation);
    ahead["state"]["pair"] = json!("ANDERE-KASSE");
    fs::write(dir.0.join(control::FILE), ahead.to_string()).unwrap();
    assert_eq!(
        Register::default().recover(&dir.0).unwrap_err(),
        control::FOREIGN
    );
}

/// Ersteinrichtung, Altbestand vor dem Kontrollstand, übertragener Bestand
/// ohne RKSV-Belege sowie verlorener oder unlesbarer Kontrollstand.
#[test]
fn first_setup_legacy_transfer_and_lost_control_are_handled() {
    let base = Directory::new();
    // Ersteinrichtung: Kontrollstand und aktuelle Marke.
    let dir = base.0.join("neu");
    let register = Register::default();
    assert!(register.recover(&dir).unwrap().is_none());
    assert_eq!(control_state(&dir)["state"]["generation"], json!(0));
    assert_eq!(
        fs::read(dir.join(control::MARKER)).unwrap(),
        b"kontrollstand\n"
    );
    reserve_cash(&register, &dir, "erst", None);
    register.save(bosna("erst"), None).unwrap();
    let set = base.0.join("satz");
    register.backup(&dir, &set).unwrap();
    drop(register);

    // Altbestand mit leerer Marke und ohne Kontrollstand: übernommen.
    fs::remove_file(dir.join(control::FILE)).unwrap();
    fs::write(dir.join(control::MARKER), b"").unwrap();
    let register = Register::default();
    register.recover(&dir).unwrap();
    assert_eq!(
        register.continuity(&dir).unwrap().mode,
        ContinuityMode::Productive
    );
    assert_settled(&dir, "Altbestand");
    drop(register);

    // Aktuelle Marke, aber Kontrollstand fehlt: gesperrt bis zur Bestätigung.
    fs::remove_file(dir.join(control::FILE)).unwrap();
    let register = Register::default();
    assert!(register.recover(&dir).unwrap().is_some());
    let status = register.continuity(&dir).unwrap();
    assert_eq!(status.mode, ContinuityMode::Hold);
    assert_eq!(status.hold, Some(Hold::ControlLost));
    assert_eq!(status.evidence, Some("noFiscalHistory"));
    assert_eq!(
        register
            .reserve(&dir, card_request("x"), Some("erst".into()))
            .unwrap_err(),
        control::HOLD_LOST
    );
    // Lesen bleibt möglich.
    register.get_receipt(&dir, 1).unwrap();
    drop(register);
    // Die Sperre übersteht einen Neustart.
    let register = Register::default();
    register.recover(&dir).unwrap();
    assert_eq!(
        register.continuity(&dir).unwrap().hold,
        Some(Hold::ControlLost)
    );
    assert_eq!(
        register
            .accept_restore(
                &dir,
                ContinuityEvidence::LastReceipt {
                    qr_code: "_R1-AT0_x".into()
                }
            )
            .unwrap_err(),
        control::EVIDENCE_NO_FISCAL
    );
    let status = register
        .accept_restore(&dir, ContinuityEvidence::NoFiscalHistory)
        .unwrap();
    assert_eq!(status.mode, ContinuityMode::Productive);
    reserve_cash(&register, &dir, "zweit", Some("erst".into()));
    register.save(bosna("zweit"), None).unwrap();
    drop(register);

    // Unlesbarer Kontrollstand: aufbewahrt und gesperrt.
    fs::write(dir.join(control::FILE), b"\0\0kaputt").unwrap();
    let register = Register::default();
    register.recover(&dir).unwrap();
    assert_eq!(
        register.continuity(&dir).unwrap().hold,
        Some(Hold::ControlLost)
    );
    assert_eq!(
        fs::read(dir.join("register.control.defekt")).unwrap(),
        b"\0\0kaputt"
    );
    drop(register);

    // Übertragener Bestand ohne RKSV-Belege in leerer Installation: produktiv.
    let target = base.0.join("ziel");
    private_directory(&target).unwrap();
    for name in ["demo.sqlite3", "checkout.sqlite3"] {
        fs::copy(set.join(name), target.join(name)).unwrap();
    }
    let register = Register::default();
    assert_eq!(
        register
            .recover(&target)
            .unwrap()
            .unwrap()
            .request
            .request_id,
        "erst"
    );
    assert_eq!(
        register.continuity(&target).unwrap().mode,
        ContinuityMode::Productive
    );
    reserve_cash(&register, &target, "dort", Some("erst".into()));
    register.save(bosna("dort"), None).unwrap();

    // Ohne Datenbankpaar, aber mit Kontrollstand: nie neu anlegen.
    drop(register);
    for name in [
        "demo.sqlite3",
        "demo.sqlite3-wal",
        "demo.sqlite3-shm",
        "checkout.sqlite3",
    ] {
        let _ = fs::remove_file(target.join(name));
    }
    fs::remove_file(target.join(control::MARKER)).unwrap();
    assert_eq!(Register::default().recover(&target).unwrap_err(), PAIR);
    assert!(!target.join("demo.sqlite3").exists());
}

fn send(reg: &Register, dir: &Path, data: Value) -> Value {
    reg.fiscal(dir, data.clone())
        .unwrap_or_else(|e| panic!("{data}: {e}"))
}

fn today() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    rksv_core::vienna_local_time(ms).unwrap()[..10].to_string()
}

/// Registrierte Testkasse mit signiertem und geprüftem Startbeleg.
fn commission(reg: &Register, dir: &Path) {
    test_time(None);
    test_card(true);
    reg.recover(dir).unwrap();
    for input in [
        json!({"step":"business","registerId":"Kontrolle-01",
            "business":{"name":"Imbuss Testbude","address":"Testgasse 1","taxNumber":"ATU12345678"}}),
        json!({"step":"signer","signerId":"atrust"}),
    ] {
        send(reg, dir, json!({"action":"configure","input":input}));
    }
    send(reg, dir, json!({"action":"checkSigner"}));
    send(
        reg,
        dir,
        json!({"action":"configure","input":{"step":"aes"}}),
    );
    send(
        reg,
        dir,
        json!({"action":"receipt","kind":"start","requestId":"start"}),
    );
    let day = today();
    send(
        reg,
        dir,
        json!({"action":"register","input":{"registeredOn":day,"reference":"Test"}}),
    );
    send(
        reg,
        dir,
        json!({"action":"verify","input":{"receipt":"start","receiptNumber":"1","checkedOn":day,
            "result":"ok","checkedBy":"Test","note":"Belegcheck positiv"}}),
    );
    assert_eq!(
        send(reg, dir, json!({"action":"status"}))["mode"],
        "production"
    );
}

fn last_qr(reg: &Register, dir: &Path) -> String {
    send(reg, dir, json!({"action":"status"}))["lastReceipt"]["qrPayload"]
        .as_str()
        .unwrap()
        .to_string()
}

fn copy_pair(set: &Path, target: &Path) {
    private_directory(target).unwrap();
    for name in ["demo.sqlite3", "checkout.sqlite3"] {
        fs::copy(set.join(name), target.join(name)).unwrap();
    }
}

/// Ein übertragener RKSV-Bestand bucht erst nach Kontinuitätsnachweis mit
/// dem QR-Code des zuletzt ausgegebenen Belegs. Eine veraltete Sicherung
/// wird dabei erkannt; die Probeöffnung gibt nie frei.
#[test]
fn transferred_fiscal_stock_needs_last_receipt_before_booking() {
    let base = Directory::new();
    let live = base.0.join("live");
    let reg = Register::default();
    commission(&reg, &live);
    reserve_cash(&reg, &live, "v1", None);
    reg.save(bosna("v1"), None).unwrap();
    let first_qr = last_qr(&reg, &live);
    let stale = base.0.join("alt");
    reg.backup(&live, &stale).unwrap();
    reserve_cash(&reg, &live, "v2", Some("v1".into()));
    reg.save(bosna("v2"), None).unwrap();
    let newest_qr = last_qr(&reg, &live);
    let current = base.0.join("aktuell");
    reg.backup(&live, &current).unwrap();

    let assessed = assess_restore(&stale, None).unwrap();
    assert_eq!(assessed.verdict, RestoreVerdict::Fresh);
    assert!(assessed.requires_evidence && !assessed.productive_without_evidence);
    assert_eq!(assessed.last_receipt_number.as_deref(), Some("2"));
    assert_eq!(
        assess_restore(&stale, Some(&live)).unwrap().verdict,
        RestoreVerdict::Stale
    );
    assert_eq!(
        assess_restore(&current, Some(&live)).unwrap().verdict,
        RestoreVerdict::Current
    );

    // Probeöffnung: lesbar, nie buchbar, kein Kontrollstand, keine Marke.
    let trial_dir = base.0.join("probe");
    copy_pair(&stale, &trial_dir);
    let trial = Register::default();
    assert!(trial.recover_trial(&trial_dir).unwrap().is_some());
    assert_eq!(
        trial.continuity(&trial_dir).unwrap().mode,
        ContinuityMode::Trial
    );
    trial.get_receipt(&trial_dir, 1).unwrap();
    send(&trial, &trial_dir, json!({"action":"status"}));
    let mut req = bosna("probe");
    req.payments[0].confirmed = false;
    assert_eq!(
        trial
            .reserve(&trial_dir, req, Some("v1".into()))
            .unwrap_err(),
        control::TRIAL
    );
    assert_eq!(
        trial
            .accept_restore(
                &trial_dir,
                ContinuityEvidence::LastReceipt {
                    qr_code: first_qr.clone()
                }
            )
            .unwrap_err(),
        control::TRIAL
    );
    drop(trial);
    assert!(!trial_dir.join(control::FILE).exists());
    assert!(!trial_dir.join(control::MARKER).exists());

    // Veraltete Sicherung in leerer Installation: gesperrt, Nachweis scheitert.
    let restored = base.0.join("ersatz");
    copy_pair(&stale, &restored);
    let copy = Register::default();
    copy.recover(&restored).unwrap();
    let status = copy.continuity(&restored).unwrap();
    assert_eq!(
        (status.mode, status.hold, status.evidence),
        (
            ContinuityMode::Hold,
            Some(Hold::Transfer),
            Some("lastReceipt")
        )
    );
    assert_eq!(
        copy.open_shift(
            &restored,
            OpenShiftRequest {
                cash_counts: Default::default(),
                employee_id: None,
                request_id: "ersatz".into(),
                opening_cents: 0
            }
        )
        .unwrap_err(),
        control::HOLD_TRANSFER
    );
    let mut req = bosna("ersatz");
    req.payments[0].confirmed = false;
    assert_eq!(
        copy.reserve(&restored, req, Some("v1".into())).unwrap_err(),
        control::HOLD_TRANSFER
    );
    assert!(copy.fiscal(&restored, json!({"action":"export"})).is_err());
    assert_eq!(
        copy.accept_restore(
            &restored,
            ContinuityEvidence::LastReceipt {
                qr_code: newest_qr.clone()
            }
        )
        .unwrap_err(),
        control::EVIDENCE_UNKNOWN
    );
    assert_eq!(
        copy.accept_restore(&restored, ContinuityEvidence::NoFiscalHistory)
            .unwrap_err(),
        control::EVIDENCE_FISCAL
    );
    drop(copy);
    // Auch nach Neustart weiterhin gesperrt.
    let copy = Register::default();
    copy.recover(&restored).unwrap();
    assert_eq!(
        copy.continuity(&restored).unwrap().mode,
        ContinuityMode::Hold
    );
    drop(copy);

    // Aktuelle Sicherung: ein älterer Beleg genügt nicht, der letzte gibt frei.
    let restored = base.0.join("ersatz-aktuell");
    copy_pair(&current, &restored);
    let copy = Register::default();
    copy.recover(&restored).unwrap();
    assert_eq!(
        copy.accept_restore(
            &restored,
            ContinuityEvidence::LastReceipt { qr_code: first_qr }
        )
        .unwrap_err(),
        control::EVIDENCE_NOT_LAST
    );
    let status = copy
        .accept_restore(
            &restored,
            ContinuityEvidence::LastReceipt {
                qr_code: format!("  {newest_qr}\n"),
            },
        )
        .unwrap();
    assert_eq!(status.mode, ContinuityMode::Productive);
    assert_eq!(
        control_state(&restored)["accepted"]["evidence"],
        "lastReceipt"
    );
    let proof = control_state(&restored)["accepted"].clone();
    assert_eq!(proof["fiscalCount"], 3);
    assert!(proof["atUnix"].as_u64().unwrap() > 0);
    reserve_cash(&copy, &restored, "v3", Some("v2".into()));
    let sale = copy.save(bosna("v3"), None).unwrap();
    assert_eq!(control_state(&restored)["accepted"], proof);
    assert_eq!(
        copy.get_receipt(&restored, sale.sale_id)
            .unwrap()
            .fiscal
            .unwrap()["receiptId"],
        "4"
    );
    drop(copy);
    let copy = Register::default();
    copy.recover(&restored).unwrap();
    assert_eq!(
        copy.continuity(&restored).unwrap().mode,
        ContinuityMode::Productive
    );
    assert_eq!(control_state(&restored)["accepted"], proof);
    drop(copy);

    // Abweichende Belegkette bei gleichem Paar: die Live-Kasse bucht weiter
    // (Storno statt Verkauf als Beleg 4), ihr Kontrollstand lehnt den Zweig
    // der Ersatzkasse ab.
    let v2 = reg.list_sales(&live, None).unwrap().sales[0].sale_id;
    reg.reverse_sale(
        &live,
        ReverseSaleRequest {
            employee_id: None,
            request_id: "storno-live".into(),
            sale_id: v2,
            reason: "Retour".into(),
        },
    )
    .unwrap();
    drop(reg);
    let branch = base.0.join("zweig");
    Register::default().backup(&restored, &branch).unwrap();
    assert_eq!(
        assess_restore(&branch, Some(&live)).unwrap().verdict,
        RestoreVerdict::Diverged
    );
    restore(
        &live,
        &branch.join("demo.sqlite3"),
        &branch.join("checkout.sqlite3"),
    );
    assert_eq!(
        Register::default().recover(&live).unwrap_err(),
        control::DIVERGED
    );
}

#[test]
fn failed_control_write_after_commit_requires_reconciliation_before_success() {
    let dir = Directory::new();
    let reg = Register::default();
    reg.recover(&dir.0).unwrap();
    reserve_cash(&reg, &dir.0, "voll", None);
    let temp = dir.0.join("register.control.neu");
    fs::create_dir(&temp).unwrap();
    assert_eq!(
        reg.save(bosna("voll"), None).unwrap_err(),
        control::CONTROL_IO
    );
    assert_eq!(sales_with(&dir.0, "voll"), 1);
    assert!(reg.recover(&dir.0).is_err());
    fs::remove_dir(temp).unwrap();
    let current = reg.recover(&dir.0).unwrap().unwrap();
    assert_eq!(current.result, Some(reg.save(bosna("voll"), None).unwrap()));
    assert_eq!(sales_with(&dir.0, "voll"), 1);
    assert_settled(&dir.0, "Kontrollstand nachgeholt");
}

/// Geparkte Bosna (4,90 €) und eine fremde Parkbestellung, die nie
/// angetastet werden darf.
fn park_bosna_and_ayran(register: &Register, dir: &Path) -> (ParkedOrder, ParkedOrder) {
    let bosna_order = ParkedOrder {
        id: "park-bosna".into(),
        name: "Bosna Theke".into(),
        lines: bosna("vorlage").lines,
        note: String::new(),
        discount_cents: 0,
    };
    let ayran = catalog::product("ayran").unwrap();
    let ayran_order = ParkedOrder {
        id: "park-ayran".into(),
        name: "Tisch Ayran".into(),
        lines: vec![SaleLine {
            bundle_id: None,
            bundle_instance: None,
            bundle_name: None,
            product_id: "ayran".into(),
            name: ayran.name.clone(),
            unit_price_cents: ayran.unit_price_cents,
            quantity: 1,
            line_id: "a1".into(),
            extras: Vec::new(),
            note: String::new(),
            vat_rate: ayran.vat_rate,
        }],
        note: String::new(),
        discount_cents: 0,
    };
    register.park_order(dir, bosna_order.clone()).unwrap();
    register.park_order(dir, ayran_order.clone()).unwrap();
    (bosna_order, ayran_order)
}

/// Unbestätigte Kartenreservierung der geparkten Bosna über 490 Cent.
fn parked_card_request(id: &str) -> SaleRequest {
    let mut request = card_request(id);
    assert_eq!(request.payments[0].amount_cents, 490);
    request.parked_order_id = Some("park-bosna".into());
    request
}

fn parked_ids(dir: &Path) -> Vec<String> {
    let conn = Connection::open(dir.join("demo.sqlite3")).unwrap();
    let mut statement = conn
        .prepare("SELECT id FROM parked_orders ORDER BY id")
        .unwrap();
    let ids = statement
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<Vec<String>, _>>()
        .unwrap();
    ids
}

/// Ändert die gespeicherte Anfrage im Journal (Reservierung oder Vorgang).
fn edit_journal(dir: &Path, table: &str, expression: &str) {
    sql(
        &dir.join("checkout.sqlite3"),
        &format!("UPDATE main.{table} SET request = {expression} WHERE slot=1"),
    );
}

/// Genau ein Verkauf der Bosna mit Karte und Park-ID, nur die zugehörige
/// Parkbestellung ist entfernt.
fn assert_one_parked_card_sale(dir: &Path, request_id: &str, context: &str) {
    let ledger = dir.join("demo.sqlite3");
    assert_eq!(sales_with(dir, request_id), 1, "{context}");
    assert_eq!(count(&ledger, "SELECT COUNT(*) FROM sales"), 1, "{context}");
    assert_eq!(
        count(
            &ledger,
            &format!(
                "SELECT COUNT(*) FROM sales WHERE request_id='{request_id}' \
                 AND parked_order_id='park-bosna' AND total_cents=490"
            )
        ),
        1,
        "{context}"
    );
    assert_eq!(
        count(
            &ledger,
            "SELECT COUNT(*) FROM payments WHERE method='card' AND confirmed=1 AND amount_cents=490"
        ),
        1,
        "{context}"
    );
    assert_eq!(parked_ids(dir), vec!["park-ayran".to_string()], "{context}");
}

/// Unterbrochene, extern bereits bestätigte Kartenzahlung einer geparkten
/// Bosna: Abbruch an jeder Commit-Grenze, danach mehrere Neustarts. Der
/// Abschluss braucht nach gespeicherter Bestätigung keine neue
/// Terminalbestätigung, behält Buchungs- und Park-ID und bucht genau einmal.
#[test]
fn parked_bosna_card_payment_resumes_once_across_crashes_and_restarts() {
    let base = Directory::new();
    let request = parked_card_request("bosna-karte");
    let booked = planned(&request);
    let mut covered = std::collections::BTreeSet::new();
    for n in 1.. {
        let dir = base.0.join(format!("park-abbruch-{n}"));
        let register = Register::default();
        register.recover(&dir).unwrap();
        ensure_shift(&register, &dir);
        park_bosna_and_ayran(&register, &dir);
        let (point, seen) = crash_at(n, || {
            register.reserve(&dir, request.clone(), None).unwrap();
            register.confirm_card(&dir, "bosna-karte").unwrap();
            register.save(booked.clone(), None).unwrap();
        });
        drop(register);
        let Some(point) = point else {
            assert_one_parked_card_sale(&dir, "bosna-karte", "ohne Abbruch");
            break;
        };
        covered.insert(point);
        let context = format!("Abbruch {n} bei {point}");
        let card_committed = seen.contains(&"karte-bestaetigt");
        // Wiederholte Neustarts vor dem Abschluss ändern nichts.
        let mut open = None;
        for restart in 0..3 {
            let register = Register::default();
            open = register
                .recover(&dir)
                .unwrap_or_else(|e| panic!("{context}, Neustart {restart}: {e}"));
            if open.as_ref().is_some_and(|c| c.result.is_none()) {
                assert_eq!(sales_with(&dir, "bosna-karte"), 0, "{context}");
                assert_eq!(parked_ids(&dir).len(), 2, "{context}");
            }
        }
        let register = Register::default();
        register.recover(&dir).unwrap();
        let result = match open {
            None => {
                assert!(!seen.contains(&"reserviert"), "{context}");
                register.reserve(&dir, request.clone(), None).unwrap();
                register.confirm_card(&dir, "bosna-karte").unwrap();
                register.save(booked.clone(), None).unwrap()
            }
            Some(c) if c.reserved => {
                assert_eq!(c.request, request, "{context}");
                assert_eq!(c.request.parked_order_id.as_deref(), Some("park-bosna"));
                assert_eq!(c.card_confirmed, card_committed, "{context}");
                if !c.card_confirmed {
                    // Ohne gespeicherte Bestätigung bleibt der Abschluss gesperrt.
                    assert!(register.save(booked.clone(), None).is_err(), "{context}");
                    assert_eq!(sales_with(&dir, "bosna-karte"), 0, "{context}");
                    // Erst die Terminalbestätigung dieser Zahlung gibt sie frei.
                    register.recover(&dir).unwrap();
                    register.confirm_card(&dir, "bosna-karte").unwrap();
                }
                register.save(booked.clone(), None).unwrap()
            }
            Some(c) => {
                // Vorbereiteter Vorgang: ohne neue Reservierung fortsetzen.
                assert_eq!(c.request, booked, "{context}");
                assert!(card_committed, "{context}");
                assert!(
                    register.reserve(&dir, request.clone(), None).is_err(),
                    "{context}"
                );
                let result = register.save(booked.clone(), None).unwrap();
                if let Some(earlier) = c.result {
                    assert_eq!(earlier, result, "{context}");
                }
                result
            }
        };
        assert_eq!(result.request_id, "bosna-karte", "{context}");
        assert_eq!(result.total_cents, 490, "{context}");
        assert_eq!(result.change_cents, 0, "{context}");
        assert_one_parked_card_sale(&dir, "bosna-karte", &context);
        assert_settled(&dir, &context);
        drop(register);
        // Wiederholte Neustarts nach dem Verkauf: gleiches Ergebnis, keine neue Buchung.
        for restart in 0..3 {
            let register = Register::default();
            let again = register.recover(&dir).unwrap().unwrap();
            assert_eq!(again.result, Some(result.clone()), "{context}, {restart}");
            assert_eq!(register.save(booked.clone(), None).unwrap(), result);
            assert_one_parked_card_sale(&dir, "bosna-karte", &context);
            assert_settled(&dir, &context);
        }
    }
    for expected in [
        "reserviert",
        "karte-bestaetigt",
        "verkauf-vorbereitet",
        "verkauf-gespeichert",
        "verankert",
    ] {
        assert!(covered.contains(expected), "{expected}: {covered:?}");
    }
}

/// Eine Reservierung ohne `parkedOrderId` wird vor der Buchung gesperrt,
/// auch über Neustarts. Erst die unveränderte Reservierung wird mit der
/// bereits gespeicherten Kartenbestätigung genau einmal gebucht.
#[test]
fn reservation_without_parked_reference_is_blocked_before_booking() {
    let dir = Directory::new();
    let request = parked_card_request("ohne-park");
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    ensure_shift(&register, &dir.0);
    park_bosna_and_ayran(&register, &dir.0);
    register.reserve(&dir.0, request.clone(), None).unwrap();
    register.confirm_card(&dir.0, "ohne-park").unwrap();
    drop(register);
    let original = Connection::open(dir.0.join("checkout.sqlite3"))
        .unwrap()
        .query_row("SELECT request FROM reservation WHERE slot=1", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap();

    for damage in [
        "json_remove(request, '$.parkedOrderId')",
        "json_set(request, '$.parkedOrderId', '')",
        "json_set(request, '$.parkedOrderId', 7)",
        "json_remove(request, '$.lines[0].lineId')",
        "json_remove(request, '$.payments[0].amountCents')",
        "json_set(request, '$.payments[0].amountCents', 4.9)",
    ] {
        edit_journal(&dir.0, "reservation", damage);
        for restart in 0..2 {
            let register = Register::default();
            assert_eq!(
                register.recover(&dir.0).unwrap_err(),
                UNKNOWN,
                "{damage}, Neustart {restart}"
            );
            assert!(register.save(planned(&request), None).is_err(), "{damage}");
            assert!(register.confirm_card(&dir.0, "ohne-park").is_err());
            assert!(register.release(&dir.0, "ohne-park").is_err());
        }
        assert_eq!(sales_with(&dir.0, "ohne-park"), 0, "{damage}");
        assert_eq!(parked_ids(&dir.0).len(), 2, "{damage}");
        edit_journal(&dir.0, "reservation", &format!("'{original}'"));
    }

    // Unverändert: Bestätigung bleibt erhalten, genau ein Verkauf.
    let register = Register::default();
    let open = register.recover(&dir.0).unwrap().unwrap();
    assert!(open.reserved && open.card_confirmed);
    let result = register.save(planned(&request), None).unwrap();
    assert_eq!(result.total_cents, 490);
    drop(register);
    let register = Register::default();
    assert_eq!(
        register.recover(&dir.0).unwrap().unwrap().result,
        Some(result)
    );
    assert_one_parked_card_sale(&dir.0, "ohne-park", "nach Reparatur");
}

/// Ausdrücklich gespeichertes `null` ist eine gültige Reservierung ohne
/// Parkbestellung. Sie wird mit gespeicherter Bestätigung gebucht und
/// lässt alle Parkbestellungen unberührt.
#[test]
fn explicit_null_parked_reference_is_resumed_exactly_once() {
    let dir = Directory::new();
    let request = card_request("ohne-parkbezug");
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    ensure_shift(&register, &dir.0);
    park_bosna_and_ayran(&register, &dir.0);
    register.reserve(&dir.0, request.clone(), None).unwrap();
    register.confirm_card(&dir.0, "ohne-parkbezug").unwrap();
    drop(register);
    let stored: Value = serde_json::from_str(
        &Connection::open(dir.0.join("checkout.sqlite3"))
            .unwrap()
            .query_row("SELECT request FROM reservation WHERE slot=1", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
    )
    .unwrap();
    assert_eq!(stored["parkedOrderId"], Value::Null);
    let mut result = None;
    for restart in 0..3 {
        let register = Register::default();
        let open = register.recover(&dir.0).unwrap().unwrap();
        assert_eq!(open.reserved, restart == 0);
        assert_eq!(open.card_confirmed, restart == 0);
        assert_eq!(open.request.parked_order_id, None);
        let saved = register.save(planned(&request), None).unwrap();
        if let Some(first) = &result {
            assert_eq!(first, &saved, "Neustart {restart}");
        }
        result = Some(saved);
        assert_eq!(sales_with(&dir.0, "ohne-parkbezug"), 1);
        assert_eq!(parked_ids(&dir.0).len(), 2);
    }
}

/// Vorbereiteter Vorgang (Journal geschrieben, Verkauf noch offen): ohne
/// `parkedOrderId` gesperrt; unverändert und als Altzahlung ohne
/// `tipCents` ohne neue Reservierung und ohne neue Kartenbestätigung genau
/// einmal abgeschlossen.
#[test]
fn prepared_parked_bosna_without_reference_is_blocked_and_legacy_form_resumes() {
    let base = Directory::new();
    for legacy in [false, true] {
        let dir = base.0.join(if legacy { "alt" } else { "neu" });
        let request = parked_card_request("vorbereitet");
        let booked = planned(&request);
        let register = Register::default();
        register.recover(&dir).unwrap();
        ensure_shift(&register, &dir);
        park_bosna_and_ayran(&register, &dir);
        register.reserve(&dir, request.clone(), None).unwrap();
        register.confirm_card(&dir, "vorbereitet").unwrap();
        // Abbruch direkt nach dem Vorbereiten, vor der Verkaufsdatei.
        let mut seen = Vec::new();
        for n in 1.. {
            let (point, passed) = crash_at(n, || {
                register.save(booked.clone(), None).unwrap();
            });
            assert!(point.is_some());
            if point == Some("verkauf-vorbereitet") {
                seen = passed;
                break;
            }
            register.recover(&dir).unwrap();
        }
        assert!(seen.contains(&"verkauf-vorbereitet"));
        drop(register);
        assert_eq!(sales_with(&dir, "vorbereitet"), 0);

        edit_journal(&dir, "checkout", "json_remove(request, '$.parkedOrderId')");
        let register = Register::default();
        assert_eq!(register.recover(&dir).unwrap_err(), UNKNOWN);
        assert!(register.save(booked.clone(), None).is_err());
        drop(register);
        assert_eq!(sales_with(&dir, "vorbereitet"), 0);
        assert_eq!(parked_ids(&dir).len(), 2);
        edit_journal(
            &dir,
            "checkout",
            "json_set(request, '$.parkedOrderId', 'park-bosna')",
        );
        if legacy {
            edit_journal(
                &dir,
                "checkout",
                "json_remove(request, '$.payments[0].tipCents')",
            );
        }

        for restart in 0..3 {
            let register = Register::default();
            let open = register.recover(&dir).unwrap().unwrap();
            assert!(!open.reserved, "{legacy} {restart}");
            assert_eq!(open.request, booked, "{legacy} {restart}");
            assert_eq!(open.request.parked_order_id.as_deref(), Some("park-bosna"));
            // Keine neue Reservierung und keine neue Kartenbestätigung nötig.
            assert!(register.reserve(&dir, request.clone(), None).is_err());
            assert!(register.confirm_card(&dir, "vorbereitet").is_err());
            let result = register.save(booked.clone(), None).unwrap();
            assert_eq!(result.total_cents, 490);
            assert_one_parked_card_sale(&dir, "vorbereitet", &format!("{legacy} {restart}"));
            assert_settled(&dir, &format!("{legacy} {restart}"));
        }
    }
}

#[test]
fn card_pin_requires_writable_register_before_any_card_contact() {
    use crate::store::test_card_activity;
    use rksv_signer::simulator::SIMULATOR_DEFAULT_PIN;
    let base = Directory::new();
    let live = base.0.join("live");
    let reg = Register::default();
    commission(&reg, &live);
    let backup = base.0.join("backup");
    reg.backup(&live, &backup).unwrap();
    let qr = last_qr(&reg, &live);
    drop(reg);

    let check = |register: &Register, dir: &Path, expected: &str| {
        let before = test_card_activity();
        let identity = register.backup_identity(dir).unwrap();
        for candidate in ["781036", SIMULATOR_DEFAULT_PIN] {
            assert_eq!(
                register
                    .save_card_pin(dir, candidate.to_string().into())
                    .unwrap_err(),
                expected
            );
            assert_eq!(test_card_activity(), before);
            assert_eq!(register.backup_identity(dir).unwrap(), identity);
        }
    };
    let trial = Register::default();
    trial.recover_trial(&backup).unwrap();
    check(&trial, &backup, control::TRIAL);
    drop(trial);

    let target = base.0.join("transfer");
    copy_pair(&backup, &target);
    let transfer = Register::default();
    transfer.recover(&target).unwrap();
    check(&transfer, &target, control::HOLD_TRANSFER);

    fs::remove_file(live.join(control::FILE)).unwrap();
    let lost = Register::default();
    lost.recover(&live).unwrap();
    check(&lost, &live, control::HOLD_LOST);
    lost.accept_restore(&live, ContinuityEvidence::LastReceipt { qr_code: qr })
        .unwrap();
    let before = test_card_activity();
    assert!(
        lost.save_card_pin(&live, SIMULATOR_DEFAULT_PIN.to_string().into())
            .unwrap()
            .configured
    );
    assert!(test_card_activity().1 > before.1);
}

#[test]
fn missing_session_pin_stops_new_payments_until_reentry_or_recorded_outage() {
    use crate::store::{test_card_activity, test_without_pin};
    use rksv_signer::simulator::SIMULATOR_DEFAULT_PIN;
    let dir = Directory::new();
    let path = &dir.0;
    let register = Register::default();
    commission(&register, path);
    ensure_shift(&register, path);
    drop(register);
    test_without_pin();
    let register = Register::default();
    register.recover(path).unwrap();
    let before = test_card_activity();
    let status = || send(&register, path, json!({"action":"status"}));
    assert_eq!(status()["cardPin"]["configured"], false);
    let mut req = bosna("erste");
    req.payments[0].confirmed = false;
    assert!(register
        .reserve(path, req, None)
        .unwrap_err()
        .contains("Karten-PIN"));
    assert!(register.recover(path).unwrap().is_none());
    assert_eq!(status()["lastReceipt"]["receiptNumber"], "1");
    assert!(status()["outage"].is_null());
    assert_eq!(test_card_activity(), before);
    let enter = || {
        register
            .save_card_pin(path, SIMULATOR_DEFAULT_PIN.to_string().into())
            .unwrap()
    };
    assert!(enter().session_only);
    reserve_cash(&register, path, "erste", None);
    test_without_pin();
    // Bei bereits vorgemerkter Zahlung bleibt die erneute Eingabe möglich.
    assert!(enter().configured);
    register.save(bosna("erste"), None).unwrap();
    assert_eq!(status()["lastReceipt"]["signatureFailed"], false);
    test_without_pin();
    send(
        &register,
        path,
        json!({"action":"outage","reason":"Kartenleser defekt"}),
    );
    reserve_cash(&register, path, "zweite", Some("erste".into()));
    register.save(bosna("zweite"), None).unwrap();
    assert_eq!(status()["outage"]["unsignedReceipts"], 1);
}
