//! Geschützte Sicherungsdatei: Roundtrip einer in Betrieb genommenen
//! Testkasse, offene Vorgänge, falsches Passwort, beschädigte Dateien,
//! Schreibfehler und vorhandene Ziele.
use super::super::fiscal_tests::{
    accept_last, bosna, commission, export_and_check, fiscal_rows, last_qr, sell, send, Temp,
};
use super::*;
use crate::checkout::ContinuityMode;
use crate::store::{vienna_day_bounds, ParkedOrder};
use serde_json::json;

const PASSWORD: &str = "Bosna-mit-Senf-2026";

/// Alle Einträge eines Verzeichnisses (Namen), sortiert.
fn names(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

fn park(reg: &Register, dir: &Path) {
    reg.park_order(
        dir,
        ParkedOrder {
            id: "tisch-3".into(),
            name: "Tisch 3".into(),
            lines: bosna("p").lines,
            note: "ohne Zwiebel".into(),
            discount_cents: 0,
        },
    )
    .unwrap();
}

/// Lesbarer Gesamtstand einer Kasse für den Vergleich nach dem Roundtrip.
fn view(reg: &Register, dir: &Path) -> serde_json::Value {
    let mut reports = Vec::new();
    for day in reg.booking_days(dir).unwrap() {
        let (from, to) = vienna_day_bounds(&day).unwrap();
        reports.push(serde_json::to_value(reg.daily_report(dir, &from, &to).unwrap()).unwrap());
    }
    let sales = reg.list_sales(dir, None).unwrap();
    let receipts: Vec<_> = sales
        .sales
        .iter()
        .map(|s| serde_json::to_value(reg.get_receipt(dir, s.sale_id).unwrap()).unwrap())
        .collect();
    json!({
        "catalog": serde_json::to_value(reg.get_catalog(dir).unwrap()).unwrap(),
        "business": serde_json::to_value(reg.business(dir).unwrap()).unwrap(),
        "parked": serde_json::to_value(reg.list_parked_orders(dir).unwrap()).unwrap(),
        "shift": serde_json::to_value(reg.get_shift(dir).unwrap()).unwrap(),
        "shifts": serde_json::to_value(reg.list_shifts(dir, None).unwrap()).unwrap(),
        "reports": reports,
        "receipts": receipts,
        "fiscal": send(reg, dir, json!({"action":"status"})),
    })
}

/// Vollständiger Roundtrip einer in Betrieb genommenen Kasse mit geparkter
/// Bestellung und offener Zahlung in eine leere Testinstallation.
#[test]
fn commissioned_register_roundtrip_keeps_everything_and_requires_continuity() {
    let live = Temp::new("geschuetzt-live");
    let medium = Temp::new("geschuetzt-stick");
    let restored = Temp::new("geschuetzt-ziel");
    let dir = &live.0;
    let reg = Register::default();
    let aes = commission(&reg, dir);
    sell(&reg, dir, "v1", None);
    sell(&reg, dir, "v2", Some("v1"));
    park(&reg, dir);
    // Offener Vorgang: reservierte, noch nicht kassierte Barzahlung.
    let mut open = bosna("offen");
    open.payments[0].confirmed = false;
    reg.reserve(dir, open.clone(), Some("v2".into())).unwrap();
    let qr = last_qr(&reg, dir);
    let before = view(&reg, dir);

    let file = medium.0.join("kasse.imbuss");
    let summary = export_protected(&reg, dir, &file, PASSWORD).unwrap();
    let (_, generation) = reg.backup_identity(dir).unwrap();
    assert_eq!(summary.generation, generation);
    assert_eq!(summary.register_id.as_deref(), Some("Sicherung-01"));
    assert_eq!(summary.last_fiscal_receipt.as_deref(), Some("3"));
    assert_eq!((summary.sales_count, summary.parked_count), (2, 1));
    assert!(summary.created_at.parse::<jiff::Timestamp>().is_ok());
    let json = serde_json::to_value(&summary).unwrap();
    for key in [
        "createdAt",
        "generation",
        "registerId",
        "lastFiscalReceipt",
        "salesCount",
        "parkedCount",
    ] {
        assert!(json.get(key).is_some(), "{key}");
    }
    // Nur die fertige Datei, kein Zwischenstand, nichts im Klartext.
    assert_eq!(names(&medium.0), vec!["kasse.imbuss"]);
    assert!(names(&dir.join("sicherungen")).is_empty());
    let raw = fs::read(&file).unwrap();
    for plain in [&b"SQLite format 3"[..], b"Imbuss Testbude", b"Tisch 3"] {
        assert!(!raw.windows(plain.len()).any(|w| w == plain));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    // Vorhandene Datei wird nie überschrieben.
    assert_eq!(
        export_protected(&reg, dir, &file, PASSWORD).unwrap_err(),
        FILE_EXISTS
    );
    assert_eq!(fs::read(&file).unwrap(), raw);
    assert_eq!(names(&medium.0), vec!["kasse.imbuss"]);

    assert_eq!(inspect_protected(&file, PASSWORD).unwrap(), summary);
    let target = restored.0.join("kasse");
    assert_eq!(
        restore_protected(&file, &target, PASSWORD).unwrap(),
        summary
    );
    // Nur die Datenbanken: keine Freigabe, kein Kontrollstand.
    assert_eq!(names(&target), vec!["checkout.sqlite3", "demo.sqlite3"]);
    assert_eq!(names(&restored.0), vec!["kasse"]);
    assert_eq!(fiscal_rows(&target), fiscal_rows(dir));
    assert_eq!(
        restore_protected(&file, &target, PASSWORD).unwrap_err(),
        DIR_EXISTS
    );

    let copy = Register::default();
    let checkout = copy.recover(&target).unwrap().unwrap();
    let checkout = serde_json::to_value(&checkout).unwrap();
    assert_eq!(
        (&checkout["reserved"], &checkout["request"]["requestId"]),
        (&json!(true), &json!("offen"))
    );
    assert_eq!(copy.continuity(&target).unwrap().mode, ContinuityMode::Hold);
    assert_eq!(view(&copy, &target), before);
    assert!(copy.save(bosna("offen"), None).is_err());
    accept_last(&copy, &target, &qr);
    // Der offene Vorgang wird in der wiederhergestellten Kasse abgeschlossen.
    let sale = copy.save(bosna("offen"), None).unwrap();
    assert_eq!(
        copy.get_receipt(&target, sale.sale_id)
            .unwrap()
            .fiscal
            .unwrap()["receiptId"],
        "4"
    );
    let (export, _) = export_and_check(&copy, &target, &aes, &restored.0.join("pruefung"));
    assert_eq!(export["receiptCount"], 4);
    drop(copy);
    drop(reg);
}

fn demo_register(dir: &Path) -> Register {
    let reg = Register::default();
    reg.recover(dir).unwrap();
    sell(&reg, dir, "eins", None);
    park(&reg, dir);
    reg
}

fn patched(source: &Path, target: &Path, change: impl FnOnce(&mut Vec<u8>)) -> PathBuf {
    let mut data = fs::read(source).unwrap();
    change(&mut data);
    fs::write(target, data).unwrap();
    target.to_path_buf()
}

/// Falsches Passwort, beschädigte, abgeschnittene, fremde und neuere Dateien
/// werden mit eigener Anweisung abgelehnt; es entsteht kein Ziel.
#[test]
fn wrong_password_damaged_and_truncated_archives_are_rejected() {
    let live = Temp::new("geschuetzt-fehler");
    let dir = live.0.join("kasse");
    let reg = demo_register(&dir);
    let out = live.0.join("medium");
    fs::create_dir(&out).unwrap();
    assert_eq!(
        export_protected(&reg, &dir, &out.join("kurz.imbuss"), "kurz").unwrap_err(),
        PASSWORD_SHORT
    );
    let file = out.join("kasse.imbuss");
    let summary = export_protected(&reg, &dir, &file, PASSWORD).unwrap();
    assert_eq!(summary.register_id.as_deref(), Some("DEMO-01"));
    assert_eq!(summary.last_fiscal_receipt, None);
    assert_eq!((summary.sales_count, summary.parked_count), (1, 1));
    drop(reg);

    let target = live.0.join("ziel");
    let size = fs::metadata(&file).unwrap().len() as usize;
    let cases: Vec<(&str, PathBuf, &str)> = vec![
        ("passwort", file.clone(), WRONG_PASSWORD),
        (
            "inhalt",
            patched(&file, &out.join("a"), |d| d[HEADER + 100] ^= 1),
            DAMAGED,
        ),
        (
            "pruefsumme",
            patched(&file, &out.join("b"), |d| *d.last_mut().unwrap() ^= 0x80),
            DAMAGED,
        ),
        (
            "abgeschnitten",
            patched(&file, &out.join("c"), |d| d.truncate(size - 100)),
            DAMAGED,
        ),
        (
            "kopf-abgeschnitten",
            patched(&file, &out.join("d"), |d| d.truncate(40)),
            DAMAGED,
        ),
        (
            "leer",
            patched(&file, &out.join("e"), |d| d.clear()),
            NOT_BACKUP,
        ),
        (
            "kennung",
            patched(&file, &out.join("f"), |d| d[0] = b'X'),
            NOT_BACKUP,
        ),
        (
            "version",
            patched(&file, &out.join("g"), |d| d[8] = 2),
            NEWER,
        ),
        (
            "parameter",
            patched(&file, &out.join("h"), |d| {
                d[11..15].copy_from_slice(&u32::MAX.to_le_bytes())
            }),
            DAMAGED,
        ),
        ("fehlt", out.join("gibt-es-nicht.imbuss"), SOURCE_MISSING),
    ];
    for (name, source, expected) in cases {
        let password = if name == "passwort" {
            "Falsches-Passwort"
        } else {
            PASSWORD
        };
        assert_eq!(
            inspect_protected(&source, password).unwrap_err(),
            expected,
            "{name}"
        );
        assert_eq!(
            restore_protected(&source, &target, password).unwrap_err(),
            expected,
            "{name}"
        );
        assert!(!target.exists(), "{name}");
    }
    // Korrekt verschlüsselt, aber unbrauchbarer Inhalt oder unstimmige
    // Beschreibung: bei der Prüfung erkannt.
    let mut wrong = summary.clone();
    wrong.sales_count += 1;
    let original = unseal(&fs::read(&file).unwrap(), PASSWORD).unwrap();
    let (_, files) = unpack(&original).unwrap();
    let mismatched = out.join("unstimmig.imbuss");
    fs::write(
        &mismatched,
        seal(&pack(&wrong, &files).unwrap(), PASSWORD).unwrap(),
    )
    .unwrap();
    let garbage = out.join("muell.imbuss");
    let junk: Vec<(&str, &[u8])> = vec![
        ("demo.sqlite3", b"kein SQLite"),
        ("checkout.sqlite3", b"auch nicht"),
    ];
    fs::write(
        &garbage,
        seal(&pack(&summary, &junk).unwrap(), PASSWORD).unwrap(),
    )
    .unwrap();
    for source in [&mismatched, &garbage] {
        assert_eq!(inspect_protected(source, PASSWORD).unwrap_err(), DAMAGED);
        assert_eq!(
            restore_protected(source, &target, PASSWORD).unwrap_err(),
            DAMAGED
        );
        assert!(!target.exists());
    }
    // Keine Zwischenstände neben dem Ziel.
    assert_eq!(names(&live.0), vec!["kasse", "medium"]);
    // Die unveränderte Datei bleibt verwendbar.
    assert_eq!(
        restore_protected(&file, &target, PASSWORD).unwrap(),
        summary
    );
}

/// Fehlendes Zielmedium und schreibgeschütztes Ziel.
#[test]
fn missing_or_read_only_medium_is_reported() {
    let live = Temp::new("geschuetzt-medium");
    let dir = live.0.join("kasse");
    let reg = demo_register(&dir);
    let missing = live.0.join("usb-stick").join("kasse.imbuss");
    assert_eq!(
        export_protected(&reg, &dir, &missing, PASSWORD).unwrap_err(),
        MEDIUM
    );
    let file = live.0.join("kasse.imbuss");
    export_protected(&reg, &dir, &file, PASSWORD).unwrap();
    assert_eq!(
        restore_protected(&file, &live.0.join("usb-stick").join("ziel"), PASSWORD).unwrap_err(),
        MEDIUM
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = live.0.join("gesperrt");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
        // Als Administrator gelten keine Dateirechte.
        if fs::write(locked.join("probe"), b"x").is_err() {
            assert_eq!(
                export_protected(&reg, &dir, &locked.join("kasse.imbuss"), PASSWORD).unwrap_err(),
                READONLY
            );
            assert_eq!(
                restore_protected(&file, &locked.join("ziel"), PASSWORD).unwrap_err(),
                READONLY
            );
            assert!(names(&locked).is_empty());
        }
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
    }
    assert!(names(&dir.join("sicherungen")).is_empty());
}

/// Voller Datenträger beim Schreiben der Sicherungsdatei und bei der
/// Wiederherstellung (Dateigrößenlimit im Kindprozess): klare Meldung,
/// keine Teildateien, die automatische Sicherung arbeitet weiter.
#[cfg(unix)]
#[test]
fn disk_full_during_export_and_restore_leaves_nothing_behind() {
    const NAME: &str =
        "backup::protected::tests::disk_full_during_export_and_restore_leaves_nothing_behind";
    if let (Ok(dir), Ok(mode)) = (
        std::env::var("IMBUSS_PROTECTED_DIR"),
        std::env::var("IMBUSS_PROTECTED_MODE"),
    ) {
        let dir = PathBuf::from(dir);
        let at = if mode == "export" {
            "archiv-schreiben"
        } else {
            "wiederherstellung-schreiben"
        };
        set_hook(Some(Box::new(move |point| {
            if point == at {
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
        let outcome = if mode == "export" {
            let reg = Register::default();
            reg.recover(&dir.join("kasse")).unwrap();
            export_protected(
                &reg,
                &dir.join("kasse"),
                &dir.join("medium/kasse.imbuss"),
                PASSWORD,
            )
        } else {
            restore_protected(
                &dir.join("medium/vorhanden.imbuss"),
                &dir.join("medium/ziel"),
                PASSWORD,
            )
        };
        set_hook(None);
        match outcome {
            Ok(_) => println!("IMBUSS-ERGEBNIS gespeichert"),
            Err(e) => println!("IMBUSS-ERGEBNIS fehler {e}"),
        }
        return;
    }
    let live = Temp::new("geschuetzt-voll");
    let dir = live.0.join("kasse");
    let medium = live.0.join("medium");
    fs::create_dir(&medium).unwrap();
    drop(demo_register(&dir));
    {
        let reg = Register::default();
        export_protected(&reg, &dir, &medium.join("vorhanden.imbuss"), PASSWORD).unwrap();
    }
    for mode in ["export", "restore"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact", "--nocapture", "--test-threads=1"])
            .env("IMBUSS_PROTECTED_DIR", &live.0)
            .env("IMBUSS_PROTECTED_MODE", mode)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{mode}: {stdout}");
        assert!(
            stdout.contains(&format!("IMBUSS-ERGEBNIS fehler {FULL}")),
            "{mode}: {stdout}"
        );
        assert_eq!(names(&medium), vec!["vorhanden.imbuss"], "{mode}");
        assert!(names(&dir.join("sicherungen")).is_empty(), "{mode}");
    }
    // Nach Freigabe von Speicher gelingt beides; die automatische Sicherung
    // bleibt unberührt.
    let reg = Register::default();
    let summary = export_protected(&reg, &dir, &medium.join("kasse.imbuss"), PASSWORD).unwrap();
    assert!(!super::super::maintain(&reg, &dir).unwrap().failed);
    assert_eq!(
        restore_protected(&medium.join("kasse.imbuss"), &medium.join("ziel"), PASSWORD).unwrap(),
        summary
    );
}

#[test]
fn desktop_import_refuses_used_installations_and_holds_even_a_demo_after_restart() {
    use crate::{
        checkout::ContinuityEvidence,
        recovery::{active_dir, install},
    };
    let original = Temp::new("desktop-quelle");
    let clean = Temp::new("desktop-ersatz");
    let reg = Register::default();
    reg.recover(&original.0).unwrap();
    let file = original.0.join("test.imbuss");
    park(&reg, &original.0);
    let summary = export_protected(&reg, &original.0, &file, PASSWORD).unwrap();
    assert!(install(&reg, &original.0, &file, PASSWORD, &summary).is_err());
    assert_eq!(reg.list_parked_orders(&original.0).unwrap().len(), 1);
    let copy = Register::default();
    copy.recover(&clean.0).unwrap();
    let mut other = summary.clone();
    other.parked_count += 1;
    assert!(install(&copy, &clean.0, &file, PASSWORD, &other).is_err());
    assert_eq!(active_dir(clean.0.clone()).unwrap(), clean.0);
    install(&copy, &clean.0, &file, PASSWORD, &summary).unwrap();
    drop(copy);
    let active = active_dir(clean.0.clone()).unwrap();
    let copy = Register::default();
    copy.recover(&active).unwrap();
    assert_eq!(copy.continuity(&active).unwrap().mode, ContinuityMode::Hold);
    assert!(copy.discard(&active, "tisch-3").is_err());
    copy.accept_restore(&active, ContinuityEvidence::NoFiscalHistory)
        .unwrap();
    assert_eq!(copy.list_parked_orders(&active).unwrap().len(), 1);
    drop(copy);
    fs::rename(active, clean.0.join("fehlt")).unwrap();
    assert!(active_dir(clean.0.clone()).is_err());
}

/// Schliesst die offene Schicht mit dem Sollbestand ab.
fn close_shift(reg: &Register, dir: &Path, request_id: &str) {
    let shift = reg.get_shift(dir).unwrap().unwrap();
    let expected = serde_json::to_value(&shift).unwrap()["expectedCents"]
        .as_i64()
        .unwrap();
    reg.close_shift(
        dir,
        crate::store::CloseShiftRequest {
            foreign_counts: Default::default(),
            cash_counts: Default::default(),
            employee_id: None,
            request_id: request_id.into(),
            shift_id: shift.shift_id,
            counted_cents: expected,
            note: String::new(),
        },
    )
    .unwrap();
}

/// Befund f-mxv51drpdca4: Demo-Vorgänge vor dem Startbeleg am selben Wiener
/// Tag (Demoschicht mit Verkauf bzw. nur eröffnet und geschlossen), danach
/// Inbetriebnahme und Fiskalverkauf. Automatische Sicherung, geschützter
/// Export, Prüfung und Wiederherstellung gelingen; Demo- und Fiskaldaten
/// bleiben erhalten, der reguläre Tagesbericht enthält nur den Produktivteil.
#[test]
fn demo_activity_before_commissioning_on_the_same_day_is_backed_up() {
    for demo_sale in [true, false] {
        let live = Temp::new("vorstart-live");
        let medium = Temp::new("vorstart-stick");
        let dir = &live.0;
        let reg = Register::default();
        reg.recover(dir).unwrap();
        if demo_sale {
            sell(&reg, dir, "demo", None);
        } else {
            reg.open_shift(
                dir,
                crate::store::OpenShiftRequest {
                    cash_counts: Default::default(),
                    employee_id: None,
                    request_id: "demo-schicht".into(),
                    opening_cents: 2_000,
                },
            )
            .unwrap();
        }
        close_shift(&reg, dir, "demo-abschluss");
        commission(&reg, dir);
        let fiscal_sale = sell(&reg, dir, "fiskal", demo_sale.then_some("demo"));
        let demo_entries = if demo_sale { 3 } else { 2 };

        // Regulärer Bericht des Tages: nur der Produktivteil ab Startbeleg.
        let day = reg.booking_days(dir).unwrap();
        assert_eq!(day.len(), 1, "{day:?}");
        let (from, to) = vienna_day_bounds(&day[0]).unwrap();
        let report = reg.daily_report(dir, &from, &to).unwrap();
        assert_eq!(report.receipts.len(), 1);
        assert_eq!(
            serde_json::to_value(&report.receipts[0]).unwrap()["saleId"],
            json!(fiscal_sale)
        );
        assert_eq!(report.journal.len(), 2, "Schichtbeginn und Fiskalverkauf");

        let status = super::super::maintain(&reg, dir).unwrap();
        assert!(!status.failed && !status.overdue, "demo_sale={demo_sale}");
        let file = medium.0.join("kasse.imbuss");
        let summary = export_protected(&reg, dir, &file, PASSWORD).unwrap();
        assert_eq!(summary.sales_count, 1 + u64::from(demo_sale));
        assert_eq!(summary.last_fiscal_receipt.as_deref(), Some("2"));
        assert_eq!(inspect_protected(&file, PASSWORD).unwrap(), summary);
        let target = medium.0.join("ziel");
        assert_eq!(
            restore_protected(&file, &target, PASSWORD).unwrap(),
            summary
        );

        let copy = Register::default();
        copy.recover(&target).unwrap();
        assert_eq!(fiscal_rows(&target), fiscal_rows(dir));
        assert_eq!(view(&copy, &target), view(&reg, dir));
        if demo_sale {
            // Demo-Verkauf ohne Fiskalbeleg, Fiskalverkauf mit Beleg 2.
            assert!(copy.get_receipt(&target, 1).unwrap().fiscal.is_none());
            assert_eq!(
                copy.get_receipt(&target, fiscal_sale).unwrap(),
                reg.get_receipt(dir, fiscal_sale).unwrap()
            );
        }
        // Der Demo-Abschnitt vor dem Startbeleg bleibt vollständig erhalten.
        let start = send(&copy, &target, json!({"action":"status"}))["startReceipt"]["createdAt"]
            .as_str()
            .unwrap()
            .parse::<jiff::Timestamp>()
            .unwrap()
            .to_zoned(jiff::tz::TimeZone::UTC)
            .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string();
        let before_start = copy.daily_report(&target, &from, &start).unwrap();
        assert_eq!(before_start.journal.len(), demo_entries);
        assert_eq!(before_start.receipts.len(), usize::from(demo_sale));
        assert_eq!(
            serde_json::to_value(&before_start).unwrap(),
            serde_json::to_value(reg.daily_report(dir, &from, &start).unwrap()).unwrap()
        );
        drop(copy);
        drop(reg);
    }
}

/// Ersetzt eine Datenbank eines gültigen Archivs und verschlüsselt neu.
fn rewrap(source: &Path, target: &Path, name: &str, change: &str) {
    let plain = unseal(&fs::read(source).unwrap(), PASSWORD).unwrap();
    let (summary, files) = unpack(&plain).unwrap();
    let work = Temp::new("umpacken");
    let path = work.0.join(name);
    fs::write(&path, files.iter().find(|f| f.0 == name).unwrap().1).unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(change)
        .unwrap();
    let changed = fs::read(&path).unwrap();
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, d)| (*n, if *n == name { changed.as_slice() } else { *d }))
        .collect();
    fs::write(
        target,
        seal(&pack(&summary, &files).unwrap(), PASSWORD).unwrap(),
    )
    .unwrap();
}

#[test]
fn schema_nine_archive_restores_with_automatic_symbols() {
    let live = Temp::new("symbol-upgrade");
    let dir = live.0.join("kasse");
    let reg = demo_register(&dir);
    let file = live.0.join("kasse.imbuss");
    let summary = export_protected(&reg, &dir, &file, PASSWORD).unwrap();
    let previous = live.0.join("vorher.imbuss");
    rewrap(
        &file,
        &previous,
        "demo.sqlite3",
        "ALTER TABLE catalog_products DROP COLUMN button_art; PRAGMA user_version=9;",
    );
    let target = live.0.join("ziel");
    assert_eq!(inspect_protected(&previous, PASSWORD).unwrap(), summary);
    assert_eq!(
        restore_protected(&previous, &target, PASSWORD).unwrap(),
        summary
    );
    let copy = Register::default();
    copy.recover(&target).unwrap();
    assert_eq!(view(&copy, &target), view(&reg, &dir));
}

/// Befund f-mxv51drp9kov: Ein korrekt geschütztes Archiv mit neuerer
/// SQLite-Schemaversion ist zu neu, nicht beschädigt.
#[test]
fn newer_schema_archive_is_reported_as_newer_not_damaged() {
    let live = Temp::new("neuer");
    let dir = live.0.join("kasse");
    drop(demo_register(&dir));
    let file = live.0.join("kasse.imbuss");
    export_protected(&Register::default(), &dir, &file, PASSWORD).unwrap();
    let newer = live.0.join("neuer.imbuss");
    let version = crate::store::SCHEMA_VERSION + 1;
    rewrap(
        &file,
        &newer,
        "demo.sqlite3",
        &format!("PRAGMA user_version={version};"),
    );
    let target = live.0.join("ziel");
    assert_eq!(inspect_protected(&newer, PASSWORD).unwrap_err(), NEWER);
    assert_eq!(
        restore_protected(&newer, &target, PASSWORD).unwrap_err(),
        NEWER
    );
    assert!(!target.exists());
    assert_eq!(
        names(&live.0),
        vec!["kasse", "kasse.imbuss", "neuer.imbuss"]
    );
    // Echte Inhaltsfehler bleiben „beschädigt“.
    let broken = live.0.join("kaputt.imbuss");
    rewrap(
        &file,
        &broken,
        "checkout.sqlite3",
        "UPDATE register_pair SET token='fremd';",
    );
    assert_eq!(inspect_protected(&broken, PASSWORD).unwrap_err(), DAMAGED);
    assert_eq!(
        restore_protected(&broken, &target, PASSWORD).unwrap_err(),
        DAMAGED
    );
    assert!(!target.exists());
}

/// Befund f-mxv2zc4kvmhu: Platzmangel beim Kopieren der zweiten Datenbank in
/// die Probeöffnung ist ein Speicherfehler, keine beschädigte Sicherung. Das
/// Archiv bleibt unverändert, es entsteht kein Ziel, der erneute Versuch gelingt.
#[cfg(unix)]
#[test]
fn disk_full_during_trial_opening_is_not_reported_as_damaged() {
    const NAME: &str =
        "backup::protected::tests::disk_full_during_trial_opening_is_not_reported_as_damaged";
    if let (Ok(dir), Ok(mode)) = (
        std::env::var("IMBUSS_PROBE_DIR"),
        std::env::var("IMBUSS_PROBE_MODE"),
    ) {
        let dir = PathBuf::from(dir);
        set_hook(Some(Box::new(|point| {
            if point == "probe-zweite-datenbank" {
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
        let file = dir.join("kasse.imbuss");
        let outcome = if mode == "inspect" {
            inspect_protected(&file, PASSWORD)
        } else {
            restore_protected(&file, &dir.join("ziel"), PASSWORD)
        };
        set_hook(None);
        match outcome {
            Ok(_) => println!("IMBUSS-ERGEBNIS gespeichert"),
            Err(e) => println!("IMBUSS-ERGEBNIS fehler {e}"),
        }
        return;
    }
    let live = Temp::new("probe-voll");
    let dir = live.0.join("kasse");
    drop(demo_register(&dir));
    let file = live.0.join("kasse.imbuss");
    let summary = export_protected(&Register::default(), &dir, &file, PASSWORD).unwrap();
    let original = fs::read(&file).unwrap();
    for mode in ["inspect", "restore"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact", "--nocapture", "--test-threads=1"])
            .env("IMBUSS_PROBE_DIR", &live.0)
            .env("IMBUSS_PROBE_MODE", mode)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{mode}: {stdout}");
        assert!(
            stdout.contains(&format!("IMBUSS-ERGEBNIS fehler {FULL}")),
            "{mode}: {stdout}"
        );
        assert_eq!(fs::read(&file).unwrap(), original, "{mode}");
        assert_eq!(names(&live.0), vec!["kasse", "kasse.imbuss"], "{mode}");
    }
    assert_eq!(inspect_protected(&file, PASSWORD).unwrap(), summary);
    let target = live.0.join("ziel");
    assert_eq!(
        restore_protected(&file, &target, PASSWORD).unwrap(),
        summary
    );
    assert_eq!(names(&target), vec!["checkout.sqlite3", "demo.sqlite3"]);
}

#[test]
fn import_preflight_refuses_a_used_register_before_reading_the_source() {
    use crate::{checkout::NOT_EMPTY, recovery::install};
    let root = Temp::new("vorpruefung");
    let reg = demo_register(&root.0);
    let source = root.0.join("stand.imbuss");
    let summary = export_protected(&reg, &root.0, &source, PASSWORD).unwrap();
    let before = names(&root.0);
    let original = view(&reg, &root.0);
    for path in [source, root.0.join("fehlt")] {
        assert_eq!(
            install(&reg, &root.0, &path, "Falsches Passwort", &summary).unwrap_err(),
            NOT_EMPTY
        );
        assert_eq!(before, names(&root.0));
        assert_eq!(original, view(&reg, &root.0));
    }
}

// SIGKILL verhindert das Aufräumen über Drop. Der Elternprozess prüft den
// Zustand auf dem Datenträger vor und nach einem echten Neustart der Kasse.
#[cfg(target_os = "linux")]
#[test]
fn process_death_at_archive_and_import_boundaries() {
    use crate::recovery::{active_dir, install};
    use std::os::unix::{fs::symlink, process::ExitStatusExt};
    const TEST: &str = "backup::protected::tests::process_death_at_archive_and_import_boundaries";
    if let (Ok(base), Ok(stop)) = (
        std::env::var("IMBUSS_CRASH_DIR"),
        std::env::var("IMBUSS_CRASH_AT"),
    ) {
        let base = PathBuf::from(base);
        let source = base.join("stand.imbuss");
        let exporting = stop.starts_with("archiv-");
        let dir = base.join(if exporting { "quelle" } else { "ersatz" });
        let reg = Register::default();
        reg.recover(&dir).unwrap();
        let summary: BackupSummary =
            serde_json::from_slice(&fs::read(base.join("geprueft.json")).unwrap()).unwrap();
        set_hook(Some(Box::new(move |step| {
            if step == stop {
                // SAFETY: Nur der isolierte Testprozess beendet sich selbst.
                unsafe {
                    libc::raise(libc::SIGKILL);
                }
            }
        })));
        if exporting {
            export_protected(&reg, &dir, &base.join("export.imbuss"), PASSWORD).unwrap();
        } else {
            install(&reg, &dir, &source, PASSWORD, &summary).unwrap();
        }
        panic!("Abbruchstelle nicht erreicht");
    }
    for stop in [
        "archiv-veroeffentlichen",
        "archiv-veroeffentlicht",
        "probe-zweite-datenbank",
        "wiederherstellung-veroeffentlichen",
        "wiederherstellung-veroeffentlicht",
        "bestand-umbenannt",
    ] {
        let base = Temp::new(stop);
        let source = base.0.join("stand.imbuss");
        let live = base.0.join("quelle");
        let target = base.0.join("ersatz");
        let reg = demo_register(&live);
        let summary = export_protected(&reg, &live, &source, PASSWORD).unwrap();
        drop(reg);
        fs::write(
            base.0.join("geprueft.json"),
            serde_json::to_vec(&summary).unwrap(),
        )
        .unwrap();
        let original = fs::read(&source).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([TEST, "--exact", "--test-threads=1", "--nocapture"])
            .env("IMBUSS_CRASH_DIR", &base.0)
            .env("IMBUSS_CRASH_AT", stop)
            .output()
            .unwrap();
        assert_eq!(
            output.status.signal(),
            Some(libc::SIGKILL),
            "{stop}: {output:?}"
        );
        assert_eq!(fs::read(&source).unwrap(), original);
        let restarted = Register::default();
        if stop.starts_with("archiv-") {
            let file = base.0.join("export.imbuss");
            assert_eq!(file.exists(), stop == "archiv-veroeffentlicht");
            if !file.exists() {
                // Vor dem Umbenennen existiert höchstens die verschlüsselte Teildatei.
                let partial = names(&base.0)
                    .into_iter()
                    .find(|n| n.ends_with(".teil"))
                    .unwrap();
                assert!(fs::read(base.0.join(partial)).unwrap().starts_with(MAGIC));
                export_protected(&restarted, &live, &file, PASSWORD).unwrap();
            }
            assert_eq!(inspect_protected(&file, PASSWORD).unwrap().sales_count, 1);
            continue;
        }
        assert!(!target.join("register.restored").exists());
        let published = stop == "bestand-umbenannt";
        assert_eq!(target.join("Bestand").is_dir(), published);
        if !published {
            let leftovers = names(&target)
                .into_iter()
                .find(|n| n.starts_with(".import-"))
                .unwrap();
            assert!(fs::read_dir(target.join(leftovers))
                .unwrap()
                .flatten()
                .any(|entry| entry.path().join("demo.sqlite3").is_file()));
        }
        // Fremde Ordner und Links mit ähnlichen Namen bleiben unberührt.
        let foreign = target.join(".import-123");
        fs::create_dir(&foreign).unwrap();
        fs::write(foreign.join("demo.sqlite3"), b"fremd").unwrap();
        symlink(&foreign, target.join(".import-456")).unwrap();
        let active = active_dir(target.clone()).unwrap();
        restarted.recover(&active).unwrap();
        assert_eq!(fs::read(foreign.join("demo.sqlite3")).unwrap(), b"fremd");
        assert!(target.join(".import-456").is_symlink());
        assert_eq!(
            names(&target)
                .iter()
                .filter(|n| n.starts_with(".import-"))
                .count(),
            2
        );
        if !published {
            assert_eq!(active, target);
            assert!(restarted
                .list_sales(&active, None)
                .unwrap()
                .sales
                .is_empty());
            install(&restarted, &target, &source, PASSWORD, &summary).unwrap();
        }
        let active = active_dir(target.clone()).unwrap();
        assert!(target.join("register.restored").is_file());
        assert_eq!(active, target.join("Bestand"));
        restarted.recover(&active).unwrap();
        assert_eq!(
            restarted.continuity(&active).unwrap().mode,
            ContinuityMode::Hold
        );
        assert_eq!(restarted.list_sales(&active, None).unwrap().sales.len(), 1);
        assert_eq!(restarted.list_parked_orders(&active).unwrap().len(), 1);
    }
}
