//! Ein Satz gilt erst nach einer Probe-Wiederherstellung als Sicherung.
use crate::checkout::{private_directory, verify_backup, Register};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{
    fs::{self, File},
    path::Path,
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
}

fn io<T>(result: std::io::Result<T>) -> Result<T, String> {
    result.map_err(|_| FAILED.to_owned())
}

fn trial_restore(source: &Path, work: &Path) -> Result<(), String> {
    private_directory(work).map_err(|_| FAILED)?;
    for name in ["demo.sqlite3", "checkout.sqlite3"] {
        io(fs::copy(source.join(name), work.join(name)))?;
    }
    // Gleicher Startweg wie auf einem Ersatzgerät, ohne Zugriff auf den Live-Bestand.
    let restored = Register::default();
    restored.recover(work)?;
    restored.get_catalog(work)?;
    restored.list_parked_orders(work)?;
    let mut before = None;
    loop {
        let page = restored.list_sales(work, before)?;
        if !page.has_more {
            break;
        }
        before = Some(page.sales.last().ok_or(FAILED)?.sale_id);
    }
    Ok(())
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
    for entry in io(fs::read_dir(&root))? {
        let entry = io(entry)?;
        if !io(entry.file_type())?.is_dir() {
            continue;
        }
        if let Some(ts) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.strip_prefix("stand-")?.parse::<u128>().ok())
        {
            sets.push((ts, entry.path()));
        }
    }
    sets.sort_unstable_by_key(|s| std::cmp::Reverse(s.0));
    // Eine abgelaufene oder beschädigte Sicherung darf keine Warnung unterdrücken.
    let mut overdue = true;
    for (ts, path) in &sets {
        if *ts > stamp || stamp - ts >= MAX_AGE.as_nanos() {
            continue;
        }
        let Ok(saved) = verify_backup(path) else {
            continue;
        };
        if fs::read_to_string(path.join("geprueft")).ok() != Some(format!("{ts} {saved}")) {
            continue;
        }
        let id = Connection::open_with_flags(
            path.join("demo.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .and_then(|db| {
            db.query_row("SELECT token FROM register_pair WHERE slot=1", [], |r| {
                r.get::<_, String>(0)
            })
        });
        if id.as_ref().ok() != Some(&token) {
            continue;
        }
        overdue = false;
        if saved == generation {
            return Ok(Status {
                overdue: false,
                failed: false,
            });
        }
        break;
    }
    if publish(register, dir, &root, stamp).is_err() {
        return Ok(Status {
            overdue,
            failed: true,
        });
    }
    // Erst nach erfolgreicher Veröffentlichung die zwei jüngsten Vorgänger behalten.
    for (ts, path) in sets.iter().skip(2) {
        if let Ok(saved) = verify_backup(path) {
            if fs::read_to_string(path.join("geprueft")).ok() != Some(format!("{ts} {saved}")) {
                continue;
            }
            io(fs::remove_dir_all(path))?;
        }
    }
    Ok(Status {
        overdue: overdue && !sets.is_empty(),
        failed: false,
    })
}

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
        let saved = reg.save_catalog(&dir, catalog).unwrap();
        let later = now + Duration::from_secs(1);
        assert!(!maintain_at(&reg, &dir, later).unwrap().failed);
        let root = dir.join("sicherungen");
        let ts = later.duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let set = root.join(format!("stand-{ts}"));
        let work = dir.join("test");
        trial_restore(&set, &work).unwrap();
        assert_eq!(Register::default().get_catalog(&work).unwrap(), saved);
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
}
