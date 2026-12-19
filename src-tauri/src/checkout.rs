//! Ein unabhängiges Journal übersteht auch eine Schreibsperre der Verkaufsdatenbank.
//! Erst die nächste Bestellung ersetzt einen bestätigten Vorgang. Ein verlorener
//! IPC-Rückgabewert lässt sich deshalb auch nach einem Prozessabbruch abgleichen.
use crate::{
    catalog,
    store::{
        open_database, parse_journal_request, ParkedOrder, ReverseSaleRequest, SaleRecord,
        SaleRequest, SaleResult, Store,
    },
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
    #[serde(rename = "reversedBySaleId")]
    reversed_by_sale_id: Option<i64>,
}

struct Session {
    store: Store,
    journal: Connection,
}

#[derive(Default)]
struct RegisterState {
    session: Option<Session>,
    blocked: bool,
    // Auch beim Neuöffnen nach einem Schreibfehler bleibt die Kasse exklusiv.
    lock: Option<File>,
}

#[derive(Default)]
pub struct Register(Mutex<RegisterState>);

impl Register {
    pub fn recover(&self, dir: &Path) -> Result<Option<Checkout>, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        // Nach einem E/A-Fehler niemals die alte Verbindung weiterverwenden.
        state.session = None;
        state.blocked = true;
        let session = Session::open(dir, &mut state.lock)?;
        let current = session.current()?;
        state.session = Some(session);
        state.blocked = false;
        Ok(current)
    }

    pub fn save(
        &self,
        request: SaleRequest,
        previous_id: Option<String>,
    ) -> Result<SaleResult, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        // Bei jedem Fehler bleibt die Kasse bis zum erfolgreichen Abgleich gesperrt.
        let session = if state.blocked {
            None
        } else {
            state.session.take()
        }
        .ok_or(UNKNOWN)?;
        let outcome = session
            .prepare(&request, previous_id.as_deref())
            .and_then(|()| session.store.save_demo_sale(request).map_err(storage_error));
        match outcome {
            Ok(result) => {
                state.session = Some(session);
                Ok(result)
            }
            Err(error) => {
                state.blocked = true;
                Err(error)
            }
        }
    }

    fn with_session<T>(
        &self,
        dir: &Path,
        require_settled: bool,
        action: impl FnOnce(&Session) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        if state.blocked {
            return Err(UNKNOWN.into());
        }
        if state.session.is_none() {
            let session = Session::open(dir, &mut state.lock)?;
            state.session = Some(session);
        }
        let session = state.session.as_ref().ok_or(UNAVAILABLE)?;
        if require_settled {
            session.ensure_settled()?;
        }
        action(session)
    }

    pub fn park_order(&self, dir: &Path, order: ParkedOrder) -> Result<ParkedOrder, String> {
        self.with_session(dir, true, |session| {
            session.store.park_order(&order).map_err(financial_error)
        })
    }

    pub fn list_parked_orders(&self, dir: &Path) -> Result<Vec<ParkedOrder>, String> {
        self.with_session(dir, false, |session| {
            session.store.list_parked_orders().map_err(financial_error)
        })
    }

    pub fn get_parked_order(&self, dir: &Path, id: &str) -> Result<Option<ParkedOrder>, String> {
        self.with_session(dir, false, |session| {
            session.store.get_parked_order(id).map_err(financial_error)
        })
    }

    pub fn list_sales(&self, dir: &Path) -> Result<Vec<SaleRecord>, String> {
        self.with_session(dir, false, |session| {
            session.store.list_sales().map_err(financial_error)
        })
    }

    pub fn reverse_sale(
        &self,
        dir: &Path,
        request: ReverseSaleRequest,
    ) -> Result<SaleResult, String> {
        self.with_session(dir, true, |session| {
            session
                .store
                .reverse_sale(&request)
                .map_err(financial_error)
        })
    }
}

fn storage_error(message: String) -> String {
    if message.contains("database is locked") || message.contains("database table is locked") {
        LOCKED.into()
    } else {
        UNKNOWN.into()
    }
}

/// Bei Park-, Listen- und Stornooperationen rollt SQLite eine fehlgeschlagene
/// Transaktion vollständig zurück; fachliche Fehlermeldungen bleiben erhalten.
fn financial_error(message: String) -> String {
    if message.contains("database is locked") || message.contains("database table is locked") {
        LOCKED.into()
    } else {
        message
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
    fn open(dir: &Path, guard: &mut Option<File>) -> Result<Self, String> {
        private_directory(dir).map_err(|_| UNAVAILABLE)?;
        if guard.is_none() {
            let lock = File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join("register.lock"))
                .map_err(|_| UNAVAILABLE)?;
            lock.try_lock()
                .map_err(|_| "Die Kasse ist bereits geöffnet. Schließen Sie das andere Fenster.")?;
            *guard = Some(lock);
        }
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
        Ok(Self { store, journal })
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
        let request = parse_journal_request(&json).map_err(|_| UNKNOWN)?;
        let result = self.store.status(&request).map_err(storage_error)?;
        let reversed_by_sale_id = match &result {
            Some(sale) => self
                .store
                .reversal_id(sale.sale_id)
                .map_err(storage_error)?,
            None => None,
        };
        Ok(Some(Checkout {
            request,
            result,
            reversed_by_sale_id,
        }))
    }

    fn ensure_settled(&self) -> Result<(), String> {
        if let Some(current) = self.current()? {
            if current.result.is_none() {
                return Err(UNKNOWN.into());
            }
        }
        Ok(())
    }

    fn prepare(&self, request: &SaleRequest, previous_id: Option<&str>) -> Result<(), String> {
        catalog::check_lines(&request.lines)?;
        // Prüft auch Menge, Buchungs-ID, Zahlungen und Konflikte mit älteren Verkäufen.
        let saved = self.store.status(request).map_err(storage_error)?.is_some();
        match self.current()? {
            Some(current) if &current.request == request => return Ok(()),
            _ if saved => return Err(UNKNOWN.into()),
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
    use crate::store::{Payment, PaymentMethod, SaleLine};
    use std::path::PathBuf;

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "imbuss-session-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&path);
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
        let product = catalog::product("bosna").unwrap();
        SaleRequest {
            request_id: id.into(),
            lines: vec![SaleLine {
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
                method: PaymentMethod::Cash,
                amount_cents: product.unit_price_cents,
                tendered_cents: product.unit_price_cents,
                confirmed: true,
            }],
            parked_order_id: None,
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
        assert!(Register::default().recover(&dir.0).is_err());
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
        assert!(restarted.save(bosna("lost"), Some("new".into())).is_err());
        assert_eq!(
            restarted.recover(&dir.0).unwrap().unwrap().result,
            Some(next)
        );
    }

    #[test]
    fn full_request_mismatch_cannot_reuse_a_confirmed_sale() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        let first = register.save(bosna("full"), None).unwrap();

        // Gleiche ID, gleiche Positionen und Summe, aber andere Zahlungsart.
        let mut tampered = bosna("full");
        tampered.payments = vec![Payment {
            method: PaymentMethod::Card,
            amount_cents: first.total_cents,
            tendered_cents: first.total_cents,
            confirmed: true,
        }];
        assert!(register
            .with_session(&dir.0, false, |session| session.store.status(&tampered))
            .is_err());

        // Ein manipuliertes Journal darf den bestätigten Verkauf nicht als
        // Bestätigung für eine abweichende Anfrage ausweisen.
        let conn = Connection::open(dir.0.join("checkout.sqlite3")).unwrap();
        let json = serde_json::to_string(&tampered).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO checkout(slot, request) VALUES(1, ?1)",
            [json],
        )
        .unwrap();
        drop(conn);
        assert_eq!(register.recover(&dir.0).unwrap_err(), UNKNOWN);
        // Nach Wiederherstellung der ursprünglichen Journalanfrage wird die
        // bestätigte Buchung wieder korrekt erkannt.
        let conn = Connection::open(dir.0.join("checkout.sqlite3")).unwrap();
        let original = serde_json::to_string(&bosna("full")).unwrap();
        conn.execute(
            "UPDATE checkout SET request = ?1 WHERE slot = 1",
            [original],
        )
        .unwrap();
        drop(conn);
        let still = register.recover(&dir.0).unwrap().unwrap();
        assert_eq!(still.request, bosna("full"));
        assert_eq!(still.result, Some(first));
    }

    #[test]
    fn legacy_phase_one_journal_is_resumed_and_matched() {
        let dir = Directory::new();
        {
            let conn = Connection::open(dir.0.join("demo.sqlite3")).unwrap();
            conn.execute_batch(include_str!("../migrations/0001_init.sql"))
                .unwrap();
            conn.execute_batch(
                "INSERT INTO sales (request_id, created_at, is_demo_bar_sale, total_cents) \
                 VALUES ('old-req', '2026-01-01T00:00:00.000Z', 1, 490); \
                 INSERT INTO sale_lines \
                 (sale_id, line_index, product_id, name, unit_price_cents, quantity, line_total_cents) \
                 VALUES (1, 0, 'bosna', 'Bosna', 490, 1, 490);",
            )
            .unwrap();
        }
        {
            let journal = Connection::open(dir.0.join("checkout.sqlite3")).unwrap();
            journal
                .execute_batch(
                    "PRAGMA synchronous=EXTRA;
                     CREATE TABLE IF NOT EXISTS checkout (
                         slot INTEGER PRIMARY KEY CHECK(slot=1), request TEXT NOT NULL
                     );",
                )
                .unwrap();
            journal
                .execute(
                    "INSERT INTO checkout(slot, request) VALUES(1, ?1)",
                    [r#"{"requestId":"old-req","lines":[{"productId":"bosna","name":"Bosna","unitPriceCents":490,"quantity":1}]}"#],
                )
                .unwrap();
        }
        let register = Register::default();
        let recovered = register.recover(&dir.0).unwrap().unwrap();
        assert_eq!(recovered.request.request_id, "old-req");
        assert_eq!(recovered.request.lines[0].line_id, "legacy-0");
        assert_eq!(recovered.request.payments.len(), 1);
        assert_eq!(recovered.result.as_ref().unwrap().sale_id, 1);
        assert_eq!(recovered.result.as_ref().unwrap().total_cents, 490);
    }

    #[test]
    fn parked_orders_and_reversals_are_available_through_register() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        let order = ParkedOrder {
            id: "p1".into(),
            name: "Tisch 1".into(),
            lines: bosna("draft").lines.clone(),
            note: "ohne Zwiebel".into(),
            discount_cents: 0,
        };
        register.park_order(&dir.0, order.clone()).unwrap();
        assert_eq!(
            register.get_parked_order(&dir.0, "p1").unwrap(),
            Some(order)
        );
        assert_eq!(register.list_parked_orders(&dir.0).unwrap().len(), 1);

        let sale = register.save(bosna("sale"), None).unwrap();
        assert!(register.list_sales(&dir.0).unwrap()[0].payments.len() == 1);
        let reversal = register
            .reverse_sale(
                &dir.0,
                ReverseSaleRequest {
                    request_id: "rev".into(),
                    sale_id: sale.sale_id,
                    reason: "Reklamation".into(),
                },
            )
            .unwrap();
        assert_eq!(reversal.total_cents, -sale.total_cents);
        assert_eq!(
            register
                .recover(&dir.0)
                .unwrap()
                .unwrap()
                .reversed_by_sale_id,
            Some(reversal.sale_id)
        );
    }
}
