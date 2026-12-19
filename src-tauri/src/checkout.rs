//! Ein unabhängiges Journal übersteht auch eine Schreibsperre der Verkaufsdatenbank.
//! Erst die nächste Bestellung ersetzt einen bestätigten Vorgang. Ein verlorener
//! IPC-Rückgabewert lässt sich deshalb auch nach einem Prozessabbruch abgleichen.
#[cfg(test)]
use crate::catalog;
use crate::catalog::Catalog;
use crate::store::{
    open_database, parse_journal_request, ParkedOrder, PaymentMethod, ReverseSaleRequest,
    SaleRequest, SaleResult, SalesPage, Store,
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
    reserved: bool,
    #[serde(rename = "cardConfirmed")]
    card_confirmed: bool,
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

    pub fn reserve(
        &self,
        dir: &Path,
        request: SaleRequest,
        previous_id: Option<String>,
    ) -> Result<String, String> {
        self.with_session(dir, false, |session| {
            session.reserve(request, previous_id.as_deref())
        })
    }

    pub fn confirm_card(&self, dir: &Path, id: &str) -> Result<(), String> {
        self.with_session(dir, false, |session| session.confirm_card(id))
    }

    pub fn release(&self, dir: &Path, id: &str) -> Result<Option<String>, String> {
        self.with_session(dir, false, |session| session.release(id))
    }

    pub fn save(
        &self,
        request: SaleRequest,
        _previous_id: Option<String>,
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
            .prepare(&request)
            .and_then(|()| session.store.save_demo_sale(request).map_err(storage_error));
        match outcome {
            Ok(result) => {
                // Vor Rückmeldung die Verkaufsnummer im unabhängigen Journal verankern.
                if session.acknowledge(&result).is_err() {
                    state.blocked = true;
                    return Err(UNKNOWN.into());
                }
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

    pub fn get_catalog(&self, dir: &Path) -> Result<Catalog, String> {
        self.with_session(dir, false, |session| {
            session.store.get_catalog().map_err(financial_error)
        })
    }

    /// Katalogänderungen sind nur ohne offene oder ungeklärte Zahlung erlaubt.
    pub fn save_catalog(&self, dir: &Path, catalog: Catalog) -> Result<Catalog, String> {
        self.with_session(dir, true, |session| {
            session.store.save_catalog(catalog).map_err(financial_error)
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

    pub fn list_sales(&self, dir: &Path, before: Option<i64>) -> Result<SalesPage, String> {
        self.with_session(dir, false, |session| {
            session
                .store
                .list_sales_page(before)
                .map_err(financial_error)
        })
    }

    pub fn discard(&self, dir: &Path, id: &str) -> Result<(), String> {
        self.with_session(dir, true, |session| {
            session
                .store
                .discard_parked_order(id)
                .map_err(financial_error)
        })
    }

    pub fn refund(&self, dir: &Path, id: i64) -> Result<(), String> {
        self.with_session(dir, true, |session| {
            session
                .store
                .confirm_card_refund(id)
                .map_err(financial_error)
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
        let sales_path = dir.join("demo.sqlite3");
        let journal_path = dir.join("checkout.sqlite3");
        let marker = dir.join("register.initialized");
        let initialized = marker.try_exists().map_err(|_| UNAVAILABLE)?;
        let sales_exists = sales_path.try_exists().map_err(|_| UNAVAILABLE)?;
        let journal_exists = journal_path.try_exists().map_err(|_| UNAVAILABLE)?;
        let empty = |p: &Path| p.metadata().map_or(true, |m| m.len() == 0);
        // Nach abgeschlossener Einrichtung müssen beide Dateien vollständig
        // vorhanden sein. Fehlende oder geleerte Dateien werden nie neu angelegt.
        if initialized
            && (!sales_exists || !journal_exists || empty(&sales_path) || empty(&journal_path))
        {
            return Err(PAIR.into());
        }
        // Auch ohne Marker darf ein verwaistes Journal keine neue
        // Verkaufsdatei erhalten. Das Journal entsteht erst nach dem Ledger.
        if journal_exists && !empty(&journal_path) && (!sales_exists || empty(&sales_path)) {
            return Err(PAIR.into());
        }
        let store = Store::open(&sales_path).map_err(|_| UNAVAILABLE)?;
        let ledger_data = store.has_records().map_err(|_| UNAVAILABLE)?;
        // Buchungen ohne zugehöriges Journal: kein leeres Journal anlegen.
        if ledger_data && (!journal_exists || empty(&journal_path)) {
            return Err(PAIR.into());
        }
        let journal = open_database(&journal_path).map_err(|_| UNAVAILABLE)?;
        journal
            .busy_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| UNAVAILABLE)?;
        journal
            .execute(
                "ATTACH DATABASE ?1 AS ledger",
                [sales_path.to_str().ok_or(UNAVAILABLE)?],
            )
            .map_err(|_| UNAVAILABLE)?;
        journal
            .execute_batch("PRAGMA main.synchronous=EXTRA; PRAGMA ledger.synchronous=FULL;")
            .map_err(|_| UNAVAILABLE)?;
        let (in_journal, in_ledger):(bool,bool)=journal.query_row("SELECT EXISTS(SELECT 1 FROM main.sqlite_master WHERE name='register_pair'), EXISTS(SELECT 1 FROM ledger.sqlite_master WHERE name='register_pair')",[],|row|Ok((row.get(0)?,row.get(1)?))).map_err(|_|PAIR)?;
        let data = ledger_data || has_journal_data(&journal)?;
        // Erststart oder nie abgeschlossene Einrichtung ohne Daten, oder
        // Übernahme einer Altinstallation, deren Verkaufsdatei noch keine
        // Paarkennung trägt. Ein bestehendes Paar wird nie neu angelegt.
        if !initialized && (!data || (!in_ledger && !in_journal)) {
            if data {
                // Vorhandene Buchungen nur mit dem zugehörigen Journal übernehmen.
                let known:bool=journal.query_row("SELECT EXISTS(SELECT 1 FROM main.checkout) OR NOT EXISTS(SELECT 1 FROM ledger.sales)",[],|r|r.get(0)).map_err(|_|PAIR)?;
                if !known {
                    return Err(PAIR.into());
                }
            }
            // Eine dateiübergreifende Transaktion ist bei WAL nicht atomar.
            // Teilweise angelegte Paarkennungen einer nie abgeschlossenen
            // Einrichtung werden deshalb vollständig neu erzeugt.
            let tx = journal.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
            tx.execute_batch("
             CREATE TABLE IF NOT EXISTS main.checkout(slot INTEGER PRIMARY KEY CHECK(slot=1), request TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS main.reservation(slot INTEGER PRIMARY KEY CHECK(slot=1),request TEXT NOT NULL, card_confirmed INTEGER NOT NULL DEFAULT 0 CHECK(card_confirmed IN (0,1)));
             CREATE TABLE IF NOT EXISTS main.released(request_id TEXT PRIMARY KEY,request TEXT NOT NULL,card_confirmed INTEGER NOT NULL,cleared_at TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS main.register_pending(slot INTEGER PRIMARY KEY CHECK(slot=1),token TEXT NOT NULL);
             DROP TABLE IF EXISTS main.register_pair;
             DROP TABLE IF EXISTS ledger.register_pair;
             DELETE FROM main.register_pending;
             CREATE TABLE main.register_pair(slot INTEGER PRIMARY KEY CHECK(slot=1),token TEXT NOT NULL);
             CREATE TABLE ledger.register_pair(slot INTEGER PRIMARY KEY CHECK(slot=1),token TEXT NOT NULL);
             INSERT INTO main.register_pair VALUES(1,hex(randomblob(16)));
             INSERT INTO ledger.register_pair SELECT * FROM main.register_pair;
            ").map_err(|_|UNAVAILABLE)?;
            tx.commit().map_err(|_| UNAVAILABLE)?;
        } else if !(in_journal && in_ledger) {
            return Err(PAIR.into());
        }
        journal
            .execute_batch("CREATE TABLE IF NOT EXISTS main.register_pending(slot INTEGER PRIMARY KEY CHECK(slot=1),token TEXT NOT NULL);")
            .map_err(|_| UNAVAILABLE)?;
        let session = Self { store, journal };
        session.check_pair()?;
        session
            .journal
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS checkout_anchor (
             slot INTEGER PRIMARY KEY CHECK(slot=1), request_id TEXT NOT NULL, sale_id INTEGER
             );",
            )
            .map_err(|_| UNKNOWN)?;
        if !marker.exists() {
            File::create_new(marker)
                .and_then(|f| f.sync_all())
                .map_err(|_| UNAVAILABLE)?;
        }
        Ok(session)
    }

    /// Prüft die gemeinsame Generation beider Dateien und schließt eine durch
    /// Absturz unterbrochene Weiterschaltung ab. Jede Teilweiterschaltung
    /// schreibt nur eine Datei; ein veraltetes oder fremdes Gegenstück passt
    /// weder zur aktuellen noch zur vorgemerkten Generation.
    fn check_pair(&self) -> Result<(), String> {
        type Tokens = (String, String, Option<String>);
        let (journal, ledger, pending): Tokens = self
            .journal
            .query_row(
                "SELECT j.token, s.token, (SELECT token FROM main.register_pending WHERE slot=1) \
                 FROM main.register_pair j, ledger.register_pair s WHERE j.slot=1 AND s.slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|_| PAIR)?
            .ok_or(PAIR)?;
        match pending {
            None if journal == ledger => Ok(()),
            Some(next) if ledger == next || ledger == journal => self.finish_rotation(),
            _ => Err(PAIR.into()),
        }
    }

    /// Zweiter und dritter Schritt der Weiterschaltung: erst die
    /// Verkaufsdatei, dann das Journal übernimmt die vorgemerkte Generation.
    /// Beide Schritte betreffen jeweils nur eine Datei und sind einzeln atomar.
    fn finish_rotation(&self) -> Result<(), String> {
        self.journal
            .execute(
                "UPDATE ledger.register_pair SET token=(SELECT token FROM main.register_pending WHERE slot=1) \
                 WHERE slot=1 AND EXISTS(SELECT 1 FROM main.register_pending WHERE slot=1)",
                [],
            )
            .map_err(|_| UNKNOWN)?;
        let tx = self.journal.unchecked_transaction().map_err(|_| UNKNOWN)?;
        tx.execute_batch(
            "UPDATE main.register_pair SET token=(SELECT token FROM main.register_pending WHERE slot=1) \
             WHERE slot=1 AND EXISTS(SELECT 1 FROM main.register_pending WHERE slot=1);
             DELETE FROM main.register_pending;",
        )
        .map_err(|_| UNKNOWN)?;
        tx.commit().map_err(|_| UNKNOWN.into())
    }

    fn acknowledge(&self, result: &SaleResult) -> Result<(), String> {
        self.journal
            .execute(
                "INSERT OR REPLACE INTO checkout_anchor(slot,request_id,sale_id) VALUES(1,?1,?2)",
                rusqlite::params![result.request_id, result.sale_id],
            )
            .map_err(|_| UNKNOWN)?;
        Ok(())
    }

    fn current(&self) -> Result<Option<Checkout>, String> {
        let current = self.read_checkout()?;
        let anchor: Option<(String, Option<i64>)> = self
            .journal
            .query_row(
                "SELECT request_id,sale_id FROM checkout_anchor WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| UNKNOWN)?;
        if let Some((id, sale)) = anchor {
            let c = current.as_ref().ok_or(PAIR)?;
            if c.request.request_id != id
                || sale.is_some_and(|s| Some(s) != c.result.as_ref().map(|r| r.sale_id))
            {
                return Err(PAIR.into());
            }
        }
        Ok(current)
    }

    fn read_checkout(&self) -> Result<Option<Checkout>, String> {
        self.check_pair()?;
        let reserved: Option<(String, bool)> = self
            .journal
            .query_row(
                "SELECT request,card_confirmed FROM reservation WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| UNKNOWN)?;
        if let Some((json, card_confirmed)) = reserved {
            let request: SaleRequest = serde_json::from_str(&json).map_err(|_| UNKNOWN)?;
            if request.payments.iter().any(|p| p.confirmed)
                || (card_confirmed && !has_card(&request))
                || self
                    .store
                    .status(&planned(&request))
                    .map_err(storage_error)?
                    .is_some()
            {
                return Err(UNKNOWN.into());
            }
            return Ok(Some(Checkout {
                request,
                reserved: true,
                card_confirmed,
                result: None,
                reversed_by_sale_id: None,
            }));
        }
        self.last_checkout()
    }

    fn last_checkout(&self) -> Result<Option<Checkout>, String> {
        let json: Option<String> = self
            .journal
            .query_row("SELECT request FROM main.checkout WHERE slot=1", [], |r| {
                r.get(0)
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
            reserved: false,
            card_confirmed: false,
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

    // Beide Dateien tragen dieselbe Generation. Bei auseinanderlaufenden
    // Sicherungen bleibt die Kasse gesperrt. Eine Transaktion über beide
    // Dateien wäre mit WAL nicht atomar; deshalb merkt das Journal die neue
    // Generation zusammen mit der Journaländerung vor, und
    // [`Session::finish_rotation`] überträgt sie danach schrittweise.
    fn rotate(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
        tx.execute(
            "INSERT OR REPLACE INTO main.register_pending(slot,token) VALUES(1,hex(randomblob(16)))",
            [],
        )
        .map(|_| ())
        .map_err(|_| UNKNOWN.into())
    }

    fn reserve(&self, request: SaleRequest, previous_id: Option<&str>) -> Result<String, String> {
        if request.payments.iter().any(|p| p.confirmed) {
            return Err(UNKNOWN.into());
        }
        match self.current()? {
            Some(c) if c.reserved && c.request == request => return Ok(request.request_id),
            Some(c) if c.result.is_some() && previous_id == Some(c.request.request_id.as_str()) => {
            }
            None if previous_id.is_none() => {}
            _ => return Err(UNKNOWN.into()),
        }
        if self.store.status(&planned(&request))?.is_some() {
            return Err(UNKNOWN.into());
        }
        let json = serde_json::to_string(&request).map_err(|_| UNKNOWN)?;
        let tx = self.journal.unchecked_transaction().map_err(|_| UNKNOWN)?;
        let inserted=tx.execute("INSERT INTO main.reservation(slot,request) SELECT 1,?1 WHERE NOT EXISTS(SELECT 1 FROM released WHERE request_id=?2)",rusqlite::params![json,request.request_id]).map_err(|_|UNKNOWN)?;
        if inserted != 1 {
            return Err(UNKNOWN.into());
        }
        tx.execute(
            "INSERT OR REPLACE INTO checkout_anchor(slot,request_id) VALUES(1,?1)",
            [&request.request_id],
        )
        .map_err(|_| UNKNOWN)?;
        Self::rotate(&tx)?;
        tx.commit().map_err(|_| UNKNOWN)?;
        self.finish_rotation()?;
        Ok(request.request_id)
    }

    fn confirm_card(&self, id: &str) -> Result<(), String> {
        let c = self.current()?.ok_or(UNKNOWN)?;
        if !c.reserved || c.request.request_id != id || !has_card(&c.request) {
            return Err(UNKNOWN.into());
        }
        let tx = self.journal.unchecked_transaction().map_err(|_| UNKNOWN)?;
        tx.execute(
            "UPDATE main.reservation SET card_confirmed=1 WHERE slot=1",
            [],
        )
        .map_err(|_| UNKNOWN)?;
        Self::rotate(&tx)?;
        tx.commit().map_err(|_| UNKNOWN)?;
        self.finish_rotation()
    }

    fn release(&self, id: &str) -> Result<Option<String>, String> {
        let c = self.current()?.ok_or(UNKNOWN)?;
        if !c.reserved || c.request.request_id != id {
            return Err(UNKNOWN.into());
        }
        let previous = self.last_checkout()?.and_then(|c| c.result);
        let tx = self.journal.unchecked_transaction().map_err(|_| UNKNOWN)?;
        tx.execute("INSERT INTO released SELECT ?1,request,card_confirmed,datetime('now') FROM reservation WHERE slot=1",[id]).map_err(|_|UNKNOWN)?;
        tx.execute("DELETE FROM reservation WHERE slot=1", [])
            .map_err(|_| UNKNOWN)?;
        tx.execute("DELETE FROM checkout_anchor", [])
            .map_err(|_| UNKNOWN)?;
        if let Some(sale) = &previous {
            tx.execute(
                "INSERT INTO checkout_anchor(slot,request_id,sale_id) VALUES(1,?1,?2)",
                rusqlite::params![sale.request_id, sale.sale_id],
            )
            .map_err(|_| UNKNOWN)?;
        }
        Self::rotate(&tx)?;
        tx.commit().map_err(|_| UNKNOWN)?;
        self.finish_rotation()?;
        Ok(previous.map(|r| r.request_id))
    }

    fn prepare(&self, request: &SaleRequest) -> Result<(), String> {
        let current = self.current()?.ok_or(UNKNOWN)?;
        if !current.reserved {
            return if current.request == *request {
                Ok(())
            } else {
                Err(UNKNOWN.into())
            };
        }
        if planned(&current.request) != *request || (has_card(request) && !current.card_confirmed) {
            return Err(UNKNOWN.into());
        }
        let json = serde_json::to_string(request).map_err(|_| UNKNOWN)?;
        // Nur das Journal schreiben. Bei gesperrtem Verkaufsbestand kann
        // die bestätigte Zahlung danach mit derselben ID fortgesetzt werden.
        let tx = self.journal.unchecked_transaction().map_err(|_| UNKNOWN)?;
        tx.execute(
            "INSERT OR REPLACE INTO main.checkout(slot,request) VALUES(1,?1)",
            [json],
        )
        .map_err(|_| UNKNOWN)?;
        tx.execute("DELETE FROM main.reservation", [])
            .map_err(|_| UNKNOWN)?;
        tx.commit().map_err(|_| UNKNOWN.into())
    }
}

/// Gibt an, ob das Journal bereits Kassendaten enthält.
fn has_journal_data(journal: &Connection) -> Result<bool, String> {
    for table in ["checkout", "reservation", "released", "checkout_anchor"] {
        let exists: bool = journal
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM main.sqlite_master WHERE type='table' AND name=?1)",
                [table],
                |r| r.get(0),
            )
            .map_err(|_| PAIR)?;
        if exists {
            let rows: bool = journal
                .query_row(
                    &format!("SELECT EXISTS(SELECT 1 FROM main.{table})"),
                    [],
                    |r| r.get(0),
                )
                .map_err(|_| PAIR)?;
            if rows {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

const PAIR:&str="Verkaufsdaten und Zahlungsjournal fehlen oder gehören nicht zusammen. Bitte beide Dateien aus derselben Sicherung wiederherstellen.";

fn has_card(request: &SaleRequest) -> bool {
    request
        .payments
        .iter()
        .any(|p| p.method == PaymentMethod::Card)
}

// Ausschließlich zur Prüfung der Aufteilung vor Geldannahme. Die Reservierung
// selbst bleibt unbestätigt, bis eine getrennte Bestätigung eintrifft.
fn planned(request: &SaleRequest) -> SaleRequest {
    let mut copy = request.clone();
    for payment in &mut copy.payments {
        payment.confirmed = true;
    }
    copy
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Payment, PaymentMethod, SaleLine};
    use rusqlite::OptionalExtension;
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

    fn reserve_cash(register: &Register, path: &Path, id: &str, previous: Option<String>) {
        let mut req = bosna(id);
        req.payments[0].confirmed = false;
        register.reserve(path, req, previous).unwrap();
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
            if !existing {
                reserve_cash(&register, &dir, "test", None);
            }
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
        reserve_cash(&register, &dir, "one", None);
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
        reserve_cash(&register, &dir.0, "a", None);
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
        reserve_cash(&register, &dir.0, "lost", None);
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
        reserve_cash(&restarted, &dir.0, "new", Some("lost".into()));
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
        reserve_cash(&register, &dir.0, "full", None);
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

        reserve_cash(&register, &dir.0, "sale", None);
        let sale = register.save(bosna("sale"), None).unwrap();
        assert!(
            register.list_sales(&dir.0, None).unwrap().sales[0]
                .payments
                .len()
                == 1
        );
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

    #[test]
    fn reservations_block_changes_and_survive_journal_failure() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        let mut req = bosna("card");
        req.payments[0].method = PaymentMethod::Card;
        req.payments[0].confirmed = false;
        register.reserve(&dir.0, req.clone(), None).unwrap();
        assert!(register.reserve(&dir.0, bosna("another"), None).is_err());
        assert!(register.discard(&dir.0, "other").is_err());
        assert!(register.save(planned(&req), None).is_err());
        let open = register.recover(&dir.0).unwrap().unwrap();
        assert!(open.reserved && !open.card_confirmed);
        register.confirm_card(&dir.0, "card").unwrap();
        let lock = Connection::open(dir.0.join("checkout.sqlite3")).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        assert!(register.save(planned(&req), None).is_err());
        drop(lock);
        drop(register);
        let restarted = Register::default();
        let open = restarted.recover(&dir.0).unwrap().unwrap();
        assert!(open.reserved && open.card_confirmed);
        assert_eq!(open.request, req);
        let sale = restarted.save(planned(&req), None).unwrap();
        assert_eq!(sale, restarted.save(planned(&req), None).unwrap());
    }

    #[test]
    fn only_explicit_clearance_releases_reserved_order() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        reserve_cash(&register, &dir.0, "reserved", None);
        assert!(register.release(&dir.0, "other").is_err());
        assert!(register.recover(&dir.0).unwrap().unwrap().reserved);
        register.release(&dir.0, "reserved").unwrap();
        assert!(register.recover(&dir.0).unwrap().is_none());
        assert!(register.save(bosna("reserved"), None).is_err());
    }

    #[test]
    fn missing_mixed_and_stale_database_pairs_are_blocked() {
        let dir = Directory::new();
        let path = dir.0.join("checkout.sqlite3");
        let sales = dir.0.join("demo.sqlite3");
        Register::default().recover(&dir.0).unwrap();
        for file in [&path, &sales] {
            let backup = dir.0.join("backup");
            fs::rename(file, &backup).unwrap();
            assert!(Register::default().recover(&dir.0).is_err());
            assert!(!file.exists());
            fs::rename(backup, file).unwrap();
        }
        let other = dir.0.join("another");
        Register::default().recover(&other).unwrap();
        let backup = dir.0.join("earlier");
        fs::copy(&path, &backup).unwrap();
        let r = Register::default();
        r.recover(&dir.0).unwrap();
        reserve_cash(&r, &dir.0, "later", None);
        drop(r);
        for source in [backup, other.join("checkout.sqlite3")] {
            fs::copy(source, &path).unwrap();
            assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        }
    }

    #[test]
    fn pre_commit_snapshot_cannot_reopen_an_acknowledged_sale() {
        let dir = Directory::new();
        let db = dir.0.join("demo.sqlite3");
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        reserve_cash(&register, &dir.0, "cash", None);
        drop(register);
        let older = dir.0.join("before");
        fs::copy(&db, &older).unwrap();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        register.save(bosna("cash"), None).unwrap();
        drop(register);
        fs::copy(older, db).unwrap();
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
    }

    fn tokens(dir: &Path) -> (String, String, Option<String>) {
        let journal = Connection::open(dir.join("checkout.sqlite3")).unwrap();
        let ledger = Connection::open(dir.join("demo.sqlite3")).unwrap();
        (
            journal
                .query_row("SELECT token FROM register_pair", [], |r| r.get(0))
                .unwrap(),
            ledger
                .query_row("SELECT token FROM register_pair", [], |r| r.get(0))
                .unwrap(),
            journal
                .query_row("SELECT token FROM register_pending", [], |r| r.get(0))
                .optional()
                .unwrap(),
        )
    }

    #[test]
    fn catalog_changes_wait_for_open_payments_and_keep_recovery_intact() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        let catalog = register.get_catalog(&dir.0).unwrap();
        assert_eq!(catalog.revision, 1);

        // Offene Reservierung sperrt Katalogänderungen.
        reserve_cash(&register, &dir.0, "offen", None);
        let mut changed = catalog.clone();
        changed
            .products
            .iter_mut()
            .find(|p| p.product_id == "bosna")
            .unwrap()
            .unit_price_cents = 520;
        assert_eq!(
            register.save_catalog(&dir.0, changed.clone()).unwrap_err(),
            UNKNOWN
        );
        assert_eq!(register.get_catalog(&dir.0).unwrap(), catalog);
        let sale = register.save(bosna("offen"), None).unwrap();

        // Nach der Buchung erlaubt; Neustart, Abgleich und Wiederholung bleiben gleich.
        let saved = register.save_catalog(&dir.0, changed).unwrap();
        assert_eq!(saved.revision, 2);
        drop(register);
        let restarted = Register::default();
        let open = restarted.recover(&dir.0).unwrap().unwrap();
        assert_eq!(open.result, Some(sale.clone()));
        assert_eq!(restarted.save(bosna("offen"), None).unwrap(), sale);
        assert_eq!(restarted.get_catalog(&dir.0).unwrap(), saved);

        // Alter Preis ist für neue Verkäufe ungültig, der neue sofort verkaufbar.
        let mut stale = bosna("alt");
        stale.payments[0].confirmed = false;
        assert!(restarted
            .reserve(&dir.0, stale, Some("offen".into()))
            .unwrap_err()
            .contains("aktuellen Sortiment"));
        let mut fresh = bosna("neu");
        fresh.lines[0].unit_price_cents = 520;
        fresh.payments[0].amount_cents = 520;
        fresh.payments[0].tendered_cents = 520;
        let mut reserved = fresh.clone();
        reserved.payments[0].confirmed = false;
        restarted
            .reserve(&dir.0, reserved, Some("offen".into()))
            .unwrap();
        assert_eq!(restarted.save(fresh, None).unwrap().total_cents, 520);
    }

    #[test]
    fn interrupted_first_start_is_completed_without_data() {
        // Verkaufsdatei angelegt, Journal fehlt, keine Einrichtung abgeschlossen.
        let dir = Directory::new();
        Store::open(&dir.0.join("demo.sqlite3")).unwrap();
        Register::default().recover(&dir.0).unwrap();

        // Leere Journaldatei und halbe Paarkennung aus abgebrochenem Erststart.
        let dir = Directory::new();
        Store::open(&dir.0.join("demo.sqlite3")).unwrap();
        File::create(dir.0.join("checkout.sqlite3")).unwrap();
        Connection::open(dir.0.join("demo.sqlite3"))
            .unwrap()
            .execute_batch("CREATE TABLE register_pair(slot INTEGER PRIMARY KEY, token TEXT NOT NULL); INSERT INTO register_pair VALUES(1,'halb');")
            .unwrap();
        let register = Register::default();
        assert!(register.recover(&dir.0).unwrap().is_none());
        reserve_cash(&register, &dir.0, "erst", None);
        register.save(bosna("erst"), None).unwrap();
        drop(register);
        assert!(Register::default().recover(&dir.0).unwrap().is_some());
    }

    #[test]
    fn orphaned_reservation_cannot_recreate_sales_database() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        reserve_cash(&register, &dir.0, "offen", None);
        drop(register);
        fs::remove_file(dir.0.join("register.initialized")).unwrap();
        let sales = dir.0.join("demo.sqlite3");
        fs::remove_file(&sales).unwrap();
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        assert!(!sales.exists());
    }

    #[test]
    fn established_pairs_are_never_recreated_without_marker() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        reserve_cash(&register, &dir.0, "da", None);
        register.save(bosna("da"), None).unwrap();
        drop(register);
        fs::remove_file(dir.0.join("register.initialized")).unwrap();
        // Journal einer anderen Kasse mit Paarkennung, Verkaufsdatei mit Daten.
        let other = dir.0.join("andere");
        Register::default().recover(&other).unwrap();
        let journal = dir.0.join("checkout.sqlite3");
        let backup = dir.0.join("journal.bak");
        fs::rename(&journal, &backup).unwrap();
        fs::copy(other.join("checkout.sqlite3"), &journal).unwrap();
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        // Journal fehlt ganz: nicht stillschweigend neu anlegen.
        fs::remove_file(&journal).unwrap();
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        assert!(!journal.exists());
        fs::rename(&backup, &journal).unwrap();
        let open = Register::default().recover(&dir.0).unwrap().unwrap();
        assert_eq!(open.result.unwrap().total_cents, 490);
    }

    #[test]
    fn interrupted_generation_switch_is_completed_but_stale_files_stay_blocked() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        drop(register);
        let (start, _, _) = tokens(&dir.0);
        let journal = Connection::open(dir.0.join("checkout.sqlite3")).unwrap();
        let ledger = Connection::open(dir.0.join("demo.sqlite3")).unwrap();

        // Absturz nach dem Journal-Commit, vor der Verkaufsdatei.
        journal
            .execute("INSERT INTO register_pending VALUES(1,'neu1')", [])
            .unwrap();
        Register::default().recover(&dir.0).unwrap();
        assert_eq!(tokens(&dir.0), ("neu1".into(), "neu1".into(), None));

        // Absturz nach der Verkaufsdatei, vor dem Abschluss im Journal.
        journal
            .execute("INSERT INTO register_pending VALUES(1,'neu2')", [])
            .unwrap();
        ledger
            .execute("UPDATE register_pair SET token='neu2'", [])
            .unwrap();
        Register::default().recover(&dir.0).unwrap();
        assert_eq!(tokens(&dir.0), ("neu2".into(), "neu2".into(), None));

        // Veraltete Verkaufsdatei passt weder zur aktuellen noch zur vorgemerkten Generation.
        journal
            .execute("INSERT INTO register_pending VALUES(1,'neu3')", [])
            .unwrap();
        ledger
            .execute("UPDATE register_pair SET token=?1", [&start])
            .unwrap();
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        journal.execute("DELETE FROM register_pending", []).unwrap();
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);

        // Reguläre Weiterschaltung hinterlässt keine Vormerkung.
        ledger
            .execute("UPDATE register_pair SET token='neu2'", [])
            .unwrap();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        reserve_cash(&register, &dir.0, "x", None);
        let (a, b, pending) = tokens(&dir.0);
        assert_eq!((a == b, pending), (true, None));
        assert_ne!(a, "neu2");
    }

    #[test]
    fn foreign_sale_with_reserved_id_is_not_taken_as_confirmation() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        let mut req = bosna("fremd");
        req.payments[0].method = PaymentMethod::Card;
        req.payments[0].confirmed = false;
        register.reserve(&dir.0, req.clone(), None).unwrap();
        // Eine außerhalb des Zahlungsablaufs entstandene Buchung mit derselben ID.
        Store::open(&dir.0.join("demo.sqlite3"))
            .unwrap()
            .save_demo_sale(planned(&req))
            .unwrap();
        assert_eq!(register.recover(&dir.0).unwrap_err(), UNKNOWN);
        assert!(register.save(planned(&req), None).is_err());
        assert!(register.confirm_card(&dir.0, "fremd").is_err());
    }
}
