//! Sicherung einer in Betrieb genommenen RKSV-Kasse: Wiederherstellung in ein
//! getrenntes Verzeichnis, erneut gültiger DEP (unabhängig mit
//! `tests/rksv/rksv-pruefung.mjs` geprüft) und Manipulationsnachweis.
//! Karte (Simulator) und Schlüssel entstehen nur im Test-Thread bzw. im
//! temporären Verzeichnis.
use super::*;
use crate::store::{
    test_card, test_time, OpenShiftRequest, Payment, PaymentMethod, SaleLine, SaleRequest,
};
use serde_json::{json, Value};
use std::path::PathBuf;

/// Temporäres Verzeichnis, das beim Verlassen entfernt wird.
pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "imbuss-fiscal-backup-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        private_directory(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn send(reg: &Register, dir: &Path, data: Value) -> Value {
    reg.fiscal(dir, data.clone())
        .unwrap_or_else(|e| panic!("{data}: {e}"))
}

pub(super) fn special(kind: &str, id: &str) -> Value {
    json!({"action":"receipt","kind":kind,"requestId":id})
}

pub(super) fn today() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    rksv_core::vienna_local_time(ms).unwrap()[..10].to_string()
}

/// Registrierte Testkasse: Einrichtung, signierter Startbeleg, Meldung und
/// dokumentierte positive Startbelegprüfung. Liefert den Test-AES-Schlüssel.
pub(crate) fn commission(reg: &Register, dir: &Path) -> String {
    test_time(None);
    test_card(true);
    reg.recover(dir).unwrap();
    send(
        reg,
        dir,
        json!({"action":"configure","input":{"step":"business","registerId":"Sicherung-01",
            "business":{"name":"Imbuss Testbude","address":"Testgasse 1","taxNumber":"ATU12345678"}}}),
    );
    send(
        reg,
        dir,
        json!({"action":"configure","input":{"step":"signer","signerId":"atrust"}}),
    );
    send(reg, dir, json!({"action":"checkSigner"}));
    send(
        reg,
        dir,
        json!({"action":"configure","input":{"step":"aes"}}),
    );
    let key = send(reg, dir, json!({"action":"reveal"}))
        .as_str()
        .unwrap()
        .to_string();
    let start = send(reg, dir, special("start", "start"));
    assert_eq!(start["receiptNumber"], "1");
    let day = today();
    send(
        reg,
        dir,
        json!({"action":"register","input":{"registeredOn":day,"reference":"FinanzOnline Test"}}),
    );
    send(
        reg,
        dir,
        json!({"action":"verify","input":{"receipt":"start","receiptNumber":"1","checkedOn":day,
            "result":"ok","checkedBy":"Test","note":"BMF-Belegcheck positiv"}}),
    );
    assert_eq!(
        send(reg, dir, json!({"action":"status"}))["mode"],
        "production"
    );
    key
}

pub(super) fn bosna(id: &str) -> SaleRequest {
    let product = crate::catalog::product("bosna").unwrap();
    SaleRequest {
        employee_id: None,
        request_id: id.into(),
        lines: vec![SaleLine {
            bundle_id: None,
            bundle_instance: None,
            bundle_name: None,
            product_id: "bosna".into(),
            name: "Bosna".into(),
            unit_price_cents: product.unit_price_cents,
            quantity: 1,
            line_id: "b1".into(),
            extras: Vec::new(),
            note: String::new(),
            vat_rate: product.vat_rate,
        }],
        note: String::new(),
        discount_cents: 0,
        payments: vec![Payment {
            foreign: None,
            method: PaymentMethod::Cash,
            amount_cents: product.unit_price_cents,
            tendered_cents: product.unit_price_cents,
            tip_cents: 0,
            confirmed: true,
        }],
        parked_order_id: None,
    }
}

/// Barverkauf wie an der Kasse: Schicht, Vormerkung (mit Verweis auf den
/// zuletzt abgeschlossenen Vorgang), Abschluss.
pub(crate) fn sell(reg: &Register, dir: &Path, id: &str, previous: Option<&str>) -> i64 {
    if reg.get_shift(dir).unwrap().is_none() {
        reg.open_shift(
            dir,
            OpenShiftRequest {
                cash_counts: Default::default(),
                employee_id: None,
                request_id: format!("schicht-{id}"),
                opening_cents: 0,
            },
        )
        .unwrap();
    }
    let mut pending = bosna(id);
    pending.payments[0].confirmed = false;
    reg.reserve(dir, pending, previous.map(str::to_string))
        .unwrap_or_else(|e| panic!("{id}: {e}"));
    reg.save(bosna(id), None)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
        .sale_id
}

/// QR-Inhalt des zuletzt ausgegebenen Belegs (Kontinuitätsnachweis).
pub(super) fn last_qr(reg: &Register, dir: &Path) -> String {
    send(reg, dir, json!({"action":"status"}))["lastReceipt"]["qrPayload"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Übertragener RKSV-Bestand: erst gesperrt, nach Nachweis produktiv.
pub(super) fn accept_last(copy: &Register, target: &Path, qr: &str) {
    assert_eq!(
        copy.continuity(target).unwrap().hold,
        Some(crate::checkout::Hold::Transfer)
    );
    copy.accept_restore(
        target,
        crate::checkout::ContinuityEvidence::LastReceipt {
            qr_code: qr.to_string(),
        },
    )
    .unwrap();
}

fn stamp(t: SystemTime) -> u128 {
    t.duration_since(UNIX_EPOCH).unwrap().as_nanos()
}

fn sets(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir.join("sicherungen"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("stand-"))
        })
        .collect();
    found.sort();
    found
}

fn copy_set(from: &Path, to: &Path) {
    private_directory(to).unwrap();
    for name in ["demo.sqlite3", "checkout.sqlite3", "geprueft"] {
        if from.join(name).exists() {
            fs::copy(from.join(name), to.join(name)).unwrap();
        }
    }
}

/// Stellt das Datenbankpaar einer Sicherung in einem eigenen Verzeichnis wieder her.
pub(super) fn restore_pair(set: &Path, target: &Path) {
    private_directory(target).unwrap();
    for name in ["demo.sqlite3", "checkout.sqlite3"] {
        fs::copy(set.join(name), target.join(name)).unwrap();
    }
}

pub(super) fn fiscal_rows(dir: &Path) -> Vec<(i64, String, String)> {
    let db =
        Connection::open_with_flags(dir.join("demo.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let mut stmt = db
        .prepare("SELECT number, kind, receipt FROM fiscal_receipts ORDER BY number")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

/// Exportiert den DEP und prüft ihn mit dem unabhängigen Node-Prüfer
/// (DEP, separater Test-AES-Schlüssel, QR-Nutzdaten in Belegreihenfolge).
pub(super) fn export_and_check(
    reg: &Register,
    dir: &Path,
    aes: &str,
    work: &Path,
) -> (Value, String) {
    let export = send(reg, dir, json!({"action":"export"}));
    let dep_path = PathBuf::from(export["path"].as_str().unwrap());
    let codes: Vec<String> = fiscal_rows(dir)
        .into_iter()
        .map(|(_, _, raw)| {
            serde_json::from_str::<Value>(&raw).unwrap()["qrCode"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    private_directory(work).unwrap();
    let qr = work.join("qr.json");
    let key = work.join("test-aes.txt");
    fs::write(&qr, json!(codes).to_string()).unwrap();
    fs::write(&key, aes).unwrap();
    let checker = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/rksv/rksv-pruefung.mjs");
    let result = std::process::Command::new("node")
        .arg(checker)
        .arg("--dep")
        .arg(&dep_path)
        .arg("--aes-schluessel")
        .arg(&key)
        .arg("--qr")
        .arg(&qr)
        .output()
        .expect("Node.js für die unabhängige DEP-Prüfung");
    let stdout = String::from_utf8_lossy(&result.stdout).to_string();
    assert!(
        result.status.success(),
        "Node-Prüfer lehnt DEP ab:\n{stdout}\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(stdout.contains("Ergebnis: GÜLTIG"), "{stdout}");
    (export, fs::read_to_string(dep_path).unwrap())
}

/// Befund f-mxuz8gz4d5ya: Sicherung nach Inbetriebnahme mit Verkauf,
/// Signaturausfall und Sammelbeleg; Wiederherstellung in ein getrenntes
/// Verzeichnis mit gleichem Kettenzustand und erneut gültigem DEP.
#[test]
fn commissioned_register_backup_restores_chain_and_valid_dep() {
    let live = Temp::new("live");
    let restored_dir = Temp::new("restored");
    let dir = &live.0;
    let reg = Register::default();
    let aes = commission(&reg, dir);
    let first = sell(&reg, dir, "verkauf-1", None);
    test_card(false);
    let offline = sell(&reg, dir, "verkauf-ausfall", Some("verkauf-1"));
    assert_eq!(
        send(&reg, dir, json!({"action":"status"}))["outage"]["unsignedReceipts"],
        1
    );
    test_card(true);
    let collective = send(&reg, dir, special("collective", "sammel"));
    assert_eq!(collective["receiptNumber"], "4");
    let last = sell(&reg, dir, "verkauf-2", Some("verkauf-ausfall"));
    let status = send(&reg, dir, json!({"action":"status"}));
    assert!(status["outage"].is_null());
    assert_eq!(status["lastReceipt"]["receiptNumber"], "5");

    let now = SystemTime::now();
    let result = maintain_at(&reg, dir, now).unwrap();
    assert!(!result.failed && !result.overdue && !result.cleanup_failed);
    let set = dir
        .join("sicherungen")
        .join(format!("stand-{}", stamp(now)));
    let (_, generation) = reg.backup_identity(dir).unwrap();
    assert_eq!(verify_backup(&set).unwrap(), generation);
    // Gleicher Stand gilt beim nächsten Lauf als aktuell, ohne neue Sicherung.
    let again = maintain_at(&reg, dir, now + Duration::from_secs(1)).unwrap();
    assert!(!again.failed && !again.overdue);
    assert_eq!(sets(dir), vec![set.clone()]);

    let target = restored_dir.0.join("kasse");
    restore_pair(&set, &target);
    let copy = Register::default();
    copy.recover(&target).unwrap();
    accept_last(&copy, &target, &last_qr(&reg, dir));
    // Kettenzustand, Umsatzzähler, Status und Belege stimmen überein.
    assert_eq!(fiscal_rows(&target), fiscal_rows(dir));
    assert_eq!(
        send(&copy, &target, json!({"action":"status"})),
        send(&reg, dir, json!({"action":"status"}))
    );
    for id in [first, offline, last] {
        assert_eq!(
            copy.get_receipt(&target, id).unwrap(),
            reg.get_receipt(dir, id).unwrap()
        );
    }
    let failed = copy.get_receipt(&target, offline).unwrap().fiscal.unwrap();
    assert_eq!(failed["signatureFailed"], true);
    let turnover = |d: &Path| {
        let rows = fiscal_rows(d);
        let raw = &rows.last().unwrap().2;
        serde_json::from_str::<Value>(raw).unwrap()["nextState"]["turnoverCents"].clone()
    };
    assert_eq!(turnover(&target), turnover(dir));
    assert_eq!(
        turnover(&target),
        json!(3 * crate::catalog::product("bosna").unwrap().unit_price_cents)
    );

    // Beide Exporte sind unabhängig gültig und inhaltsgleich.
    let (export, restored_dep) =
        export_and_check(&copy, &target, &aes, &restored_dir.0.join("pruefung"));
    assert_eq!(export["receiptCount"], 5);
    let (_, live_dep) = export_and_check(&reg, dir, &aes, &live.0.join("pruefung"));
    assert_eq!(restored_dep, live_dep);

    // Die wiederhergestellte Kasse arbeitet mit derselben Kette weiter.
    sell(&copy, &target, "nach-wiederherstellung", Some("verkauf-2"));
    let (export, _) = export_and_check(&copy, &target, &aes, &restored_dir.0.join("pruefung-2"));
    assert_eq!(export["receiptCount"], 6);
    drop(copy);
    drop(reg);
}

/// Sicherung während eines laufenden Signaturausfalls: die Kopie übernimmt den
/// Ausfall; erst der signierte Sammelbeleg in der wiederhergestellten Kasse
/// beendet ihn, danach ist der DEP gültig.
#[test]
fn backup_during_outage_restores_outage_and_recovers_with_collective_receipt() {
    let live = Temp::new("outage-live");
    let restored_dir = Temp::new("outage-restored");
    let dir = &live.0;
    let reg = Register::default();
    let aes = commission(&reg, dir);
    sell(&reg, dir, "vorher", None);
    test_card(false);
    let offline = sell(&reg, dir, "im-ausfall", Some("vorher"));
    let now = SystemTime::now();
    let result = maintain_at(&reg, dir, now).unwrap();
    assert!(!result.failed && !result.overdue);
    let set = dir
        .join("sicherungen")
        .join(format!("stand-{}", stamp(now)));
    assert!(verify_backup(&set).is_ok());
    let qr = last_qr(&reg, dir);
    drop(reg);

    let target = restored_dir.0.join("kasse");
    restore_pair(&set, &target);
    let copy = Register::default();
    copy.recover(&target).unwrap();
    accept_last(&copy, &target, &qr);
    let status = send(&copy, &target, json!({"action":"status"}));
    assert_eq!(status["outage"]["unsignedReceipts"], 1);
    assert_eq!(
        copy.get_receipt(&target, offline).unwrap().fiscal.unwrap()["signatureFailed"],
        true
    );
    // Ohne Karte kein Sammelbeleg und kein Ersatzwert.
    assert!(copy
        .fiscal(&target, special("collective", "sammel"))
        .is_err());
    test_card(true);
    let collective = send(&copy, &target, special("collective", "sammel"));
    assert_eq!(collective["receiptNumber"], "4");
    assert!(send(&copy, &target, json!({"action":"status"}))["outage"].is_null());
    let (export, _) = export_and_check(&copy, &target, &aes, &restored_dir.0.join("pruefung"));
    assert_eq!(export["receiptCount"], 4);
    drop(copy);
}

/// Verändert einen gespeicherten Fiskalbeleg der Kopie. Der Schutztrigger wird
/// danach unverändert wieder angelegt, damit sich nur der Beleginhalt unterscheidet.
fn tamper(set: &Path, update: Option<&str>) {
    let db = Connection::open(set.join("demo.sqlite3")).unwrap();
    let trigger: String = db
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='trigger' AND name='fiscal_no_update'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    db.execute_batch("DROP TRIGGER fiscal_no_update").unwrap();
    if let Some(update) = update {
        assert_eq!(db.execute(update, []).unwrap(), 1);
    }
    db.execute_batch(&trigger).unwrap();
}

/// Befund f-mxuz8gz4d5ya: Eine Sicherung mit manipuliertem `fiscal_receipts`
/// wird von `verify_backup` und `trial_restore` abgelehnt; `maintain_at`
/// behandelt sie weder als aktuell noch als Ersatz und unterscheidet
/// fehlgeschlagene von erfolgreicher Neuerstellung.
#[test]
fn tampered_fiscal_receipt_backup_is_rejected_everywhere() {
    let live = Temp::new("tamper-live");
    let scratch = Temp::new("tamper-copies");
    let dir = &live.0;
    let reg = Register::default();
    commission(&reg, dir);
    sell(&reg, dir, "verkauf", None);
    let start = SystemTime::now();
    assert!(!maintain_at(&reg, dir, start).unwrap().failed);
    let original = dir
        .join("sicherungen")
        .join(format!("stand-{}", stamp(start)));
    let (_, generation) = reg.backup_identity(dir).unwrap();

    // Kontrolle: Trigger neu anlegen ohne Inhaltsänderung bleibt gültig.
    let control = scratch.0.join("kontrolle");
    copy_set(&original, &control);
    tamper(&control, None);
    assert_eq!(verify_backup(&control).unwrap(), generation);
    trial_restore(&control, &scratch.0.join("kontrolle-probe")).unwrap();

    let changes = [
        // QR-Inhalt des Verkaufsbelegs
        "UPDATE fiscal_receipts SET receipt=json_set(receipt,'$.qrCode',json_extract(receipt,'$.qrCode')||'X') WHERE number=2",
        // Betrag im Normalsatz
        "UPDATE fiscal_receipts SET receipt=json_set(receipt,'$.amounts.reduced1Cents',json_extract(receipt,'$.amounts.reduced1Cents')+100,'$.amounts.normalCents',json_extract(receipt,'$.amounts.normalCents')+1) WHERE number=2",
        // Ausfallkennzeichen statt Signatur
        "UPDATE fiscal_receipts SET receipt=json_set(receipt,'$.signed',json('false')) WHERE number=1",
        // Folgezustand (Umsatzzähler)
        "UPDATE fiscal_receipts SET receipt=json_set(receipt,'$.nextState.turnoverCents',1) WHERE number=2",
    ];
    let mut tampered = PathBuf::new();
    for (i, change) in changes.iter().enumerate() {
        let copy = scratch.0.join(format!("manipuliert-{i}"));
        copy_set(&original, &copy);
        tamper(&copy, Some(change));
        assert!(verify_backup(&copy).is_err(), "verify_backup: {change}");
        assert!(
            trial_restore(&copy, &scratch.0.join(format!("probe-{i}"))).is_err(),
            "trial_restore: {change}"
        );
        tampered = copy;
    }

    // Die manipulierte Kopie ersetzt die einzige echte Sicherung (gleiche
    // Generation, passende Prüfmarke, innerhalb der Frist).
    let root = dir.join("sicherungen");
    fs::remove_dir_all(&original).unwrap();
    let fake_at = start + Duration::from_secs(10);
    let fake = root.join(format!("stand-{}", stamp(fake_at)));
    copy_set(&tampered, &fake);
    fs::write(
        fake.join("geprueft"),
        format!("{} {generation}", stamp(fake_at)),
    )
    .unwrap();
    assert!(verify_backup(&fake).is_err());

    // Schreibfehler: keine neue Sicherung möglich → fehlgeschlagen und überfällig,
    // die manipulierte Kopie unterdrückt die Warnung nicht.
    let blocked_at = fake_at + Duration::from_secs(1);
    let blocker = root.join(format!(".neu-{}", stamp(blocked_at)));
    File::create(&blocker).unwrap();
    let status = maintain_at(&reg, dir, blocked_at).unwrap();
    assert!(status.failed && status.overdue, "{status:?}");
    assert_eq!(sets(dir), vec![fake.clone()]);
    fs::remove_file(&blocker).unwrap();

    // Erfolgreiche Neuerstellung: geprüfter Ersatz, als nachgeholt gemeldet.
    let fixed_at = blocked_at + Duration::from_secs(1);
    let status = maintain_at(&reg, dir, fixed_at).unwrap();
    assert!(!status.failed && status.overdue, "{status:?}");
    let fresh = root.join(format!("stand-{}", stamp(fixed_at)));
    assert_eq!(verify_backup(&fresh).unwrap(), generation);
    trial_restore(&fresh, &scratch.0.join("probe-neu")).unwrap();
    // Danach ist der neue Stand aktuell; die manipulierte Kopie bleibt abgelehnt.
    let status = maintain_at(&reg, dir, fixed_at + Duration::from_secs(1)).unwrap();
    assert!(!status.failed && !status.overdue, "{status:?}");
    assert_eq!(sets(dir), vec![fake.clone(), fresh]);
    assert!(verify_backup(&fake).is_err());
    drop(reg);
}

#[test]
fn card_pin_uses_no_ledger_transaction_or_event() {
    use zeroize::Zeroizing;
    let live = Temp::new("card-pin");
    let dir = &live.0;
    let reg = Register::default();
    commission(&reg, dir);
    let status = || send(&reg, dir, json!({"action":"status"}));
    let before = status();
    let identity = reg.backup_identity(dir).unwrap();
    let db =
        Connection::open_with_flags(dir.join("demo.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let events = || {
        db.query_row("SELECT COUNT(*) FROM fiscal_events", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    };
    let count = events();
    let wrong = "781036";
    for _ in 0..2 {
        let message = reg
            .save_card_pin(dir, Zeroizing::new(wrong.into()))
            .unwrap_err();
        assert!(message.contains("2 Versuche") && !message.contains(wrong));
        assert_eq!(before, status());
    }
    let result = reg
        .save_card_pin(
            dir,
            Zeroizing::new(rksv_signer::simulator::SIMULATOR_DEFAULT_PIN.into()),
        )
        .unwrap();
    assert_eq!(
        json!(result),
        json!({"configured": true, "sessionOnly": false})
    );
    assert_eq!(status(), before);
    assert_eq!(events(), count);
    assert_eq!(reg.backup_identity(dir).unwrap(), identity);

    // Ein versehentlich falsch verdrahteter Aufruf darf ebenfalls nie im Journal landen.
    for request in [
        json!({"action":"outage","reason":"Test","pin":wrong}),
        json!({"action":"outage","reason":"Test","input":{"cardPin":wrong}}),
    ] {
        let err = reg.fiscal(dir, request).unwrap_err();
        assert!(err.contains("PIN-Einrichtung") && !err.contains(wrong));
    }
    assert_eq!(events(), count);
    assert_eq!(status(), before);
}
