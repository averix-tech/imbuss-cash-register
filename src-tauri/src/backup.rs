//! Ein Satz gilt erst nach einer Probe-Wiederherstellung als Sicherung.
use crate::checkout::{private_directory, verify_backup, Register};
use crate::store::{vienna_day_bounds, SalesQuery};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
const MAX_AGE: Duration = Duration::from_secs(24 * 3600);
const FAILED: &str = "Sicherung fehlgeschlagen. Speicherplatz und Schreibrechte prüfen.";
static RUNNING: Mutex<()> = Mutex::new(());

#[derive(Debug, Serialize)]
pub struct Status {
    pub overdue: bool,
    pub failed: bool,
    /// Die neue Sicherung ist geprüft, aber ältere Stände ließen sich nicht
    /// entfernen (Speicherplatz beobachten).
    #[serde(rename = "cleanupFailed")]
    pub cleanup_failed: bool,
}

fn io<T>(result: std::io::Result<T>) -> Result<T, String> {
    result.map_err(|_| FAILED.to_owned())
}

/// Ergebnis einer Probe-Wiederherstellung.
pub(crate) struct Probe {
    pub register_id: Option<String>,
    pub last_fiscal_receipt: Option<String>,
    pub sales: usize,
    pub parked: usize,
}

/// Fehler einer Probe-Wiederherstellung.
#[derive(Debug)]
pub(crate) enum ProbeFailure {
    /// Lokaler Speicher-, Kopier-, Berechtigungs- oder E/A-Fehler beim
    /// Anlegen der Probekopie. Über den geprüften Bestand sagt er nichts aus.
    Local(std::io::Error),
    /// Meldung der Kasse beim Öffnen oder Prüfen der Probekopie.
    Check(String),
}

impl From<String> for ProbeFailure {
    fn from(message: String) -> Self {
        ProbeFailure::Check(message)
    }
}

impl From<&str> for ProbeFailure {
    fn from(message: &str) -> Self {
        ProbeFailure::Check(message.to_owned())
    }
}

fn trial_restore(source: &Path, work: &Path) -> Result<(), String> {
    probe(source, work).map(|_| ())
}

/// Wie [`probe_checked`], mit einer Meldung für die automatische Sicherung.
pub(crate) fn probe(source: &Path, work: &Path) -> Result<Probe, String> {
    probe_checked(source, work).map_err(|failure| match failure {
        ProbeFailure::Local(_) => FAILED.to_owned(),
        ProbeFailure::Check(message) => message,
    })
}

/// Öffnet eine Kopie von `source` in `work` isoliert zur Probe
/// ([`Register::recover_trial`]: keine Freigabe, kein Kontrollstand) und
/// prüft Sortiment, Einstellungen, offene Vorgänge, alle Belege, Schichten,
/// Tagesberichte und die Fiskalkette. Fehler beim Anlegen der Probekopie
/// (auch beim Kopieren der zweiten Datenbank) werden als
/// [`ProbeFailure::Local`] mit dem ursprünglichen Dateisystemfehler gemeldet.
pub(crate) fn probe_checked(source: &Path, work: &Path) -> Result<Probe, ProbeFailure> {
    private_directory(work).map_err(ProbeFailure::Local)?;
    for name in ["demo.sqlite3", "checkout.sqlite3"] {
        if name == "checkout.sqlite3" {
            protected::step("probe-zweite-datenbank");
        }
        fs::copy(source.join(name), work.join(name)).map_err(ProbeFailure::Local)?;
    }
    // Gleicher Startweg wie auf einem Ersatzgerät, ohne Zugriff auf den Live-Bestand.
    let restored = Register::default();
    restored.recover_trial(work)?;
    restored.get_catalog(work)?;
    let parked = restored.list_parked_orders(work)?.len();
    let business = restored.business(work)?;
    let fiscal = restored.fiscal(work, serde_json::json!({"action":"status"}))?;
    let register_id = fiscal["registerId"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| (!business.register_id.is_empty()).then(|| business.register_id.clone()));
    let last_fiscal_receipt = fiscal["lastReceipt"]["receiptNumber"]
        .as_str()
        .map(str::to_owned);
    // Jeder Original- und Stornobeleg muss sich wie beim Nachdruck öffnen
    // lassen; eine Stornonummer findet ihr Original.
    let mut originals = 0usize;
    let mut before = None;
    loop {
        let page = restored.list_sales(work, before)?;
        for sale in &page.sales {
            originals += 1;
            restored.get_receipt(work, sale.sale_id)?;
            if let Some(reversal_id) = sale.reversed_by_sale_id {
                let reversal = restored.get_receipt(work, reversal_id)?;
                let found = restored.search_sales(
                    work,
                    SalesQuery {
                        number: Some(reversal_id.to_string()),
                        ..SalesQuery::default()
                    },
                )?;
                if reversal.reversal_of_sale_id != Some(sale.sale_id)
                    || found.sales.iter().map(|s| s.sale_id).ne([sale.sale_id])
                {
                    return Err(FAILED.into());
                }
            }
        }
        if !page.has_more {
            break;
        }
        before = Some(page.sales.last().ok_or(FAILED)?.sale_id);
    }
    // Offene und alle abgeschlossenen Schichten mit Bewegungen und Abgleich.
    restored.get_shift(work)?;
    let mut before = None;
    loop {
        let page = restored.list_shifts(work, before)?;
        if !page.has_more {
            break;
        }
        before = Some(page.shifts.last().ok_or(FAILED)?.shift_id);
    }
    // Tagesbericht und Datumssuche für jeden Buchungstag. Zusammen müssen die
    // Berichte jede Journalzeile und jeden Beleg genau einmal enthalten. Der
    // reguläre Bericht des Inbetriebnahmetags beginnt mit dem Startbeleg; der
    // Demo-Abschnitt davor wird als eigener Zeitraum `[Tagesbeginn, Start)`
    // geprüft, für den der Bericht nicht abgeschnitten wird.
    let start = fiscal["startReceipt"]["createdAt"]
        .as_str()
        .map(|at| {
            at.parse::<jiff::Timestamp>()
                .map(|t| {
                    t.to_zoned(jiff::tz::TimeZone::UTC)
                        .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
                        .to_string()
                })
                .map_err(|_| FAILED.to_owned())
        })
        .transpose()?;
    let mut entries = 0usize;
    let mut receipts = 0usize;
    for day in restored.booking_days(work)? {
        let (from, to) = vienna_day_bounds(&day)?;
        let mut ranges = vec![(from.clone(), to.clone())];
        if let Some(start) = start.as_ref().filter(|at| **at > from && **at < to) {
            ranges.push((from.clone(), start.clone()));
        }
        for (from, to) in ranges {
            let report = restored.daily_report(work, &from, &to)?;
            entries += report.journal.len();
            receipts += report.receipts.len();
        }
        let mut query = SalesQuery {
            date: Some(day),
            ..SalesQuery::default()
        };
        loop {
            let page = restored.search_sales(work, query.clone())?;
            if !page.has_more {
                break;
            }
            query.before_id = Some(page.sales.last().ok_or(FAILED)?.sale_id);
        }
    }
    drop(restored);
    let ledger =
        Connection::open_with_flags(work.join("demo.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| FAILED)?;
    let count = |query: &str| -> Result<usize, String> {
        ledger
            .query_row(query, [], |r| r.get::<_, i64>(0))
            .ok()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| FAILED.to_owned())
    };
    if entries != count("SELECT COUNT(*) FROM journal_entries")?
        || receipts != count("SELECT COUNT(*) FROM sales")?
        || originals != count("SELECT COUNT(*) FROM sales WHERE is_reversal = 0")?
    {
        return Err(FAILED.into());
    }
    Ok(Probe {
        register_id,
        last_fiscal_receipt,
        sales: receipts,
        parked,
    })
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> Result<(), String> {
    io(File::open(dir).and_then(|f| f.sync_all()))
}
#[cfg(not(unix))]
fn sync_dir(_: &Path) -> Result<(), String> {
    Ok(())
}

fn publish(register: &Register, dir: &Path, root: &Path, stamp: u128) -> Result<(), String> {
    let stage = root.join(format!(".neu-{stamp}"));
    io(fs::create_dir(&stage))?;
    let result = (|| {
        let generation = register.backup(dir, &stage)?;
        let work = stage.join("probe");
        trial_restore(&stage, &work)?;
        io(fs::remove_dir_all(work))?;
        io(fs::write(
            stage.join("geprueft"),
            format!("{stamp} {generation}"),
        ))?;
        for name in ["demo.sqlite3", "checkout.sqlite3", "geprueft"] {
            io(File::options()
                .write(true)
                .open(stage.join(name))
                .and_then(|f| f.sync_all()))?;
        }
        sync_dir(&stage)?;
        io(fs::rename(&stage, root.join(format!("stand-{stamp}"))))?;
        sync_dir(root)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}

/// Prüft Datenbankpaar, Prüfvermerk und Zugehörigkeit zur aktuellen Kasse.
fn own_checked(ts: u128, path: &Path, token: &str) -> Option<i64> {
    for name in ["demo.sqlite3", "checkout.sqlite3", "geprueft"] {
        if !fs::symlink_metadata(path.join(name)).ok()?.is_file() {
            return None;
        }
    }
    let saved = verify_backup(path).ok()?;
    if fs::read_to_string(path.join("geprueft")).ok()? != format!("{ts} {saved}") {
        return None;
    }
    let id =
        Connection::open_with_flags(path.join("demo.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|db| {
                db.query_row("SELECT token FROM register_pair WHERE slot=1", [], |r| {
                    r.get::<_, String>(0)
                })
            })
            .ok()?;
    (id == token).then_some(saved)
}

/// Bei intakter Datenbankstruktur können z. B. Artikeldaten unlesbar sein.
/// Lokale Kopierfehler erlauben keine Aussage über den Sicherungsstand.
fn restorable_generation(
    ts: u128,
    path: &Path,
    token: &str,
    work: &Path,
) -> Result<Option<i64>, String> {
    let Some(saved) = own_checked(ts, path, token) else {
        return Ok(None);
    };
    io(fs::create_dir(work))?;
    let result = probe_checked(path, work);
    io(fs::remove_dir_all(work))?;
    match result {
        Err(ProbeFailure::Local(_)) => Err(FAILED.into()),
        Err(ProbeFailure::Check(_)) => Ok(None),
        Ok(_) => Ok(Some(saved)),
    }
}

pub fn maintain(register: &Register, dir: &Path) -> Result<Status, String> {
    let _guard = RUNNING.lock().map_err(|_| FAILED)?;
    maintain_at(register, dir, SystemTime::now())
}

fn maintain_at(register: &Register, dir: &Path, now: SystemTime) -> Result<Status, String> {
    let (token, generation) = register.backup_identity(dir)?;
    let root = dir.join("sicherungen");
    io(private_directory(&root))?;
    let stamp = now
        .duration_since(UNIX_EPOCH)
        .map_err(|_| FAILED)?
        .as_nanos();
    let mut sets = Vec::new();
    let mut cleanup_failed = false;
    for entry in io(fs::read_dir(&root))? {
        let entry = io(entry)?;
        // Symbolische Links werden nie verfolgt oder entfernt.
        if !io(entry.file_type())?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with(".neu-") {
            // Verwaister Zwischenstand eines abgebrochenen Laufs. Unter RUNNING
            // und der exklusiven Kassensperre schreibt niemand mehr hinein.
            cleanup_failed |= fs::remove_dir_all(entry.path()).is_err();
            continue;
        }
        if let Some(ts) = name
            .strip_prefix("stand-")
            .and_then(|s| s.parse::<u128>().ok())
            .filter(|ts| name == format!("stand-{ts}"))
        {
            sets.push((ts, entry.path()));
        }
    }
    sets.sort_unstable_by_key(|s| std::cmp::Reverse(s.0));
    let work = root.join(format!(".neu-probe-{stamp}"));
    // Den jüngsten wiederherstellbaren eigenen Stand innerhalb der Frist
    // suchen. Die Bereinigung setzt danach beim nächsten Kandidaten fort.
    let mut remaining = sets.as_slice();
    let mut recent = None;
    while let Some(((ts, path), rest)) = remaining.split_first() {
        if *ts <= stamp && stamp - ts >= MAX_AGE.as_nanos() {
            break;
        }
        remaining = rest;
        if *ts > stamp {
            continue;
        }
        recent = restorable_generation(*ts, path, &token, &work)?;
        if recent.is_some() {
            break;
        }
    }

    let current = recent == Some(generation);
    if !current && publish(register, dir, &root, stamp).is_err() {
        return Ok(Status {
            overdue: recent.is_none(),
            failed: true,
            cleanup_failed,
        });
    }

    // Auch ohne neue Generation eine fehlgeschlagene Bereinigung wiederholen.
    // Zur aktuellen Sicherung kommen zwei Vorgänger. Bei einer neuen Generation
    // ist der soeben geprüfte ältere Stand bereits der erste davon.
    let keep = if !current && recent.is_some() { 1 } else { 2 };
    cleanup_failed |= prune(remaining, keep, &token, &work).is_err();
    Ok(Status {
        overdue: recent.is_none() && !sets.is_empty(),
        failed: false,
        cleanup_failed,
    })
}

fn prune(
    sets: &[(u128, PathBuf)],
    mut keep: usize,
    token: &str,
    work: &Path,
) -> Result<(), String> {
    if sets.len() <= keep {
        return Ok(());
    }
    for (ts, path) in sets {
        if restorable_generation(*ts, path, token, work)?.is_none() {
            continue;
        }
        if keep > 0 {
            keep -= 1;
        } else {
            io(fs::remove_dir_all(path))?;
        }
    }
    Ok(())
}

mod protected;
pub(crate) use protected::{step, write_error};
// Schnittstelle für die Tauri-Kommandos der Projektleitung.
pub use protected::{export_protected, inspect_protected, restore_protected, BackupSummary};

#[cfg(test)]
pub(crate) mod fiscal_tests;

#[cfg(test)]
mod retention_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_changed_catalog_and_warn_when_overdue() {
        let now = SystemTime::now();
        let dir = std::env::temp_dir().join(format!(
            "imbuss-check-{}",
            now.duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let reg = Register::default();
        reg.recover(&dir).unwrap();
        assert!(!maintain_at(&reg, &dir, now).unwrap().failed);
        let mut catalog = reg.get_catalog(&dir).unwrap();
        catalog.products[0].visible = false;
        catalog.products[0].button_art = "kaffee".into();
        let saved = reg.save_catalog(&dir, catalog).unwrap();
        let later = now + Duration::from_secs(1);
        assert!(!maintain_at(&reg, &dir, later).unwrap().failed);
        let root = dir.join("sicherungen");
        let ts = later.duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let set = root.join(format!("stand-{ts}"));
        let work = dir.join("test");
        trial_restore(&set, &work).unwrap();
        assert_eq!(Register::default().get_catalog(&work).unwrap(), saved);
        assert_eq!(saved.products[0].button_art, "kaffee");
        let due = later + MAX_AGE;
        let blocker = root.join(format!(
            ".neu-{}",
            due.duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        File::create(&blocker).unwrap();
        let status = maintain_at(&reg, &dir, due).unwrap();
        assert!(status.failed && status.overdue);
        assert!(verify_backup(&set).is_ok());
        fs::remove_file(blocker).unwrap();
        let status = maintain_at(&reg, &dir, due).unwrap();
        assert!(!status.failed && status.overdue);
        drop(reg);
        fs::remove_dir_all(dir).unwrap();
    }
    fn temp_dir(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "imbuss-backup-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[cfg(unix)]
    fn rename_business(reg: &Register, dir: &Path, name: &str) {
        let mut business = reg.business(dir).unwrap();
        business.name = name.into();
        reg.save_business(dir, business).unwrap();
    }

    /// Befund f-mxuvlds1srka: Ein abgebrochener Lauf hinterlässt eine
    /// vollständige Kopie unter `.neu-*`. Der nächste Lauf entfernt sie unter
    /// der Sperre; Links und fremde Einträge bleiben unberührt.
    #[test]
    fn interrupted_staging_directories_are_removed() {
        let now = SystemTime::now();
        let dir = temp_dir("staging");
        let reg = Register::default();
        reg.recover(&dir).unwrap();
        let root = dir.join("sicherungen");
        private_directory(&root).unwrap();
        // Zustand nach Abbruch während publish: Kopie samt Probe-Verzeichnis.
        let stale = root.join(".neu-17");
        reg.backup(&dir, &stale).unwrap();
        trial_restore(&stale, &stale.join("probe")).unwrap();
        let outside = dir.join("fremd");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("bleibt"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join(".neu-link")).unwrap();
        fs::create_dir(root.join("anderes")).unwrap();
        let status = maintain_at(&reg, &dir, now).unwrap();
        assert!(!status.failed && !status.cleanup_failed);
        assert!(!stale.exists());
        assert!(outside.join("bleibt").is_file());
        assert!(root.join("anderes").is_dir());
        let names: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with(".neu-") && n != ".neu-link")
            .collect();
        assert!(names.is_empty(), "{names:?}");
        drop(reg);
        fs::remove_dir_all(dir).unwrap();
    }

    /// Befund f-mxuvlds198ju: Ein Fehler beim Entfernen alter Stände ändert
    /// nichts am Erfolg der neuen, geprüften Sicherung.
    #[cfg(unix)]
    #[test]
    fn retention_failure_keeps_new_backup_successful() {
        use std::os::unix::fs::PermissionsExt;
        let start = SystemTime::now();
        let dir = temp_dir("retention");
        let reg = Register::default();
        reg.recover(&dir).unwrap();
        let root = dir.join("sicherungen");
        let stamp = |t: SystemTime| t.duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let mut times = Vec::new();
        for i in 0..3u64 {
            let at = start + Duration::from_secs(i);
            rename_business(&reg, &dir, &format!("Stand {i}"));
            let status = maintain_at(&reg, &dir, at).unwrap();
            assert!(!status.failed && !status.cleanup_failed);
            times.push(at);
        }
        let oldest = root.join(format!("stand-{}", stamp(times[0])));
        // Ohne Schreibrecht lässt sich der älteste Stand nicht entfernen.
        fs::set_permissions(&oldest, fs::Permissions::from_mode(0o500)).unwrap();
        let enforced = fs::write(oldest.join("test"), "x").is_err();
        rename_business(&reg, &dir, "Stand 3");
        let at = start + Duration::from_secs(3);
        let status = maintain_at(&reg, &dir, at).unwrap();
        assert!(!status.failed && !status.overdue);
        assert_eq!(status.cleanup_failed, enforced);
        let newest = root.join(format!("stand-{}", stamp(at)));
        assert!(verify_backup(&newest).is_ok());
        assert!(newest.join("geprueft").is_file());
        assert_eq!(oldest.exists(), enforced);
        // Derselbe Stand ist aktuell, aber der Bereinigungsfehler bleibt sichtbar.
        let status = maintain_at(&reg, &dir, at + Duration::from_secs(1)).unwrap();
        assert!(!status.failed && !status.overdue);
        assert_eq!(status.cleanup_failed, enforced);
        assert_eq!(oldest.exists(), enforced);
        if enforced {
            fs::set_permissions(&oldest, fs::Permissions::from_mode(0o700)).unwrap();
        }
        // Ohne neue Generation erneut bereinigen, ohne eine Kopie anzulegen.
        let status = maintain_at(&reg, &dir, start + Duration::from_secs(5)).unwrap();
        assert!(!status.failed && !status.overdue && !status.cleanup_failed);
        assert!(!oldest.exists());
        for t in [times[1], times[2], at] {
            assert!(verify_backup(&root.join(format!("stand-{}", stamp(t)))).is_ok());
        }
        let sets = fs::read_dir(&root)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_str()
                    .unwrap()
                    .starts_with("stand-")
            })
            .count();
        assert_eq!(sets, 3);
        drop(reg);
        fs::remove_dir_all(dir).unwrap();
    }
}
