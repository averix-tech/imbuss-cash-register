//! Regressionen zu fremder Verkaufsbestätigung und unvollständigem
//! Datenbankpaar: Kein fremder Abschluss meldet Erfolg oder verdrängt einen
//! offenen Vorgang, und ein beschädigter Bestand wird nie neu angelegt.
use super::*;

const LEDGER: &str = "demo.sqlite3";
const JOURNAL: &str = "checkout.sqlite3";

/// Inhalt aller Kassendateien, um jeden Schreibzugriff nachzuweisen.
fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.file_type().unwrap().is_file())
        .map(|e| e.file_name().into_string().unwrap())
        .filter(|name| name != "register.lock")
        .map(|name| {
            let raw = fs::read(dir.join(&name)).unwrap();
            (name, raw)
        })
        .collect();
    files.sort();
    files
}

fn sales(dir: &Path) -> i64 {
    count(&dir.join(LEDGER), "SELECT COUNT(*) FROM sales")
}

/// Kasse mit einem gebuchten Verkauf, sauber geschlossen (kein WAL-Rest).
fn booked_register(dir: &Path) -> SaleResult {
    let register = Register::default();
    register.recover(dir).unwrap();
    reserve_cash(&register, dir, "eins", None);
    let sale = register.save(bosna("eins"), None).unwrap();
    drop(register);
    sale
}

#[test]
fn legitimate_empty_first_install_opens_productive() {
    let temp = Directory::new();
    let dir = temp.0.join("neu");
    let register = Register::default();
    assert!(register.recover(&dir).unwrap().is_none());
    for name in [LEDGER, JOURNAL, control::FILE, control::MARKER] {
        assert!(dir.join(name).is_file(), "{name}");
    }
    let continuity = register.continuity(&dir).unwrap();
    assert_eq!(continuity.mode, ContinuityMode::Productive);
    assert_eq!(continuity.hold, None);
    drop(register);
    // Zweiter Start derselben leeren Installation bleibt unverändert nutzbar.
    let register = Register::default();
    assert!(register.recover(&dir).unwrap().is_none());
    reserve_cash(&register, &dir, "erst", None);
    register.save(bosna("erst"), None).unwrap();
    assert_eq!(sales(&dir), 1);
}

#[test]
fn missing_ledger_or_journal_is_never_recreated() {
    let dir = Directory::new();
    booked_register(&dir.0);
    for name in [LEDGER, JOURNAL] {
        let file = dir.0.join(name);
        let aside = dir.0.join("beiseite");
        fs::rename(&file, &aside).unwrap();
        let before = snapshot(&dir.0);
        assert_eq!(
            Register::default().recover(&dir.0).unwrap_err(),
            PAIR,
            "{name}"
        );
        assert!(!file.exists(), "{name} wurde neu angelegt");
        assert_eq!(snapshot(&dir.0), before, "{name}: Bestand verändert");
        // Auch eine geleerte Datei zählt als fehlend.
        File::create(&file).unwrap();
        assert_eq!(
            Register::default().recover(&dir.0).unwrap_err(),
            PAIR,
            "{name}"
        );
        assert_eq!(fs::metadata(&file).unwrap().len(), 0, "{name}");
        fs::remove_file(&file).unwrap();
        fs::rename(&aside, &file).unwrap();
    }
    let open = Register::default().recover(&dir.0).unwrap().unwrap();
    assert_eq!(open.request, bosna("eins"));
    assert_eq!(sales(&dir.0), 1);
}

#[test]
fn swapped_ledger_and_journal_are_blocked_without_writing() {
    let dir = Directory::new();
    let sale = booked_register(&dir.0);
    let (ledger, journal) = (dir.0.join(LEDGER), dir.0.join(JOURNAL));
    let aside = dir.0.join("tausch");
    fs::rename(&ledger, &aside).unwrap();
    fs::rename(&journal, &ledger).unwrap();
    fs::rename(&aside, &journal).unwrap();
    let before = snapshot(&dir.0);
    assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
    assert_eq!(
        snapshot(&dir.0),
        before,
        "vertauschte Dateien wurden verändert"
    );
    // Zurückgetauscht ist der ursprüngliche Stand unversehrt.
    fs::rename(&ledger, &aside).unwrap();
    fs::rename(&journal, &ledger).unwrap();
    fs::rename(&aside, &journal).unwrap();
    let open = Register::default().recover(&dir.0).unwrap().unwrap();
    assert_eq!(open.result, Some(sale));
    assert_eq!(sales(&dir.0), 1);
}

#[test]
fn swapped_files_stay_blocked_with_legacy_marker_and_without_control() {
    // Einrichtung aus der Zeit vor dem Kontrollstand: leere Marke, kein Kontrollstand.
    let dir = Directory::new();
    booked_register(&dir.0);
    fs::write(dir.0.join(control::MARKER), b"").unwrap();
    fs::remove_file(dir.0.join(control::FILE)).unwrap();
    let (ledger, journal) = (dir.0.join(LEDGER), dir.0.join(JOURNAL));
    let aside = dir.0.join("tausch");
    fs::rename(&ledger, &aside).unwrap();
    fs::rename(&journal, &ledger).unwrap();
    fs::rename(&aside, &journal).unwrap();
    let before = snapshot(&dir.0);
    let register = Register::default();
    assert_eq!(register.recover(&dir.0).unwrap_err(), PAIR);
    assert!(register.save(bosna("eins"), None).is_err());
    assert_eq!(snapshot(&dir.0), before);
}

#[test]
fn duplicated_ledger_or_journal_is_blocked_without_writing() {
    let dir = Directory::new();
    booked_register(&dir.0);
    let (ledger, journal) = (dir.0.join(LEDGER), dir.0.join(JOURNAL));
    let original = dir.0.join("original");
    for (source, target) in [(&ledger, &journal), (&journal, &ledger)] {
        fs::copy(target, &original).unwrap();
        fs::copy(source, target).unwrap();
        let before = snapshot(&dir.0);
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        assert_eq!(snapshot(&dir.0), before);
        fs::rename(&original, target).unwrap();
    }
    assert!(Register::default().recover(&dir.0).unwrap().is_some());
}

#[test]
fn damaged_ledger_file_is_not_replaced() {
    let dir = Directory::new();
    booked_register(&dir.0);
    let ledger = dir.0.join(LEDGER);
    let mut raw = fs::read(&ledger).unwrap();
    raw[..16].copy_from_slice(b"kein sqlite!!!!\0");
    fs::write(&ledger, &raw).unwrap();
    let before = snapshot(&dir.0);
    assert!(Register::default().recover(&dir.0).is_err());
    assert_eq!(snapshot(&dir.0), before);
}

#[test]
fn remaining_control_state_blocks_a_fresh_pair() {
    let dir = Directory::new();
    booked_register(&dir.0);
    for name in [LEDGER, JOURNAL, control::MARKER] {
        fs::remove_file(dir.0.join(name)).unwrap();
    }
    for name in ["demo.sqlite3-wal", "demo.sqlite3-shm"] {
        let _ = fs::remove_file(dir.0.join(name));
    }
    let control_before = fs::read(dir.0.join(control::FILE)).unwrap();
    let register = Register::default();
    assert_eq!(register.recover(&dir.0).unwrap_err(), PAIR);
    assert!(!dir.0.join(LEDGER).exists() && !dir.0.join(JOURNAL).exists());
    assert_eq!(fs::read(dir.0.join(control::FILE)).unwrap(), control_before);
    assert!(register.reserve(&dir.0, card_request("neu"), None).is_err());
    // Auch ein fremdes, leeres Paar an derselben Stelle wird nicht übernommen.
    let other = dir.0.join("leer");
    drop(register);
    Register::default().recover(&other).unwrap();
    fs::copy(other.join(LEDGER), dir.0.join(LEDGER)).unwrap();
    fs::copy(other.join(JOURNAL), dir.0.join(JOURNAL)).unwrap();
    assert_eq!(
        Register::default().recover(&dir.0).unwrap_err(),
        control::FOREIGN
    );
    assert_eq!(fs::read(dir.0.join(control::FILE)).unwrap(), control_before);
}

#[test]
fn foreign_confirmation_neither_succeeds_nor_displaces_open_payment() {
    let dir = Directory::new();
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    ensure_shift(&register, &dir.0);
    let mut split = bosna("offen");
    split.payments = vec![
        Payment {
            foreign: None,
            method: PaymentMethod::Cash,
            amount_cents: 200,
            tendered_cents: 200,
            tip_cents: 0,
            confirmed: false,
        },
        Payment {
            foreign: None,
            method: PaymentMethod::Card,
            amount_cents: 290,
            tendered_cents: 290,
            tip_cents: 0,
            confirmed: false,
        },
    ];
    register.reserve(&dir.0, split.clone(), None).unwrap();
    register.confirm_card(&dir.0, "offen").unwrap();

    let mut other_id = planned(&split);
    other_id.request_id = "fremd".into();
    let mut other_parts = planned(&split);
    other_parts.payments[0].amount_cents = 290;
    other_parts.payments[1].amount_cents = 200;
    let mut card_only = planned(&split);
    card_only.payments = vec![Payment {
        foreign: None,
        method: PaymentMethod::Card,
        amount_cents: 490,
        tendered_cents: 490,
        tip_cents: 0,
        confirmed: true,
    }];
    for foreign in [other_id, other_parts, card_only, bosna("offen")] {
        assert!(register.save(foreign.clone(), None).is_err(), "{foreign:?}");
        assert_eq!(sales(&dir.0), 0);
        // Der offene Vorgang bleibt mit bestätigter Karte unverändert erhalten.
        let open = register.recover(&dir.0).unwrap().unwrap();
        assert!(open.reserved && open.card_confirmed);
        assert_eq!(open.request, split);
    }
    // Eine fremde Freigabe oder Kartenbestätigung verdrängt ihn ebenso wenig.
    assert!(register.release(&dir.0, "fremd").is_err());
    assert!(register.confirm_card(&dir.0, "fremd").is_err());
    assert!(register.reserve(&dir.0, card_request("neu"), None).is_err());
    assert!(register.recover(&dir.0).unwrap().unwrap().reserved);

    let sale = register.save(planned(&split), None).unwrap();
    assert_eq!(sale.request_id, "offen");
    assert_eq!(sales(&dir.0), 1);
}

#[test]
fn mismatching_replay_of_booked_sale_reports_no_success() {
    let dir = Directory::new();
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    reserve_cash(&register, &dir.0, "gebucht", None);
    let sale = register.save(bosna("gebucht"), None).unwrap();

    let mut other_id = bosna("gebucht");
    other_id.request_id = "anders".into();
    let mut other_parts = bosna("gebucht");
    other_parts.payments[0].tendered_cents += 500;
    let mut card = bosna("gebucht");
    card.payments[0].method = PaymentMethod::Card;
    for foreign in [other_id, other_parts, card] {
        assert!(register.save(foreign.clone(), None).is_err(), "{foreign:?}");
        let open = register.recover(&dir.0).unwrap().unwrap();
        assert_eq!(open.request, bosna("gebucht"));
        assert_eq!(open.result, Some(sale.clone()));
        assert_eq!(sales(&dir.0), 1);
    }
}

#[test]
fn lost_ipc_response_is_answered_from_the_stored_sale() {
    let dir = Directory::new();
    let register = Register::default();
    register.recover(&dir.0).unwrap();
    reserve_cash(&register, &dir.0, "antwort", None);
    let sale = register.save(bosna("antwort"), None).unwrap();
    let generation = generations(&dir.0);
    // Die Oberfläche hat die Antwort nicht erhalten und fragt erneut.
    assert_eq!(register.save(bosna("antwort"), None).unwrap(), sale);
    assert_eq!(register.save(bosna("antwort"), None).unwrap(), sale);
    assert_eq!(generations(&dir.0), generation, "Wiederholung schrieb");
    assert_eq!(sales(&dir.0), 1);
    // Nach Neustart ebenso, und die Oberfläche erhält den Verkauf beim Abgleich.
    drop(register);
    let restarted = Register::default();
    let recovered = restarted.recover(&dir.0).unwrap().unwrap();
    assert_eq!(recovered.result, Some(sale.clone()));
    assert_eq!(restarted.save(bosna("antwort"), None).unwrap(), sale);
    assert_eq!(sales(&dir.0), 1);
    // Ein verspätetes Duplikat nach dem nächsten Verkauf bucht nichts und meldet keinen Erfolg.
    reserve_cash(&restarted, &dir.0, "danach", Some("antwort".into()));
    restarted.save(bosna("danach"), None).unwrap();
    assert!(restarted.save(bosna("antwort"), None).is_err());
    assert_eq!(sales(&dir.0), 2);
}

#[test]
fn file_roles_are_recognised_read_only_even_with_special_paths() {
    let temp = Directory::new();
    let dir = temp.0.join(if cfg!(windows) {
        "Kasse 100% #1"
    } else {
        "Kasse 100% #1?"
    });
    booked_register(&dir);
    let before = snapshot(&dir);
    assert_eq!(file_role(&dir.join(LEDGER)), FileRole::Ledger);
    assert_eq!(file_role(&dir.join(JOURNAL)), FileRole::Journal);
    assert_eq!(file_role(&dir.join("fehlt")), FileRole::Unknown);
    assert_eq!(snapshot(&dir), before);
}
