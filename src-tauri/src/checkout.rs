//! Ein unabhängiges Journal übersteht auch eine Schreibsperre der Verkaufsdatenbank.
//! Erst die nächste Bestellung ersetzt einen bestätigten Vorgang. Ein verlorener
//! IPC-Rückgabewert lässt sich deshalb auch nach einem Prozessabbruch abgleichen.
use crate::{
    catalog,
    store::{open_database, SaleRequest, SaleResult, Store},
};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::{
    fs::{self, File},
    path::Path,
    sync::Mutex,
};

pub const UNAVAILABLE: &str =
    "Der lokale Speicher ist nicht verfügbar. Prüfen Sie Schreibrechte und freien Speicherplatz.";
const UNKNOWN: &str =
    "Buchungsstatus ungeklärt. Prüfen Sie den Speicher und gleichen Sie den Verkauf erneut ab.";
const LOCKED: &str = "Die Datenbank ist gesperrt. Schließen Sie andere Zugriffe und prüfen Sie den Buchungsstatus erneut.";

#[derive(Debug, Serialize)]
pub struct Checkout {
    request: SaleRequest,
    result: Option<SaleResult>,
}

struct Session {
    store: Store,
    journal: Connection,
    _lock: File,
}

#[derive(Default)]
pub struct Register(Mutex<Option<Session>>);

impl Register {
    pub fn recover(&self, dir: &Path) -> Result<Option<Checkout>, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        // Nach einem E/A-Fehler niemals die alte Verbindung weiterverwenden.
        *state = None;
        let session = Session::open(dir)?;
        let current = session.current()?;
        *state = Some(session);
        Ok(current)
    }

    pub fn save(
        &self,
        request: SaleRequest,
        previous_id: Option<String>,
    ) -> Result<SaleResult, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        // Bei jedem Fehler bleibt die Kasse bis zum erfolgreichen Abgleich gesperrt.
        let session = state.take().ok_or(UNKNOWN)?;
        session.prepare(&request, previous_id.as_deref())?;
        let result = session
            .store
            .save_demo_sale(request)
            .map_err(storage_error)?;
        *state = Some(session);
        Ok(result)
    }
}

fn storage_error(message: String) -> String {
    if message.contains("database is locked") || message.contains("database table is locked") {
        LOCKED.into()
    } else {
        UNKNOWN.into()
    }
}

fn private_directory(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !fs::symlink_metadata(dir)?.is_dir() {
            return Err(std::io::Error::other("Ungültiges Kassenverzeichnis"));
        }
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

impl Session {
    fn open(dir: &Path) -> Result<Self, String> {
        private_directory(dir).map_err(|_| UNAVAILABLE)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("register.lock"))
            .map_err(|_| UNAVAILABLE)?;
        lock.try_lock()
            .map_err(|_| "Die Kasse ist bereits geöffnet. Schließen Sie das andere Fenster.")?;
        let store = Store::open(&dir.join("demo.sqlite3")).map_err(|_| UNAVAILABLE)?;
        let journal = open_database(&dir.join("checkout.sqlite3")).map_err(|_| UNAVAILABLE)?;
        journal
            .execute_batch(
                "PRAGMA synchronous=EXTRA;
             CREATE TABLE IF NOT EXISTS checkout (
                 slot INTEGER PRIMARY KEY CHECK(slot=1), request TEXT NOT NULL
             );",
            )
            .map_err(|_| UNAVAILABLE)?;
        Ok(Self {
            store,
            journal,
            _lock: lock,
        })
    }

    fn current(&self) -> Result<Option<Checkout>, String> {
        let json: Option<String> = self
            .journal
            .query_row("SELECT request FROM checkout WHERE slot=1", [], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|_| UNKNOWN)?;
        let Some(json) = json else { return Ok(None) };
        let request: SaleRequest = serde_json::from_str(&json).map_err(|_| UNKNOWN)?;
        catalog::check_lines(&request.lines)?;
        let result = self.store.status(&request).map_err(storage_error)?;
        Ok(Some(Checkout { request, result }))
    }

    fn prepare(&self, request: &SaleRequest, previous_id: Option<&str>) -> Result<(), String> {
        catalog::check_lines(&request.lines)?;
        // Prüft auch Menge, Buchungs-ID und Konflikte mit älteren Verkäufen.
        self.store.status(request).map_err(storage_error)?;
        match self.current()? {
            Some(current) if &current.request == request => return Ok(()),
            Some(current)
                if current.result.is_some()
                    && previous_id == Some(current.request.request_id.as_str()) => {}
            None if previous_id.is_none() => {}
            _ => return Err(UNKNOWN.into()),
        }
        let json = serde_json::to_string(request).map_err(|_| UNKNOWN)?;
        self.journal
            .execute(
                "INSERT OR REPLACE INTO checkout(slot, request) VALUES(1, ?1)",
                [json],
            )
            .map_err(|_| UNKNOWN)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SaleLine;
    use std::path::PathBuf;

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "imbuss-session-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn bosna(id: &str) -> SaleRequest {
        SaleRequest {
            request_id: id.into(),
            lines: vec![SaleLine {
                product_id: "bosna".into(),
                name: "Bosna".into(),
                unit_price_cents: 490,
                quantity: 1,
            }],
        }
    }

    #[cfg(unix)]
    #[test]
    fn restricts_new_and_existing_data_directories() {
        use std::os::unix::fs::PermissionsExt;
        let temp = Directory::new();
        let dir = temp.0.join("kasse");
        for existing in [false, true] {
            if existing {
                fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
            }
            let register = Register::default();
            register.recover(&dir).unwrap();
            register.save(bosna("test"), None).unwrap();
            for name in [
                "demo.sqlite3",
                "demo.sqlite3-wal",
                "demo.sqlite3-shm",
                "checkout.sqlite3",
            ] {
                assert_eq!(
                    fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o777,
                    0o600,
                    "{name}"
                );
            }
            assert_eq!(
                fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
    }

    #[test]
    fn storage_error_at_start_blocks_sales_until_retry() {
        let temp = Directory::new();
        let dir = temp.0.join("kasse");
        fs::write(&dir, b"x").unwrap();
        let register = Register::default();
        assert_eq!(register.recover(&dir).unwrap_err(), UNAVAILABLE);
        assert!(register.save(bosna("one"), None).is_err());
        fs::remove_file(&dir).unwrap();
        assert!(register.recover(&dir).unwrap().is_none());
        register.save(bosna("one"), None).unwrap();
    }

    #[test]
    fn failed_commit_requires_reopening_and_resuming_the_original_checkout() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        // Aufgeschobener Fremdschlüssel lässt alle INSERTs zu und scheitert erst bei COMMIT.
        let conn = Connection::open(dir.0.join("demo.sqlite3")).unwrap();
        conn.execute_batch("
            CREATE TABLE fault (id INTEGER REFERENCES sales(id) DEFERRABLE INITIALLY DEFERRED);
            CREATE TRIGGER fail_commit AFTER INSERT ON sales BEGIN INSERT INTO fault VALUES(-1); END;
        ").unwrap();
        assert_eq!(register.save(bosna("a"), None).unwrap_err(), UNKNOWN);
        conn.execute_batch("DROP TRIGGER fail_commit").unwrap();
        assert!(register.save(bosna("a"), None).is_err());
        let open = register.recover(&dir.0).unwrap().unwrap();
        assert_eq!(open.request, bosna("a"));
        assert_eq!(open.result, None);
        assert!(register.save(bosna("b"), None).is_err());
        drop(register);
        let restarted = Register::default();
        let open = restarted.recover(&dir.0).unwrap().unwrap();
        let saved = restarted.save(open.request, None).unwrap();
        assert_eq!(saved.total_cents, 490);
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM sales", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn reload_and_restart_recover_lost_confirmation_before_next_sale() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        assert!(Register::default().recover(&dir.0).is_err());
        let first = register.save(bosna("lost"), None).unwrap();
        assert_eq!(
            register.recover(&dir.0).unwrap().unwrap().result,
            Some(first.clone())
        );
        drop(register);
        let restarted = Register::default();
        let recovered = restarted.recover(&dir.0).unwrap().unwrap();
        assert_eq!(recovered.request, bosna("lost"));
        assert_eq!(recovered.result, Some(first.clone()));
        assert_eq!(restarted.save(bosna("lost"), None).unwrap(), first);
        assert!(restarted.save(bosna("stale"), None).is_err());
        restarted.recover(&dir.0).unwrap();
        let next = restarted.save(bosna("new"), Some("lost".into())).unwrap();
        assert_eq!(next.sale_id, first.sale_id + 1);
    }
}
