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
