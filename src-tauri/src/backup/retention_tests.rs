//! Aufbewahrung mit gemischten Sicherungsständen: Nur ältere geprüfte
//! Sicherungen der eigenen Kasse werden entfernt. Fremde und beschädigte
//! Stände zählen nicht zur Aufbewahrungsgrenze und bleiben bytegleich
//! erhalten. Zwei echte Register mit unterschiedlichen Paarkennungen in
//! isolierten temporären Verzeichnissen, feste Zeitpunkte, keine Wartezeiten.
use super::fiscal_tests::Temp;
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
