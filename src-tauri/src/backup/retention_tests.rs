//! Aufbewahrung mit gemischten Sicherungsständen: Nur ältere geprüfte
//! Sicherungen der eigenen Kasse werden entfernt. Fremde und beschädigte
//! Stände zählen nicht zur Aufbewahrungsgrenze und bleiben bytegleich
//! erhalten. Zwei echte Register mit unterschiedlichen Paarkennungen in
//! isolierten temporären Verzeichnissen, feste Zeitpunkte, keine Wartezeiten.
use super::fiscal_tests::{commission, fiscal_rows, restore_pair, sell, Temp};
use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Fester Ausgangszeitpunkt, unabhängig von der Uhr des Testrechners.
fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
}

fn stamp(t: SystemTime) -> u128 {
    t.duration_since(UNIX_EPOCH).unwrap().as_nanos()
}

fn set_path(root: &Path, t: SystemTime) -> PathBuf {
    root.join(format!("stand-{}", stamp(t)))
}

/// Ändert die Geschäftsdaten und erhöht damit die Generation.
fn rename_business(reg: &Register, dir: &Path, name: &str) {
    let mut business = reg.business(dir).unwrap();
    business.name = name.into();
    reg.save_business(dir, business).unwrap();
}

fn pair_token(set: &Path) -> String {
    Connection::open_with_flags(set.join("demo.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .query_row("SELECT token FROM register_pair WHERE slot=1", [], |r| {
            r.get(0)
        })
        .unwrap()
}

/// Vergleicht auch die Inhalte der Datenbanken und Prüfvermerke.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for set in fs::read_dir(root).unwrap() {
        for entry in fs::read_dir(set.unwrap().path()).unwrap() {
            let path = entry.unwrap().path();
            files.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    files
}

fn corrupt_catalog(set: &Path) {
    let rows = Connection::open(set.join("demo.sqlite3"))
        .unwrap()
        .execute(
            "UPDATE catalog_products SET name = x'FF' WHERE position = 0",
            [],
        )
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn unreadable_current_catalog_requires_replacement_without_generation_change() {
    let temp = Temp::new("aktuell-defekt");
    let dir = &temp.0;
    let root = dir.join("sicherungen");
    let reg = Register::default();
    reg.recover(dir).unwrap();
    assert!(!maintain_at(&reg, dir, at(0)).unwrap().failed);
    let original = set_path(&root, at(0));
    let (_, generation) = reg.backup_identity(dir).unwrap();
    corrupt_catalog(&original);
    assert_eq!(verify_backup(&original).unwrap(), generation);
    assert!(trial_restore(&original, &dir.join("defekt")).is_err());
    drop(reg);

    let restarted = Register::default();
    restarted.recover(dir).unwrap();
    assert_eq!(restarted.backup_identity(dir).unwrap().1, generation);
    let blocked = root.join(format!(".neu-{}", stamp(at(1))));
    File::create(&blocked).unwrap();
    let status = maintain_at(&restarted, dir, at(1)).unwrap();
    assert!(status.failed && status.overdue, "{status:?}");
    fs::remove_file(blocked).unwrap();

    let status = maintain_at(&restarted, dir, at(2)).unwrap();
    assert!(
        !status.failed && status.overdue && !status.cleanup_failed,
        "{status:?}"
    );
    let replacement = set_path(&root, at(2));
    assert_eq!(verify_backup(&replacement).unwrap(), generation);
    trial_restore(&replacement, &dir.join("ersatz")).unwrap();
    assert!(original.exists());
    let status = maintain_at(&restarted, dir, at(3)).unwrap();
    assert!(!status.failed && !status.overdue && !status.cleanup_failed);
    assert!(!set_path(&root, at(3)).exists());
}

#[test]
fn cleanup_removes_only_oldest_own_verified_backup_among_mixed_sets() {
    let own_temp = Temp::new("aufbewahrung-eigen");
    let other_temp = Temp::new("aufbewahrung-fremd");
    let restore_temp = Temp::new("aufbewahrung-probe");
    let own_dir = own_temp.0.join("kasse");
    let other_dir = other_temp.0.join("kasse");
    let own = Register::default();
    let other = Register::default();
    own.recover(&own_dir).unwrap();
    other.recover(&other_dir).unwrap();
    let (own_token, _) = own.backup_identity(&own_dir).unwrap();
    let (other_token, _) = other.backup_identity(&other_dir).unwrap();
    assert_ne!(own_token, other_token);
    let root = own_dir.join("sicherungen");
    private_directory(&root).unwrap();

    // Echte Sicherungen erzeugen, ohne beim Aufbau bereits zu bereinigen.
    let save = |reg: &Register, dir: &Path, t, name: &str| {
        rename_business(reg, dir, name);
        let ts = stamp(at(t));
        publish(reg, dir, &root, ts).unwrap();
        let set = set_path(&root, at(t));
        let (token, generation) = reg.backup_identity(dir).unwrap();
        assert_eq!(pair_token(&set), token);
        assert_eq!(verify_backup(&set).unwrap(), generation);
        assert_eq!(
            fs::read_to_string(set.join("geprueft")).unwrap(),
            format!("{ts} {generation}")
        );
        set
    };
    let local = |t, name: &str| save(&own, &own_dir, t, name);

    // Fremde und defekte Stände im Löschbereich und unter den jüngsten Kandidaten.
    let broken = local(0, "Defekt");
    fs::write(broken.join("demo.sqlite3"), b"keine SQLite-Datenbank").unwrap();
    save(&other, &other_dir, 1, "Fremdbude alt");
    let oldest = local(2, "Imbuss Stand 1");
    let truncated = local(3, "Unvollständig");
    fs::write(truncated.join("checkout.sqlite3"), []).unwrap();
    let second = local(4, "Imbuss Stand 2");
    save(&other, &other_dir, 5, "Fremdbude mitte");
    let third = local(6, "Imbuss Stand 3");
    // Eine Kopie mit führender Null hat denselben Prüfvermerk und Zeitstempel.
    let duplicate = root.join(format!("stand-0{}", stamp(at(6))));
    fs::create_dir(&duplicate).unwrap();
    for file in ["geprueft", "demo.sqlite3", "checkout.sqlite3"] {
        fs::copy(third.join(file), duplicate.join(file)).unwrap();
    }
    let bad_marker = local(7, "Falscher Prüfvermerk");
    fs::write(
        bad_marker.join("geprueft"),
        format!("{} 999999", stamp(at(7))),
    )
    .unwrap();
    save(&other, &other_dir, 8, "Fremdbude neu");

    // SQLite ist intakt, aber der Artikelname lässt sich nicht mehr laden.
    // Eine gültige Prüfmarke allein belegt keine Wiederherstellbarkeit.
    let bad_catalog = local(9, "Lesefehler");
    corrupt_catalog(&bad_catalog);
    assert!(trial_restore(&bad_catalog, &restore_temp.0.join("defekt")).is_err());

    // Nur der älteste eigene gültige Stand darf wegfallen. Alle anderen
    // Dateien müssen auch nach einem weiteren Lauf bytegleich bleiben.
    let mut expected = snapshot(&root);
    expected.retain(|path, _| !path.starts_with(&oldest));
    rename_business(&own, &own_dir, "Imbuss Stand 4");
    let newest = set_path(&root, at(10));
    for t in [10, 11] {
        let status = maintain_at(&own, &own_dir, at(t)).unwrap();
        assert!(
            !status.failed && !status.overdue && !status.cleanup_failed,
            "{status:?}"
        );
        assert!(!oldest.exists());
        if t == 10 {
            let saved = verify_backup(&newest).unwrap();
            assert_eq!(
                fs::read_to_string(newest.join("geprueft")).unwrap(),
                format!("{} {saved}", stamp(at(t)))
            );
            for file in ["geprueft", "demo.sqlite3", "checkout.sqlite3"] {
                expected.insert(newest.join(file), fs::read(newest.join(file)).unwrap());
            }
        }
        let actual = snapshot(&root);
        assert_eq!(
            actual.keys().collect::<Vec<_>>(),
            expected.keys().collect::<Vec<_>>()
        );
        for (path, bytes) in &expected {
            assert_eq!(actual[path], *bytes, "{path:?}");
        }
    }

    // Jeden der drei Stände separat wiederherstellen und fachlich unterscheiden.
    let latest = [
        (second, "Imbuss Stand 2"),
        (third, "Imbuss Stand 3"),
        (newest, "Imbuss Stand 4"),
    ];
    for (i, (set, name)) in latest.iter().enumerate() {
        let work = restore_temp.0.join(format!("probe-{i}"));
        trial_restore(set, &work).unwrap();
        let restored = Register::default();
        assert_eq!(restored.business(&work).unwrap().name, *name);
        drop(restored);
        assert_eq!(pair_token(set), own_token);
    }
}

/// Setzt eine Verkaufsdatei auf den Stand vor Phase 11 zurück (Schema 9,
/// ohne Symbolspalte). Datenstand und Paarkennung bleiben unverändert.
fn downgrade_to_schema_nine(ledger: &Path) {
    let conn = Connection::open(ledger).unwrap();
    conn.execute_batch(
        "ALTER TABLE catalog_products DROP COLUMN button_art; PRAGMA user_version = 9;",
    )
    .unwrap();
    drop(conn);
    let conn = Connection::open_with_flags(ledger, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 9);
    let art: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('catalog_products') WHERE name = 'button_art'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(art, 0);
}

fn schema_version(ledger: &Path) -> i64 {
    Connection::open_with_flags(ledger, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

/// Ändert das Sortiment und erhöht damit die Generation (der Belegkopf ist
/// nach dem RKSV-Startbeleg festgeschrieben).
fn change_catalog(reg: &Register, dir: &Path, cents: i64) {
    let mut catalog = reg.get_catalog(dir).unwrap();
    catalog.products[0].unit_price_cents += cents;
    reg.save_catalog(dir, catalog).unwrap();
}

/// Dateien eines einzelnen Sicherungssatzes mit Inhalt.
fn set_files(set: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(set)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

/// Befund f-mxw0d1gh4aam: Ein lokaler automatischer Sicherungssatz einer
/// Programmversion mit Schema 9 (`stand-*` mit beiden SQLite-Dateien und
/// `geprueft`-Vermerk) bleibt nach dem Update gültig: Er wird als eigene,
/// wiederherstellbare Sicherung erkannt, beim Prüfen nicht verändert, zählt
/// für Warnstatus und Aufbewahrung und lässt sich mit Migration auf
/// Schema 10 wiederherstellen.
#[test]
fn schema_nine_automatic_backup_stays_restorable_after_update() {
    let temp = Temp::new("schema-9-sicherung");
    let dir = &temp.0.join("kasse");
    let root = dir.join("sicherungen");

    // Bestand der alten Programmversion: RKSV in Betrieb, Verkäufe,
    // angepasstes Sortiment.
    let reg = Register::default();
    commission(&reg, dir);
    let first = sell(&reg, dir, "alt-1", None);
    assert!(first > 0);
    sell(&reg, dir, "alt-2", Some("alt-1"));
    let mut catalog = reg.get_catalog(dir).unwrap();
    catalog.products.swap(0, 1);
    let cola = catalog
        .products
        .iter_mut()
        .find(|p| p.product_id == "cola")
        .unwrap();
    cola.name = "Hauslimo".into();
    cola.button_color = "green".into();
    let mut extra = catalog.products[0].clone();
    extra.product_id = "langos".into();
    extra.name = "Lángos".into();
    catalog.products.push(extra);
    let customized = reg.save_catalog(dir, catalog).unwrap();
    assert!(customized.products.iter().all(|p| p.button_art == "auto"));
    assert!(!maintain_at(&reg, dir, at(0)).unwrap().failed);
    let (token, generation) = reg.backup_identity(dir).unwrap();
    let sales = reg.list_sales(dir, None).unwrap();
    drop(reg);

    // Live-Datei und automatische Sicherung auf Schema 9 zurücksetzen.
    let old = set_path(&root, at(0));
    downgrade_to_schema_nine(&dir.join("demo.sqlite3"));
    downgrade_to_schema_nine(&old.join("demo.sqlite3"));
    let old_files = set_files(&old);
    assert_eq!(
        old_files.keys().cloned().collect::<Vec<_>>(),
        ["checkout.sqlite3", "demo.sqlite3", "geprueft"].map(|n| old.join(n))
    );
    assert_eq!(
        fs::read_to_string(old.join("geprueft")).unwrap(),
        format!("{} {generation}", stamp(at(0)))
    );
    let old_fiscal = fiscal_rows(&old);
    assert!(old_fiscal.len() >= 3);

    // Prüfung des alten Satzes: eigene Kasse, gleiche Generation, isolierte
    // Probeöffnung mit Migration nur in der Arbeitskopie.
    assert_eq!(verify_backup(&old).unwrap(), generation);
    assert_eq!(own_checked(stamp(at(0)), &old, &token), Some(generation));
    assert_eq!(own_checked(stamp(at(0)), &old, "fremde-kasse"), None);
    assert_eq!(own_checked(stamp(at(1)), &old, &token), None);
    let work = temp.0.join("probe-arbeit");
    assert_eq!(
        restorable_generation(stamp(at(0)), &old, &token, &work).unwrap(),
        Some(generation)
    );
    assert!(!work.exists());
    let probe_dir = temp.0.join("probe");
    let probe = probe_checked(&old, &probe_dir).unwrap();
    assert_eq!(probe.sales, 2);
    assert_eq!(probe.parked, 0);
    assert!(probe.last_fiscal_receipt.is_some());
    assert_eq!(
        schema_version(&probe_dir.join("demo.sqlite3")),
        crate::store::SCHEMA_VERSION
    );
    assert_eq!(set_files(&old), old_files);
    assert_eq!(schema_version(&old.join("demo.sqlite3")), 9);

    // Update: Die Live-Datei wird beim Start migriert, ohne neue Generation.
    let reg = Register::default();
    reg.recover(dir).unwrap();
    assert_eq!(
        schema_version(&dir.join("demo.sqlite3")),
        crate::store::SCHEMA_VERSION
    );
    assert_eq!(
        reg.backup_identity(dir).unwrap(),
        (token.clone(), generation)
    );
    assert_eq!(reg.get_catalog(dir).unwrap(), customized);

    // Frisch: Der alte Satz ist aktuell, es entsteht keine neue Sicherung.
    let status = maintain_at(&reg, dir, at(3600)).unwrap();
    assert!(
        !status.failed && !status.overdue && !status.cleanup_failed,
        "{status:?}"
    );
    assert!(!set_path(&root, at(3600)).exists());
    assert_eq!(set_files(&old), old_files);

    // Überfällig und neue Sicherung blockiert: Warnung mit Fehler.
    let due = at(0) + MAX_AGE;
    let blocked = root.join(format!(".neu-{}", stamp(due)));
    File::create(&blocked).unwrap();
    let status = maintain_at(&reg, dir, due).unwrap();
    assert!(status.failed && status.overdue, "{status:?}");
    fs::remove_file(&blocked).unwrap();
    assert_eq!(set_files(&old), old_files);

    // Überfällig, neue Sicherung gelingt (Schema 10); alter Satz bleibt.
    let later = due + Duration::from_secs(1);
    let status = maintain_at(&reg, dir, later).unwrap();
    assert!(
        !status.failed && status.overdue && !status.cleanup_failed,
        "{status:?}"
    );
    let fresh = root.join(format!("stand-{}", stamp(later)));
    assert_eq!(verify_backup(&fresh).unwrap(), generation);
    assert_eq!(
        schema_version(&fresh.join("demo.sqlite3")),
        crate::store::SCHEMA_VERSION
    );
    assert_eq!(set_files(&old), old_files);
    let status = maintain_at(&reg, dir, later + Duration::from_secs(1)).unwrap();
    assert!(!status.failed && !status.overdue && !status.cleanup_failed);

    // Echte Wiederherstellung des alten Satzes auf einer Ersatzkasse.
    let target = temp.0.join("ersatz");
    restore_pair(&old, &target);
    let restored = Register::default();
    restored.recover(&target).unwrap();
    assert_eq!(
        schema_version(&target.join("demo.sqlite3")),
        crate::store::SCHEMA_VERSION
    );
    let catalog = restored.get_catalog(&target).unwrap();
    assert_eq!(catalog, customized);
    assert!(catalog.products.iter().all(|p| p.button_art == "auto"));
    assert_eq!(restored.list_sales(&target, None).unwrap(), sales);
    assert_eq!(fiscal_rows(&target), old_fiscal);
    drop(restored);
    assert_eq!(set_files(&old), old_files);

    // Aufbewahrung: Der alte Satz zählt als eigene wiederherstellbare
    // Sicherung und fällt erst als ältester über der Grenze weg.
    change_catalog(&reg, dir, 1);
    let second = later + Duration::from_secs(2);
    assert!(!maintain_at(&reg, dir, second).unwrap().failed);
    assert!(old.exists());
    assert_eq!(set_files(&old), old_files);
    change_catalog(&reg, dir, 2);
    let third = later + Duration::from_secs(3);
    let status = maintain_at(&reg, dir, third).unwrap();
    assert!(
        !status.failed && !status.overdue && !status.cleanup_failed,
        "{status:?}"
    );
    assert!(!old.exists());
    for t in [later, second, third] {
        assert!(root.join(format!("stand-{}", stamp(t))).exists());
    }
}
