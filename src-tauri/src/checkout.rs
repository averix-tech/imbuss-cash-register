//! Ein unabhängiges Journal übersteht auch eine Schreibsperre der Verkaufsdatenbank.
//! Erst die nächste Bestellung ersetzt einen bestätigten Vorgang. Ein verlorener
//! IPC-Rückgabewert lässt sich deshalb auch nach einem Prozessabbruch abgleichen.
//!
//! # Zuordnung von Verkaufsdatei und Journal
//!
//! `demo.sqlite3` (Verkaufsdatei) und `checkout.sqlite3` (Journal) tragen
//! dieselbe feste Paarkennung und einen gemeinsamen, streng steigenden
//! Generationszähler. Jede dauerhafte Änderung an einer der beiden Dateien
//! (Reservierung, Kartenbestätigung, Freigabe, Verkauf, Storno, Erstattung,
//! Parken, Verwerfen, Sortiment) erhöht ihn um genau eins:
//!
//! 1. Das Journal merkt `pending = known + 1` vor (zusammen mit einer
//!    eventuellen Journaländerung, eine Datei, atomar).
//! 2. Die Verkaufsdatei erhöht `generation` in derselben Transaktion wie die
//!    Datenänderung oder nachträglich allein (eine Datei, atomar).
//! 3. Das Journal übernimmt `known = pending` (eine Datei, atomar).
//!
//! Da keine Transaktion beide Dateien gleichzeitig schreibt, ist jeder Abbruch
//! zwischen zwei Schritten eindeutig erkennbar. Eine ältere Verkaufsdatei hat
//! einen kleineren Zähler als `known` und wird nie durch eine Vormerkung
//! legitimiert. Zusätzlich hält das Journal die zuletzt bestätigte Buchung
//! (`confirmed_sale`) dauerhaft fest; sie muss in der Verkaufsdatei vorhanden sein.
//!
//! # Kontrollstand und Wiederherstellung
//!
//! Zusätzlich hält `register.control` (siehe [`control`]) außerhalb des
//! Paars Paarkennung, Generation und fiskalischen Kettenstand fest. Damit
//! wird auch das gemeinsame Zurückspielen beider Dateien auf einen älteren,
//! in sich konsistenten Stand erkannt. Für die Integration gibt es:
//!
//! * [`assess_restore`]: lesende Prüfung eines Wiederherstellungsstands
//!   gegen den Kontrollstand einer Zielinstallation.
//! * [`Register::recover_trial`]: isolierte Probeöffnung ohne Freigabe; es
//!   wird weder gebucht noch ein Kontrollstand angelegt.
//! * [`Register::continuity`]: Betriebsart (produktiv, gesperrt, Probe) mit
//!   deutscher Handlungsanweisung.
//! * [`Register::accept_restore`]: Freigabe eines gesperrten Stands nach
//!   Kontinuitätsnachweis ([`ContinuityEvidence`]).
//!
//! # Buchungsnachweis
//!
//! `save` meldet Erfolg erst, wenn das Journal die vollständige Anfrage
//! enthält, die Verkaufsdatei genau diese Anfrage (alle Positionen und
//! Zahlungsanteile) dem Verkauf zuordnet und die Verankerung dauerhaft
//! zurückgelesen wurde. Eine identische Wiederholung liefert dasselbe
//! Ergebnis ohne Schreibzugriff, auch bei vollem Speicher.
mod control;
mod terminal;
pub use terminal::{CardMode, Target};
// Schnittstellen für die Einbindung in Befehle und Wiederherstellung.
#[cfg(test)]
use crate::catalog;
use crate::catalog::Catalog;
use crate::store::{
    check_journal_complete, ensure_known_schema, open_database, parse_journal_request,
    CashMovementRequest, CloseShiftRequest, DailyReport, OpenShiftRequest, ParkedOrder,
    PaymentMethod, ReverseSaleRequest, SaleRecord, SaleRequest, SaleResult, SalesPage, SalesQuery,
    Shift, ShiftsPage, Store, NEWER_SCHEMA, NO_OPEN_SHIFT, SCHEMA_VERSION,
};
#[cfg(test)]
use control::RestoreVerdict;
pub use control::{assess_restore, ContinuityEvidence, Hold};
use control::{Fingerprint, Mode};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::{
    cell::{Cell, RefCell},
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const NO_ACCESS: &str =
    "Kein Zugriff auf die Datenbankkopie. Bitte die lokalen Dateirechte prüfen.";
pub const UNAVAILABLE: &str =
    "Der lokale Speicher ist nicht verfügbar. Prüfen Sie Schreibrechte und freien Speicherplatz.";
const UNKNOWN: &str =
    "Buchungsstatus ungeklärt. Prüfen Sie den Speicher und gleichen Sie den Verkauf erneut ab.";
const LOCKED: &str = "Die Datenbank ist gesperrt. Schließen Sie andere Zugriffe und prüfen Sie den Buchungsstatus erneut.";
const PAIR: &str = "Verkaufsdaten und Zahlungsjournal fehlen oder gehören nicht zusammen. Bitte beide Dateien aus derselben Sicherung wiederherstellen.";
const OPEN_PAYMENT: &str = "Eine Zahlung ist noch offen. Bitte zuerst abschließen oder freigeben, dann die Schicht schließen.";
/// SQLITE_FULL oder erschöpfter Speicher. Eine bestätigte Kartenzahlung
/// bleibt im Journal und wird beim Fortsetzen ohne neue Belastung übernommen.
pub const FULL: &str = "Der Speicher ist voll. Der Vorgang wurde nicht als gebucht gemeldet und nichts doppelt gespeichert. Bitte Speicherplatz freigeben und danach den Buchungsstatus prüfen. Eine bereits bestätigte Kartenzahlung wird dabei übernommen und nicht erneut belastet.";
/// Ein- oder Ausgabefehler beim Schreiben.
pub const IO: &str = "Schreibfehler des lokalen Speichers. Der Buchungsstatus wird beim nächsten Abgleich geklärt. Bitte nicht erneut kassieren, sondern die Kasse neu starten und den Verkauf abgleichen.";
const LEGACY: &str = "Der vorhandene Altbestand ist nicht eindeutig: Das Zahlungsjournal passt nicht zur letzten Buchung der Verkaufsdatei. Bitte beide Dateien aus derselben Sicherung wiederherstellen oder den Bestand vor der Weiterarbeit abgleichen lassen. Es wurde nichts gebucht.";

/// Automatischer Start angehalten: Ein Altbestand mit offener Zahlung ist
/// der Verkaufsdatei nicht eindeutig zuzuordnen. Es wurde weder gepaart noch
/// ein Kontrollstand angelegt noch gebucht. Weiter nur über
/// [`Register::legacy_review`] und [`Register::approve_legacy`].
pub const LEGACY_REVIEW: &str = "Altbestand mit offener Zahlung: Es ist nicht eindeutig, ob das Zahlungsjournal zu dieser Verkaufsdatei gehört. Bitte die offene Zahlung und den Bestand prüfen und ausdrücklich freigeben. Es wurde nichts verbunden oder gebucht.";
/// Die Freigabe passt nicht mehr zu den aktuellen Daten beider Dateien.
pub const LEGACY_STALE: &str = "Die geprüften Bestandsdaten haben sich seit der Prüfung geändert. Bitte den Bestand erneut prüfen. Es wurde nichts verbunden oder gebucht.";
/// Für diesen Bestand gibt es keine ausdrückliche Bestandsprüfung.
pub const LEGACY_NO_REVIEW: &str = "Für diesen Kassenbestand ist keine Bestandsprüfung vorgesehen.";

/// Grund der ausdrücklichen Bestandsprüfung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LegacyReason {
    /// Offene Phase-2-Zahlung ohne Parkbestellung (`parkedOrderId: null`).
    NoParkedReference,
    /// Offene Phase-1-Zahlung in einer Verkaufsdatei ohne Verkäufe.
    NoPriorSale,
}

/// Neuester Verkauf der Verkaufsdatei zur Gegenprüfung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacySale {
    pub sale_id: i64,
    pub request_id: String,
    pub created_at: String,
    pub total_cents: i64,
}

/// Lesende Vorschau eines nicht eindeutig zuordenbaren Altbestands.
/// `digest` bindet die Freigabe an den vollständigen, unveränderten Inhalt
/// beider Dateien (ohne Paarkennung und Generationszähler).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyReview {
    pub reason: LegacyReason,
    /// Offene Zahlung, wie sie nach der Freigabe abgeschlossen wird.
    pub request: SaleRequest,
    pub total_cents: i64,
    /// Enthält einen bereits am Terminal bestätigten Kartenanteil.
    pub card_payment: bool,
    pub sale_count: i64,
    pub last_sale: Option<LegacySale>,
    pub parked_orders: i64,
    pub digest: String,
}

/// Ergebnis der Altbestandsprüfung vor der Paarbildung.
enum Legacy {
    Clear,
    Review(Box<LegacyReview>),
}

/// Umgang mit einem prüfpflichtigen Altbestand beim Öffnen.
enum Approval {
    /// Normaler Start: ohne gespeicherte passende Freigabe anhalten.
    Auto,
    /// Nur die Vorschau ermitteln, nichts paaren.
    Preview(Option<Box<LegacyReview>>),
    /// Ausdrückliche Freigabe genau dieser Prüfung.
    Approve(Box<LegacyReview>),
}

/// Paar-Metadaten, die nicht zum geprüften Inhalt gehören.
const PAIR_META: [&str; 4] = [
    "register_pair",
    "register_generation",
    "register_pending",
    "legacy_approval",
];

/// Tabellen des Journals. Zeilen entstehen erst durch die jeweiligen Abläufe.
const JOURNAL_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS main.checkout(slot INTEGER PRIMARY KEY CHECK(slot=1), request TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS main.reservation(slot INTEGER PRIMARY KEY CHECK(slot=1), request TEXT NOT NULL, card_confirmed INTEGER NOT NULL DEFAULT 0 CHECK(card_confirmed IN (0,1)));
CREATE TABLE IF NOT EXISTS main.released(request_id TEXT PRIMARY KEY, request TEXT NOT NULL, card_confirmed INTEGER NOT NULL, cleared_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS main.checkout_anchor(slot INTEGER PRIMARY KEY CHECK(slot=1), request_id TEXT NOT NULL, sale_id INTEGER);
CREATE TABLE IF NOT EXISTS main.confirmed_sale(slot INTEGER PRIMARY KEY CHECK(slot=1), request_id TEXT NOT NULL, sale_id INTEGER NOT NULL CHECK(sale_id > 0));
CREATE TABLE IF NOT EXISTS main.register_generation(slot INTEGER PRIMARY KEY CHECK(slot=1), known INTEGER NOT NULL CHECK(known >= 0), pending INTEGER);
";

#[derive(Debug, Serialize)]
pub struct Checkout {
    request: SaleRequest,
    reserved: bool,
    #[serde(rename = "cardConfirmed")]
    card_confirmed: bool,
    result: Option<SaleResult>,
    #[serde(rename = "reversedBySaleId")]
    reversed_by_sale_id: Option<i64>,
    /// Offene Phase-2-Anfrage, deren Steuersätze nach 0004 angepasst gelesen
    /// wurden. Erst die Buchung schreibt die angepasste Anfrage ins Journal.
    #[serde(skip)]
    migrated: bool,
}

struct Session {
    store: Store,
    journal: Connection,
    dir: PathBuf,
    mode: Mode,
    /// Sperre bis zum Kontinuitätsnachweis.
    hold: Cell<Option<Hold>>,
    /// Zuletzt dauerhaft geschriebener Kontrollstand.
    persisted: RefCell<Option<control::ControlFile>>,
}

// Beim Start eines Kindprozesses kann dieser bis exec kurz eine Kopie
// des Dateideskriptors halten. Die Sperre beim Schließen explizit lösen.
struct RegisterLock(PathBuf, File);

impl Drop for RegisterLock {
    fn drop(&mut self) {
        let _ = self.1.unlock();
    }
}

#[derive(Default)]
struct RegisterState {
    session: Option<Session>,
    blocked: bool,
    /// Probeöffnung: keine Schreibzugriffe, kein Kontrollstand.
    trial: bool,
    // Auch beim Neuöffnen nach einem Schreibfehler bleibt die Kasse exklusiv.
    lock: Option<RegisterLock>,
}

/// Zugriffsart einer Register-Operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
    /// Schreibend und nur ohne offene oder ungeklärte Zahlung.
    Settled,
}

/// Betriebsart der geöffneten Kasse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ContinuityMode {
    Productive,
    Hold,
    Trial,
}

/// Kontinuitätsstatus für Oberfläche und Wiederherstellung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Continuity {
    pub mode: ContinuityMode,
    pub hold: Option<Hold>,
    /// Deutsche Handlungsanweisung, falls nicht produktiv.
    pub message: Option<String>,
    pub generation: i64,
    pub fiscal_receipts: u64,
    /// Erwarteter Nachweis: `lastReceipt` oder `noFiscalHistory`.
    pub evidence: Option<&'static str>,
}

// Test-Haltepunkte an jeder Commit-Grenze des Schreibpfads. Im Test kann
// dort ein Prozessabbruch (Panik) oder Speicherfehler ausgelöst werden.
#[cfg(test)]
type BoundaryHook = Box<dyn FnMut(&'static str)>;

#[cfg(test)]
thread_local! {
    static BOUNDARY: RefCell<Option<BoundaryHook>> = RefCell::new(None);
}

#[cfg(test)]
fn set_boundary(hook: Option<BoundaryHook>) {
    BOUNDARY.with(|b| *b.borrow_mut() = hook);
}

fn boundary(point: &'static str) {
    #[cfg(test)]
    {
        let hook = BOUNDARY.with(|b| b.borrow_mut().take());
        if let Some(mut hook) = hook {
            // Hook vor dem Aufruf zurücklegen: eine Panik im Hook bleibt so
            // ohne Doppelbelegung des RefCell.
            let restore = std::panic::AssertUnwindSafe(|| hook(point));
            let outcome = std::panic::catch_unwind(restore);
            BOUNDARY.with(|b| {
                let mut slot = b.borrow_mut();
                if slot.is_none() {
                    *slot = Some(hook);
                }
            });
            if let Err(panic) = outcome {
                std::panic::resume_unwind(panic);
            }
        }
    }
    #[cfg(not(test))]
    let _ = point;
}

#[derive(Default)]
pub struct Register(
    Mutex<RegisterState>,
    Mutex<()>,
    Mutex<crate::store::staff::Login>,
);

pub const NOT_EMPTY: &str = "Diese Kasse enthält bereits Daten. Nur auf einer unbenutzten Ersatzkasse wiederherstellen. Vorhandene Daten bleiben erhalten.";

impl Register {
    /// Atomarer Wechsel ausschließlich von der unbenutzten Ersteinrichtung.
    /// Die neue Kasse bleibt auch bei einem Abbruch nach rename gesperrt.
    pub(crate) fn install_clean(
        &self,
        root: &Path,
        target: &Path,
        prepare: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        // Bis zur Umschaltung darf weder eine Buchung noch ein zweiter
        // Import zwischen Vorprüfung und Übernahme geraten.
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let live = state.session.as_ref().ok_or(UNKNOWN)?;
        if state.blocked || live.dir != root || target.try_exists().map_err(|_| UNAVAILABLE)? {
            return Err(NOT_EMPTY.into());
        }
        live.writable()?;
        // Ausschließlich lesen. current/check_pair könnten beim Abgleich eine
        // vorgemerkte Generation abschließen.
        if live.store.has_records()?
            || has_journal_data(&live.journal)?
            || live.generation()? != (0, None, 0)
            || live.fingerprint()?.fiscal_count != 0
        {
            return Err(NOT_EMPTY.into());
        }
        if fs::metadata(root)
            .map_err(|_| UNAVAILABLE)?
            .permissions()
            .readonly()
            || live
                .journal
                .is_readonly(rusqlite::MAIN_DB)
                .map_err(sql_error)?
        {
            return Err(UNAVAILABLE.into());
        }
        let workspace = crate::recovery::ImportWorkspace::create(root)?;
        let stage = &workspace.staging_path();
        prepare(stage)?;
        let assessment = assess_restore(stage, None)?;
        let trial = Register::default();
        trial.recover_trial(stage)?;
        let guard = trial.0.lock().map_err(|_| UNAVAILABLE)?;
        let head = guard.session.as_ref().ok_or(UNKNOWN)?.fingerprint()?;
        if head.generation != assessment.generation
            || head.fiscal_count != assessment.fiscal_receipts
        {
            return Err(PAIR.into());
        }
        control::write(
            stage,
            &control::ControlFile::new(head, Some(Hold::Transfer)),
        )?;
        // An den unveränderten Kontrollstand der leeren Installation binden.
        let original = fs::read(root.join(control::FILE)).map_err(|_| UNAVAILABLE)?;
        let origin = stage.join("register.origin");
        fs::write(&origin, original)
            .and_then(|_| File::options().write(true).open(&origin)?.sync_all())
            .map_err(|_| UNAVAILABLE)?;
        control::write_marker(stage)?;
        drop(guard);
        drop(trial);
        fs::rename(stage, target).map_err(crate::backup::write_error)?;
        state.blocked = true;
        state.session = None;
        crate::backup::step("bestand-umbenannt");
        #[cfg(unix)]
        for dir in [root, stage.parent().ok_or(UNAVAILABLE)?] {
            File::open(dir)
                .and_then(|d| d.sync_all())
                .map_err(|_| crate::recovery::CHECK)?;
        }
        Ok(())
    }

    /// Öffnet die Kasse produktiv, gleicht Paar und Kontrollstand ab und
    /// liefert den letzten oder offenen Vorgang. Ein übertragener Bestand
    /// mit RKSV-Belegen oder ein verlorener Kontrollstand wird geöffnet, aber
    /// bis [`Register::accept_restore`] gegen Buchungen gesperrt
    /// ([`Register::continuity`]).
    pub fn recover(&self, dir: &Path) -> Result<Option<Checkout>, String> {
        self.open_checked(dir, Mode::Productive, Approval::Auto)
    }

    /// Isolierte Probeöffnung eines wiederhergestellten Stands.
    ///
    /// Gleicher Prüfweg wie [`Register::recover`], aber ohne Freigabe: Es
    /// wird weder ein Kontrollstand noch eine Einrichtungsmarke angelegt, und
    /// alle buchenden oder ändernden Operationen dieser Instanz werden
    /// abgelehnt. Lesende Operationen (Belege, Berichte, Sortiment, Status)
    /// funktionieren. Ein späteres produktives `recover` desselben
    /// Verzeichnisses behandelt den Stand weiterhin als übertragen.
    pub fn recover_trial(&self, dir: &Path) -> Result<Option<Checkout>, String> {
        self.open_checked(dir, Mode::Trial, Approval::Auto)
    }

    /// Lesende Bestandsprüfung eines Altbestands, dessen automatischer Start
    /// mit [`LEGACY_REVIEW`] angehalten hat. Liefert offene Zahlung, Beträge,
    /// Zahlungsart und den neuesten Verkauf. Es wird weder gepaart noch ein
    /// Kontrollstand angelegt noch gebucht; nur die beim Start ohnehin
    /// erfolgende Schemaanpassung der Verkaufsdatei kann vorher stattfinden.
    /// Ohne prüfpflichtigen Bestand: [`LEGACY_NO_REVIEW`]. Die Kasse bleibt
    /// danach bis zu `recover` oder `approve_legacy` gesperrt.
    pub fn legacy_review(&self, dir: &Path) -> Result<LegacyReview, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        state.session = None;
        state.blocked = true;
        state.trial = false;
        let mut approval = Approval::Preview(None);
        let outcome = Session::open(dir, &mut state.lock, Mode::Trial, &mut approval);
        match (outcome, approval) {
            (Err(error), Approval::Preview(Some(review))) if error == LEGACY_REVIEW => Ok(*review),
            (Err(error), _) => Err(error),
            (Ok(_), _) => Err(LEGACY_NO_REVIEW.into()),
        }
    }

    /// Ausdrückliche Freigabe nach [`Register::legacy_review`]. Gilt nur,
    /// wenn die erneut ermittelte Prüfung in allen Feldern einschließlich
    /// `digest` übereinstimmt, sonst [`LEGACY_STALE`]. Danach wird das Paar
    /// gebildet (die Prüfkennung bleibt im Journal) und die Kasse wie mit
    /// `recover` geöffnet; die offene Zahlung wird anschließend mit `save`
    /// ohne neue Kartenzahlung abgeschlossen. Wiederholbar: Nach einem Abbruch
    /// gilt die gespeicherte Freigabe beim nächsten Start, solange die Daten
    /// unverändert sind. Ein bereits gepaarter Bestand öffnet normal.
    pub fn approve_legacy(
        &self,
        dir: &Path,
        review: &LegacyReview,
    ) -> Result<Option<Checkout>, String> {
        self.open_checked(
            dir,
            Mode::Productive,
            Approval::Approve(Box::new(review.clone())),
        )
    }

    fn open_checked(
        &self,
        dir: &Path,
        mode: Mode,
        mut approval: Approval,
    ) -> Result<Option<Checkout>, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        // Nach einem E/A-Fehler niemals die alte Verbindung weiterverwenden.
        state.session = None;
        state.blocked = true;
        state.trial = mode == Mode::Trial;
        let session = Session::open(dir, &mut state.lock, mode, &mut approval)?;
        let current = session.recover_current()?;
        state.session = Some(session);
        state.blocked = false;
        Ok(current)
    }

    /// Betriebsart und gegebenenfalls nötiger Kontinuitätsnachweis.
    pub fn continuity(&self, dir: &Path) -> Result<Continuity, String> {
        self.with_session(dir, Access::Read, |session| session.continuity())
    }

    /// Gibt einen gesperrten Stand ([`Hold`]) nach geprüftem
    /// Kontinuitätsnachweis für den produktiven Betrieb frei.
    ///
    /// Bei RKSV-Belegen muss der QR-Inhalt genau dem letzten Beleg des
    /// Bestands entsprechen; ein älterer oder unbekannter Beleg zeigt einen
    /// veralteten Stand an und wird abgelehnt. Ohne RKSV-Belege genügt die
    /// ausdrückliche Bestätigung. Ein älterer, fremder oder abweichender
    /// Stand gegenüber dem Kontrollstand ist nie freigebbar. Ohne Sperre
    /// ist der Aufruf wirkungslos.
    pub fn accept_restore(
        &self,
        dir: &Path,
        evidence: ContinuityEvidence,
    ) -> Result<Continuity, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        if state.trial {
            return Err(control::TRIAL.into());
        }
        state.session = None;
        state.blocked = true;
        let session = Session::open(dir, &mut state.lock, Mode::Productive, &mut Approval::Auto)?;
        session.recover_current()?;
        // Ein abgelehnter Nachweis ändert nichts: die Kasse bleibt lesbar gesperrt.
        let accepted = session
            .accept(&evidence)
            .and_then(|()| session.continuity());
        state.session = Some(session);
        state.blocked = false;
        accepted
    }

    #[cfg(test)]
    pub fn reserve(
        &self,
        dir: &Path,
        request: SaleRequest,
        previous_id: Option<String>,
    ) -> Result<String, String> {
        self.reserve_payment(dir, request, previous_id, None)
    }

    pub fn reserve_payment(
        &self,
        dir: &Path,
        request: SaleRequest,
        previous_id: Option<String>,
        mode: Option<CardMode>,
    ) -> Result<String, String> {
        self.with_session(dir, Access::Write, |session| {
            self.operator(session, request.employee_id.as_deref())?;
            session.reserve(request, previous_id.as_deref(), mode)
        })
    }

    /// Idempotent: eine bereits bestätigte Reservierung bleibt unverändert.
    pub fn confirm_card(&self, dir: &Path, id: &str) -> Result<(), String> {
        self.with_session(dir, Access::Write, |session| session.confirm_card(id))
    }

    pub fn release(&self, dir: &Path, id: &str) -> Result<Option<String>, String> {
        self.with_session(dir, Access::Write, |session| session.release(id))
    }

    /// Bucht den vorbereiteten Verkauf. Erfolg nur nach überprüfter,
    /// dauerhafter Zuordnung der vollständigen Anfrage zum Verkauf. Eine
    /// identische Wiederholung nach verlorener Bestätigung liefert dasselbe
    /// Ergebnis ohne Schreibzugriff.
    pub fn save(
        &self,
        request: SaleRequest,
        _previous_id: Option<String>,
    ) -> Result<SaleResult, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        if state.blocked {
            return Err(UNKNOWN.into());
        }
        let session = state.session.as_ref().ok_or(UNKNOWN)?;
        // Verlorene Bestätigung: nur lesen, auch gesperrt oder bei vollem Speicher.
        match session.replayed(&request) {
            Ok(Some(result)) => return Ok(result),
            Ok(None) => {}
            Err(error) => {
                state.blocked = true;
                return Err(error);
            }
        }
        // Weder gesperrt noch Probe noch ungesicherter Kontrollstand: sonst
        // wurde nichts geschrieben, die Sitzung bleibt nutzbar.
        session.writable()?;
        session.sync_control()?;
        // Bei jedem weiteren Fehler bleibt die Kasse bis zum erfolgreichen Abgleich gesperrt.
        let session = state.session.take().ok_or(UNKNOWN)?;
        let outcome = session.prepare(&request).and_then(|()| {
            boundary("verkauf-vorbereitet");
            let saved = session.store.save_demo_sale(request.clone());
            boundary("verkauf-gespeichert");
            saved.map_err(storage_error)
        });
        // Generationswechsel auch nach einem Fehler abschließen; schlägt das
        // fehl, holt der nächste Abgleich ihn nach.
        let settled = session.settle_generation();
        match outcome {
            Ok(result) => {
                // Erfolg erst nach dauerhaft verankerter und geprüfter Zuordnung.
                if let Err(error) = settled
                    .and_then(|()| session.anchor(&result))
                    .and_then(|()| session.verify_booked(&request, &result))
                {
                    state.blocked = true;
                    return Err(classified(error));
                }
                // Auch bei einem Fehler nach dem Commit erst nach dem
                // Wiederanlauf Erfolg anzeigen. Die Buchungs-ID bleibt erhalten.
                if let Err(error) = session.sync_control() {
                    state.blocked = true;
                    return Err(error);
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

    /// Interne Schnittstelle für die automatische Sicherung.
    ///
    /// Schreibt eine konsistente Kopie beider Dateien als `demo.sqlite3` und
    /// `checkout.sqlite3` in das leere oder neue Verzeichnis `target`. Beide
    /// Kopien entstehen unter der Kassensperre ohne dazwischenliegende
    /// Änderung (`VACUUM INTO`, unabhängig vom WAL). Anschließend wird die
    /// Kopie mit [`verify_backup`] geprüft. Liefert die gesicherte Generation.
    pub fn backup(&self, dir: &Path, target: &Path) -> Result<i64, String> {
        self.with_session(dir, Access::Read, |session| session.backup(target))
    }

    pub fn backup_identity(&self, dir: &Path) -> Result<(String, i64), String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            Ok((
                pair_token(&session.journal, "main")?.ok_or(PAIR)?,
                session.generation()?.0,
            ))
        })
    }

    fn with_session<T>(
        &self,
        dir: &Path,
        access: Access,
        action: impl FnOnce(&Session) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
        if state.blocked {
            return Err(UNKNOWN.into());
        }
        if state.session.is_none() {
            let mode = if state.trial {
                Mode::Trial
            } else {
                Mode::Productive
            };
            let session = Session::open(dir, &mut state.lock, mode, &mut Approval::Auto)?;
            state.session = Some(session);
        }
        let session = state.session.as_ref().ok_or(UNAVAILABLE)?;
        if session.dir != dir {
            return Err(PAIR.into());
        }
        if access != Access::Read {
            session.writable()?;
            // Ein nicht gesicherter Kontrollstand wird vor jeder weiteren
            // Änderung nachgeholt; sonst wird nichts geändert.
            session.sync_control()?;
        }
        if access == Access::Settled {
            session.ensure_settled()?;
        }
        let outcome = action(session).map_err(classified);
        if access != Access::Read {
            let synced = session.sync_control();
            if outcome.is_ok() {
                synced?;
            }
        }
        outcome
    }

    pub fn park_order(&self, dir: &Path, order: ParkedOrder) -> Result<ParkedOrder, String> {
        self.with_session(dir, Access::Settled, |session| {
            session.ledger_change(|store| store.park_order(&order).map_err(financial_error))
        })
    }

    pub fn start_drawer(
        &self,
        dir: &Path,
        id: &str,
        sale: Option<i64>,
        employee: Option<&str>,
    ) -> Result<bool, String> {
        self.with_session(dir, Access::Settled, |s| {
            if s.store.drawer_started(id, sale, employee)? {
                return Ok(false);
            }
            self.operator(s, employee)?;
            s.ledger_change(|store| store.start_drawer(id, sale, employee))
        })
    }

    pub fn finish_drawer(&self, dir: &Path, id: &str, outcome: &str) -> Result<(), String> {
        self.with_session(dir, Access::Write, |s| {
            s.ledger_change(|store| store.finish_drawer(id, outcome))
        })
    }

    pub fn time_entries(
        &self,
        dir: &Path,
        id: &str,
    ) -> Result<Vec<crate::store::time::Entry>, String> {
        self.with_session(dir, Access::Read, |s| {
            let auth = self.2.lock().map_err(|_| UNAVAILABLE)?;
            let current = auth.current.as_deref().ok_or("Bitte zuerst anmelden.")?;
            auth.authorize(&s.store, Some(current), current != id)?;
            s.store.time_entries(id)
        })
    }

    pub fn record_time(
        &self,
        dir: &Path,
        request: crate::store::time::Request,
    ) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |s| {
            self.2.lock().map_err(|_| UNAVAILABLE)?.authorize(
                &s.store,
                Some(&request.recorded_by_id),
                request.replaces_id.is_some(),
            )?;
            if s.store.time_saved(&request)? {
                return Ok(());
            }
            s.ledger_change(|store| store.record_time(&request))
        })
    }
    pub fn list_employees(&self, dir: &Path) -> Result<Vec<crate::store::staff::Employee>, String> {
        self.with_session(dir, Access::Read, |s| s.store.employees())
    }
    pub fn verify_employee_pin(&self, dir: &Path, id: &str, pin: &str) -> Result<(), String> {
        self.with_session(dir, Access::Read, |s| {
            self.2
                .lock()
                .map_err(|_| UNAVAILABLE)?
                .verify(&s.store, id, pin)
        })
    }
    fn operator(&self, s: &Session, id: Option<&str>) -> Result<(), String> {
        self.2
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .authorize(&s.store, id, false)
    }
    pub fn require_manager(&self, dir: &Path) -> Result<(), String> {
        self.with_session(dir, Access::Read, |s| self.manager(s))
    }
    fn manager(&self, s: &Session) -> Result<(), String> {
        let auth = self.2.lock().map_err(|_| UNAVAILABLE)?;
        auth.authorize(&s.store, auth.current.as_deref(), true)
    }
    pub fn save_employee(
        &self,
        dir: &Path,
        request: crate::store::staff::EmployeeRequest,
    ) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |s| {
            if s.store.employee_saved(&request)? {
                return Ok(());
            }
            self.manager(s)?;
            if s.store.pending_movement()?.is_some() {
                return Err("Bitte zuerst die letzte Kassenbewegung abgleichen.".into());
            }
            s.ledger_change(|store| store.save_employee(&request))?;
            let mut auth = self.2.lock().map_err(|_| UNAVAILABLE)?;
            if auth.current.as_ref() == Some(&request.id) {
                auth.current = None;
            }
            Ok(())
        })
    }

    pub fn get_settings(&self, dir: &Path) -> Result<crate::store::Settings, String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            session.store.get_settings()
        })
    }

    pub fn save_settings(
        &self,
        dir: &Path,
        id: &str,
        settings: crate::store::Settings,
    ) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |session| {
            self.manager(session)?;
            if session.store.settings_saved(id, &settings)? {
                return Ok(());
            }
            session.ledger_change(|store| store.save_settings(id, &settings))
        })
    }

    pub fn get_catalog(&self, dir: &Path) -> Result<Catalog, String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            session.store.get_catalog().map_err(financial_error)
        })
    }

    /// Katalogänderungen sind nur ohne offene oder ungeklärte Zahlung erlaubt.
    #[cfg(test)]
    pub fn save_catalog(&self, dir: &Path, catalog: Catalog) -> Result<Catalog, String> {
        self.save_catalog_once(dir, &uuid::Uuid::new_v4().to_string(), catalog)
    }
    pub fn save_catalog_once(
        &self,
        dir: &Path,
        id: &str,
        catalog: Catalog,
    ) -> Result<Catalog, String> {
        self.with_session(dir, Access::Settled, |session| {
            self.manager(session)?;
            if let Some(saved) = session.store.replayed_catalog(id, &catalog)? {
                return Ok(saved);
            }
            session.ledger_change(|store| {
                store
                    .save_catalog_once(id, catalog)
                    .map_err(financial_error)
            })
        })
    }

    pub fn list_parked_orders(&self, dir: &Path) -> Result<Vec<ParkedOrder>, String> {
        self.with_session(dir, Access::Read, |session| {
            session.store.list_parked_orders().map_err(financial_error)
        })
    }

    pub fn get_parked_order(&self, dir: &Path, id: &str) -> Result<Option<ParkedOrder>, String> {
        self.with_session(dir, Access::Read, |session| {
            session.store.get_parked_order(id).map_err(financial_error)
        })
    }

    pub fn list_sales(&self, dir: &Path, before: Option<i64>) -> Result<SalesPage, String> {
        self.with_session(dir, Access::Read, |session| {
            session
                .store
                .list_sales_page(before)
                .map_err(financial_error)
                .and_then(|page| session.page(page))
        })
    }

    pub fn discard(&self, dir: &Path, id: &str) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |session| {
            session.ledger_change(|store| store.discard_parked_order(id).map_err(financial_error))
        })
    }

    pub fn refund(&self, dir: &Path, id: i64) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |session| {
            session.allow_manual_refund(id)?;
            session.ledger_change(|store| store.confirm_card_refund(id).map_err(financial_error))
        })
    }

    pub fn reverse_sale(
        &self,
        dir: &Path,
        request: ReverseSaleRequest,
    ) -> Result<SaleResult, String> {
        self.with_session(dir, Access::Settled, |session| {
            self.operator(session, request.employee_id.as_deref())?;
            session.ledger_change(|store| store.reverse_sale(&request).map_err(financial_error))
        })
    }

    // Die PIN ändert nur den Kartenkanal, nie Journal oder Sicherungsstand.
    pub fn save_card_pin(
        &self,
        dir: &Path,
        pin: zeroize::Zeroizing<String>,
    ) -> Result<crate::store::CardPinStatus, String> {
        // Kartenversuche und Schlüsselbund ändern sich auch ohne Journalbuchung.
        // Eine bereits vorgemerkte Zahlung darf nach PIN-Eingabe weiterlaufen.
        self.with_session(dir, Access::Write, |session| {
            session.store.save_card_pin(pin)
        })
    }

    pub fn fiscal(
        &self,
        dir: &Path,
        request: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let read = matches!(
            request["action"].as_str(),
            Some("status" | "reveal" | "findSpecial")
        );
        self.with_session(
            dir,
            if read { Access::Read } else { Access::Settled },
            |session| {
                session.check_pair()?;
                if matches!(
                    request["action"].as_str(),
                    Some("configure" | "register" | "reveal")
                ) {
                    self.manager(session)?;
                }
                if read {
                    session.store.fiscal(dir, request)
                } else {
                    session.ledger_change(|store| store.fiscal(dir, request))
                }
            },
        )
    }

    pub fn business(&self, dir: &Path) -> Result<crate::store::ReceiptBusiness, String> {
        self.with_session(dir, Access::Read, |s| s.store.business())
    }

    pub fn save_business(
        &self,
        dir: &Path,
        business: crate::store::ReceiptBusiness,
    ) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |s| {
            s.check_pair()?;
            if s.store
                .replayed_business(&business)
                .map_err(financial_error)?
            {
                return Ok(());
            }
            self.manager(s)?;
            s.ledger_change(|store| store.save_business(&business).map_err(financial_error))
        })
    }

    /// Aktuell offene Schicht mit Sollbestand, sonst `None`.
    pub fn get_shift(&self, dir: &Path) -> Result<Option<Shift>, String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            session.store.current_shift().map_err(financial_error)
        })
    }

    /// Abgeschlossene Schichten, neueste zuerst.
    pub fn list_shifts(&self, dir: &Path, before_id: Option<i64>) -> Result<ShiftsPage, String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            session
                .store
                .list_shifts(before_id)
                .map_err(financial_error)
        })
    }

    /// Eröffnet die Schicht. Eine offene Zahlung aus der Zeit vor der
    /// Schichtführung bleibt abschließbar und zählt dann zu dieser Schicht.
    /// Eine Wiederholung mit gleicher Buchungs-ID liefert dieselbe Schicht
    /// ohne neuen Datenstand (unter der Kassensperre geprüft).
    pub fn open_shift(&self, dir: &Path, request: OpenShiftRequest) -> Result<Shift, String> {
        self.with_session(dir, Access::Write, |session| {
            session.check_pair()?;
            if let Some(shift) = session
                .store
                .replayed_open_shift(&request)
                .map_err(financial_error)?
            {
                return Ok(shift);
            }
            self.operator(session, request.employee_id.as_deref())?;
            session.ledger_change(|store| store.open_shift(&request).map_err(financial_error))
        })
    }

    pub fn pending_movement(&self, dir: &Path) -> Result<Option<CashMovementRequest>, String> {
        self.with_session(dir, Access::Read, |s| {
            s.check_pair()?;
            s.store.pending_movement()
        })
    }

    pub fn prepare_movement(&self, dir: &Path, request: CashMovementRequest) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |s| {
            self.operator(s, request.employee_id.as_deref())?;
            s.ledger_change(|store| store.prepare_movement(&request))
        })
    }

    pub fn acknowledge_movement(&self, dir: &Path, id: &str, booked: bool) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |s| {
            s.ledger_change(|store| store.acknowledge_movement(id, booked))
        })
    }

    /// Begründete Einlage oder Entnahme in der offenen Schicht.
    pub fn cash_movement(&self, dir: &Path, request: CashMovementRequest) -> Result<Shift, String> {
        self.with_session(dir, Access::Write, |session| {
            session.check_pair()?;
            if let Some(shift) = session
                .store
                .replayed_cash_movement(&request)
                .map_err(financial_error)?
            {
                return Ok(shift);
            }
            if session.store.pending_movement()?.as_ref() != Some(&request) {
                return Err("Die vorgemerkte Bewegung stimmt nicht überein.".into());
            }
            session.ledger_change(|store| store.cash_movement(&request).map_err(financial_error))
        })
    }

    /// Schließt die Schicht. Solange eine Zahlung reserviert oder ihr
    /// Buchungsstatus ungeklärt ist, bleibt die Schicht offen.
    pub fn close_shift(&self, dir: &Path, request: CloseShiftRequest) -> Result<Shift, String> {
        self.with_session(dir, Access::Write, |session| {
            session.check_pair()?;
            if let Some(shift) = session
                .store
                .replayed_close_shift(&request)
                .map_err(financial_error)?
            {
                return Ok(shift);
            }
            if session.current()?.is_some_and(|c| c.result.is_none()) {
                return Err(OPEN_PAYMENT.into());
            }
            if session.store.pending_movement()?.is_some() {
                return Err("Bitte zuerst die letzte Kassenbewegung abgleichen.".into());
            }
            self.operator(session, request.employee_id.as_deref())?;
            session.ledger_change(|store| store.close_shift(&request).map_err(financial_error))
        })
    }

    /// Tagesbericht für das UTC-Intervall `[from, to)`.
    pub fn daily_report(&self, dir: &Path, from: &str, to: &str) -> Result<DailyReport, String> {
        self.report_period(dir, from, to, None, true)
    }
    pub fn report_period(
        &self,
        dir: &Path,
        from: &str,
        to: &str,
        employee: Option<&str>,
        detail: bool,
    ) -> Result<DailyReport, String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            let mut report = session
                .store
                .period(from, to, employee, detail)
                .map_err(financial_error)?;
            for receipt in &mut report.receipts {
                if receipt.card_cents != 0 {
                    receipt.terminal = session
                        .sale_terminal(receipt.reversal_of_sale_id.unwrap_or(receipt.sale_id))?;
                }
            }
            Ok(report)
        })
    }

    /// Wiener Kalendertage mit Buchungen (für Probe-Wiederherstellungen).
    pub fn booking_days(&self, dir: &Path) -> Result<Vec<String>, String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            session.store.booking_days().map_err(financial_error)
        })
    }

    /// Vollständiger geprüfter Beleg, auch für Stornos.
    pub fn get_receipt(&self, dir: &Path, sale_id: i64) -> Result<SaleRecord, String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            session
                .store
                .get_receipt(sale_id)
                .map_err(financial_error)
                .and_then(|sale| session.decorate(sale))
        })
    }

    /// Belegsuche nach Original-/Stornonummer und Wiener Datum.
    pub fn search_sales(&self, dir: &Path, query: SalesQuery) -> Result<SalesPage, String> {
        self.with_session(dir, Access::Read, |session| {
            session.check_pair()?;
            session
                .store
                .search_sales(&query)
                .map_err(financial_error)
                .and_then(|page| session.page(page))
        })
    }
}

fn storage_error(message: String) -> String {
    if message.contains("database is locked") || message.contains("database table is locked") {
        LOCKED.into()
    } else if is_full(&message) {
        FULL.into()
    } else if is_io(&message) {
        IO.into()
    } else {
        UNKNOWN.into()
    }
}

fn is_full(message: &str) -> bool {
    message.contains("database or disk is full") || message == FULL
}

fn is_io(message: &str) -> bool {
    message.contains("disk I/O error") || message == IO
}

/// Speicher- und E/A-Fehler erhalten eine eindeutige Handlungsanweisung;
/// alle anderen Meldungen bleiben unverändert.
fn classified(message: String) -> String {
    if is_full(&message) {
        FULL.into()
    } else if is_io(&message) {
        IO.into()
    } else {
        message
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

fn sql_error(error: rusqlite::Error) -> String {
    storage_error(error.to_string())
}

pub(crate) fn private_directory(dir: &Path) -> std::io::Result<()> {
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

/// Paarkennung in `main` (Journal) oder `ledger` (Verkaufsdatei), falls vorhanden.
fn pair_token(journal: &Connection, schema: &str) -> Result<Option<String>, String> {
    let exists: bool = journal
        .query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM {schema}.sqlite_master WHERE type='table' AND name='register_pair')"
            ),
            [],
            |r| r.get(0),
        )
        .map_err(|_| PAIR)?;
    if !exists {
        return Ok(None);
    }
    journal
        .query_row(
            &format!("SELECT token FROM {schema}.register_pair WHERE slot=1"),
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| PAIR.into())
}

/// Inhaltliche Rolle einer vorhandenen Kassendatei.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileRole {
    Ledger,
    Journal,
    Mixed,
    /// Nicht eindeutig oder nicht lesbar. Die weiteren Prüfungen entscheiden.
    Unknown,
}

/// Tabellen, die ausschließlich das Journal anlegt.
const JOURNAL_TABLES: [&str; 6] = [
    "checkout",
    "reservation",
    "released",
    "checkout_anchor",
    "confirmed_sale",
    "register_generation",
];

/// Bestimmt die Rolle ausschließlich lesend: Die Verkaufsdatei hat immer
/// `sales`, das Journal nie. Journaltabellen kommen nur im Journal vor.
fn file_role(path: &Path) -> FileRole {
    // `immutable=1`: weder Sperren noch -wal/-shm anlegen. Ein noch nicht
    // zurückgeschriebener WAL-Inhalt fehlt dabei höchstens; das ergibt
    // `Unknown`, aber nie die falsche Rolle.
    let Some(raw) = path.to_str() else {
        return FileRole::Unknown;
    };
    let mut encoded = raw
        .replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23");
    if cfg!(windows) {
        if let Some(local) = encoded.strip_prefix(r"\\?\") {
            encoded = local.to_owned();
        }
        encoded = encoded.replace('\\', "/");
    }
    let uri = if encoded.starts_with('/') {
        format!("file://{encoded}?immutable=1")
    } else if path.is_absolute() {
        format!("file:///{encoded}?immutable=1")
    } else {
        format!("file:{encoded}?immutable=1")
    };
    let Ok(conn) = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return FileRole::Unknown;
    };
    let has = |table: &str| -> Option<bool> {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_master WHERE type='table' AND name=?1)",
            [table],
            |r| r.get(0),
        )
        .ok()
    };
    let Some(sales) = has("sales") else {
        return FileRole::Unknown;
    };
    let mut journal = false;
    for table in JOURNAL_TABLES {
        match has(table) {
            Some(found) => journal |= found,
            None => return FileRole::Unknown,
        }
    }
    match (sales, journal) {
        (true, false) => FileRole::Ledger,
        (false, true) => FileRole::Journal,
        (true, true) => FileRole::Mixed,
        _ => FileRole::Unknown,
    }
}

fn table_exists(journal: &Connection, table: &str) -> Result<bool, String> {
    journal
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_master WHERE type='table' AND name=?1)",
            [table],
            |r| r.get(0),
        )
        .map_err(|_| PAIR.into())
}

/// Wiederaufnehmbare erstmalige Paarbildung in zwei Einzelschritten:
/// zuerst das Journal, danach die Verkaufsdatei. Ein Abbruch dazwischen
/// hinterlässt einen einseitigen Teilstand, den der nächste Start mit
/// derselben Kennung fortsetzt.
/// Eine ausdrückliche Freigabe (`approved`) wird im selben ersten Schritt
/// dauerhaft festgehalten, damit ein Abbruch danach ohne neue Prüfung
/// fortgesetzt wird.
fn form_pair(
    journal: &Connection,
    tx: rusqlite::Transaction<'_>,
    token: Option<String>,
    approved: Option<&str>,
) -> Result<(), String> {
    let token = match token {
        Some(token) => token,
        None => journal
            .query_row("SELECT hex(randomblob(16))", [], |r| r.get(0))
            .map_err(|_| UNAVAILABLE)?,
    };
    tx.execute_batch(
        "DROP TABLE IF EXISTS main.register_pending;
         CREATE TABLE IF NOT EXISTS main.register_pair(slot INTEGER PRIMARY KEY CHECK(slot=1), token TEXT NOT NULL);",
    )
    .map_err(|_| UNAVAILABLE)?;
    tx.execute(
        "INSERT OR REPLACE INTO main.register_pair(slot,token) VALUES(1,?1)",
        [&token],
    )
    .map_err(|_| UNAVAILABLE)?;
    tx.execute(
        "INSERT OR REPLACE INTO main.register_generation(slot,known,pending) \
         SELECT 1, generation, NULL FROM ledger.ledger_generation WHERE slot=1",
        [],
    )
    .map_err(|_| UNAVAILABLE)?;
    if let Some(digest) = approved {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS main.legacy_approval(slot INTEGER PRIMARY KEY CHECK(slot=1), digest TEXT NOT NULL, approved_at TEXT NOT NULL);",
        )
        .map_err(|_| UNAVAILABLE)?;
        tx.execute(
            "INSERT OR REPLACE INTO main.legacy_approval(slot,digest,approved_at) \
             VALUES(1,?1,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            [digest],
        )
        .map_err(|_| UNAVAILABLE)?;
    }
    tx.commit().map_err(|_| UNAVAILABLE)?;
    boundary("paar-journal");
    let tx =
        rusqlite::Transaction::new_unchecked(journal, rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_error)?;
    if let Some(expected) = approved {
        if stock_digest(&tx)? != expected {
            return Err(LEGACY_STALE.into());
        }
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS ledger.register_pair(slot INTEGER PRIMARY KEY CHECK(slot=1), token TEXT NOT NULL);",
    )
    .map_err(|_| UNAVAILABLE)?;
    tx.execute(
        "INSERT OR REPLACE INTO ledger.register_pair(slot,token) VALUES(1,?1)",
        [&token],
    )
    .map_err(|_| UNAVAILABLE)?;
    tx.commit().map_err(|_| UNAVAILABLE.into())
}

/// Bei einem ungepaarten Altbestand muss das Journal den neuesten
/// Originalverkauf oder eine noch offene Zahlung enthalten. Eine offene
/// Zahlung gilt nur dann automatisch als zugehörig, wenn sie eine exakt
/// passende, unverkaufte Parkbestellung dieser Verkaufsdatei abschließt.
/// Format, unbenutzte Buchungs-ID und Standardkatalog allein belegen keine
/// Zugehörigkeit: Dann ist eine ausdrückliche Bestandsprüfung nötig.
fn verify_legacy(journal: &Connection, store: &Store) -> Result<Legacy, String> {
    for table in ["reservation", "released"] {
        let rows: bool = journal
            .query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM main.{table})"),
                [],
                |r| r.get(0),
            )
            .map_err(|_| PAIR)?;
        if rows {
            return Err(LEGACY.into());
        }
    }
    let newest: Option<String> = journal
        .query_row(
            "SELECT request_id FROM ledger.sales WHERE is_reversal=0 ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| PAIR)?;
    let checkout: Option<String> = journal
        .query_row("SELECT request FROM main.checkout WHERE slot=1", [], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|_| PAIR)?;
    let json = match (&newest, checkout) {
        (None, None) => return Ok(Legacy::Clear),
        (Some(_), None) => return Err(LEGACY.into()),
        (_, Some(json)) => json,
    };
    let request = parse_journal_request(&json).map_err(|_| LEGACY)?;
    if newest.as_deref() == Some(request.request_id.as_str()) {
        return match store.status(&request) {
            Ok(Some(_)) => Ok(Legacy::Clear),
            _ => Err(LEGACY.into()),
        };
    }
    adopt_open(journal, store, &json, request, newest.is_none())
}

/// Offene Zahlung eines ungepaarten Altbestands. Phase 2 (fb0d360) schrieb
/// eine Anfrage erst nach der Buchung des vorherigen Journalvorgangs und
/// überschrieb dessen Eintrag; die offene Zahlung steht deshalb nicht als
/// neuester Verkauf in der Verkaufsdatei. In Frage kommt nur eine Anfrage
/// im Phase-2-Format mit unbenutzter Buchungs-ID oder, ohne jeden Verkauf,
/// eine Phase-1-Anfrage. Beide müssen die vollständige Statusprüfung
/// (Katalog, Zahlungen, Parkbestellung) mit den migrierten Sätzen bestehen.
fn adopt_open(
    journal: &Connection,
    store: &Store,
    json: &str,
    request: SaleRequest,
    no_sales: bool,
) -> Result<Legacy, String> {
    let phase_two = open_phase_two(journal, json, &request.request_id)?;
    if !phase_two && !no_sales {
        return Err(LEGACY.into());
    }
    let candidate = if phase_two {
        migrated_rates(&request).unwrap_or(request)
    } else {
        request
    };
    if !matches!(store.status(&candidate), Ok(None)) {
        return Err(LEGACY.into());
    }
    // Die Statusprüfung hat die exakt gleiche, unverkaufte Parkbestellung
    // dieser Verkaufsdatei nachgewiesen: eindeutig zugeordnet.
    if candidate.parked_order_id.is_some() {
        return Ok(Legacy::Clear);
    }
    let reason = if phase_two {
        LegacyReason::NoParkedReference
    } else {
        LegacyReason::NoPriorSale
    };
    Ok(Legacy::Review(Box::new(legacy_review(
        journal, candidate, reason,
    )?)))
}

/// Stellt die lesende Vorschau samt Prüfkennung zusammen.
fn legacy_review(
    journal: &Connection,
    request: SaleRequest,
    reason: LegacyReason,
) -> Result<LegacyReview, String> {
    let total_cents = request
        .payments
        .iter()
        .try_fold(0i64, |sum, p| sum.checked_add(p.amount_cents))
        .ok_or(LEGACY)?;
    let card_payment = has_card(&request);
    let (sale_count, parked_orders): (i64, i64) = journal
        .query_row(
            "SELECT (SELECT COUNT(*) FROM ledger.sales), (SELECT COUNT(*) FROM ledger.parked_orders)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(sql_error)?;
    let last_sale = journal
        .query_row(
            "SELECT id, request_id, created_at, total_cents FROM ledger.sales ORDER BY id DESC LIMIT 1",
            [],
            |r| {
                Ok(LegacySale {
                    sale_id: r.get(0)?,
                    request_id: r.get(1)?,
                    created_at: r.get(2)?,
                    total_cents: r.get(3)?,
                })
            },
        )
        .optional()
        .map_err(sql_error)?;
    Ok(LegacyReview {
        reason,
        request,
        total_cents,
        card_payment,
        sale_count,
        last_sale,
        parked_orders,
        digest: stock_digest(journal)?,
    })
}

/// Prüfkennung über den vollständigen Inhalt beider Dateien: Tabellen mit
/// Schema und allen Zeilen in stabiler Reihenfolge, ohne Paar-Metadaten.
/// Zeilen einzeln einlesen, auch bei einer umfangreichen Verkaufshistorie.
/// Jede Änderung an Verkäufen, Zahlungen, Parkbestellungen, Katalog oder
/// Journal ergibt eine andere Kennung.
fn stock_digest(journal: &Connection) -> Result<String, String> {
    use rusqlite::types::ValueRef;
    use sha2::{Digest, Sha256};
    fn field(out: &mut Sha256, tag: u8, bytes: &[u8]) {
        out.update([tag]);
        out.update((bytes.len() as u64).to_be_bytes());
        out.update(bytes);
    }
    let mut data = Sha256::new();
    for schema in ["main", "ledger"] {
        let tables: Vec<(String, String)> = {
            let mut stmt = journal
                .prepare(&format!(
                    "SELECT name, ifnull(sql,'') FROM {schema}.sqlite_master \
                     WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name"
                ))
                .map_err(sql_error)?;
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(sql_error)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(sql_error)?;
            rows
        };
        for (name, sql) in tables {
            if PAIR_META.contains(&name.as_str()) {
                continue;
            }
            field(&mut data, b'S', schema.as_bytes());
            field(&mut data, b'T', name.as_bytes());
            field(&mut data, b'D', sql.as_bytes());
            let mut stmt = journal
                .prepare(&format!(
                    "SELECT * FROM {schema}.\"{}\" ORDER BY rowid",
                    name.replace('"', "\"\"")
                ))
                .map_err(sql_error)?;
            let columns = stmt.column_count();
            let mut rows = stmt.query([]).map_err(sql_error)?;
            while let Some(row) = rows.next().map_err(sql_error)? {
                data.update(b"R");
                for index in 0..columns {
                    match row.get_ref(index).map_err(sql_error)? {
                        ValueRef::Null => field(&mut data, b'n', &[]),
                        ValueRef::Integer(v) => field(&mut data, b'i', &v.to_be_bytes()),
                        ValueRef::Real(v) => field(&mut data, b'r', &v.to_bits().to_be_bytes()),
                        ValueRef::Text(v) => field(&mut data, b't', v),
                        ValueRef::Blob(v) => field(&mut data, b'b', v),
                    }
                }
            }
        }
    }
    Ok(format!("{:x}", data.finalize()))
}

/// Gespeicherte Prüfkennung einer bereits erteilten Freigabe.
fn stored_approval(journal: &Connection) -> Result<Option<String>, String> {
    if !table_exists(journal, "legacy_approval")? {
        return Ok(None);
    }
    journal
        .query_row(
            "SELECT digest FROM main.legacy_approval WHERE slot=1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| PAIR.into())
}

/// Nur nach parse_journal_request aufrufen. Die Pflichtfelder sind bereits
/// geprüft. Phase 2 hatte weder Trinkgeld noch einen Buchungsanker oder
/// eigene Katalogrevisionen. Auch spätere Versionen schrieben zeitweise
/// kein tipCents, ihre eigenen Steuersätze müssen unverändert bleiben.
fn open_phase_two(journal: &Connection, json: &str, request_id: &str) -> Result<bool, String> {
    let candidate: bool = journal
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM main.checkout_anchor)
                AND NOT EXISTS(SELECT 1 FROM ledger.sales WHERE request_id=?1)
                AND EXISTS(SELECT 1 FROM ledger.catalog_meta WHERE revision=1)",
            [request_id],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if !candidate {
        return Ok(false);
    }
    let raw: serde_json::Value = serde_json::from_str(json).map_err(|_| UNKNOWN)?;
    let fields =
        |value: &serde_json::Value, count| value.as_object().is_some_and(|obj| obj.len() == count);
    Ok(fields(&raw, 6)
        && raw["payments"]
            .as_array()
            .is_some_and(|items| items.iter().all(|payment| fields(payment, 4)))
        && raw["lines"].as_array().is_some_and(|items| {
            items.iter().all(|line| {
                fields(line, 8)
                    && matches!(line["vatRate"].as_i64(), Some(10 | 20))
                    && line["extras"]
                        .as_array()
                        .is_some_and(|extras| extras.iter().all(|extra| fields(extra, 3)))
            })
        }))
}

/// Wendet die Steuersatzänderung aus `migrations/0004_rates.sql` auf eine
/// Phase-2-Anfrage an, wie sie die Migration für Parkpositionen ausführt:
/// Ayran von 20 % auf 10 %, Kornspitz ohne Extras von 10 % auf 4,9 %.
/// Kornspitz mit Extras bleibt bei 10 %. Nur die damaligen Katalogsätze
/// werden umgestellt; Beträge, Zahlungen, IDs und Park-ID bleiben gleich.
/// `None`, wenn keine Position betroffen ist.
fn migrated_rates(request: &SaleRequest) -> Option<SaleRequest> {
    let mut copy = request.clone();
    let mut changed = false;
    for line in &mut copy.lines {
        let rate = match (
            line.product_id.as_str(),
            line.extras.is_empty(),
            line.vat_rate,
        ) {
            ("ayran", _, 200) => 100,
            ("kornspitz", true, 100) => 49,
            _ => continue,
        };
        line.vat_rate = rate;
        changed = true;
    }
    changed.then_some(copy)
}

/// Prüft eine mit [`Register::backup`] erstellte Kopie ausschließlich lesend:
/// Integrität beider Dateien, bekannte Schemaversion, gleiche Paarkennung,
/// abgeschlossener gleicher Generationsstand und vorhandene zuletzt
/// bestätigte Buchung. Liefert die Generation der Sicherung.
pub fn verify_backup(dir: &Path) -> Result<i64, String> {
    const INVALID: &str = "Die Sicherung ist unvollständig oder beschädigt.";
    let sql_failure = |err: rusqlite::Error| -> String {
        use rusqlite::ErrorCode::*;
        match err.sqlite_error_code() {
            Some(DiskFull) => FULL,
            Some(ReadOnly | PermissionDenied) => NO_ACCESS,
            Some(CannotOpen | SystemIoFailure | DatabaseBusy | DatabaseLocked) => IO,
            _ => INVALID,
        }
        .to_owned()
    };
    let open = |name: &str| {
        Connection::open_with_flags(
            dir.join(name),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(sql_failure)
    };
    let ledger = open("demo.sqlite3")?;
    let journal = open("checkout.sqlite3")?;
    for conn in [&ledger, &journal] {
        let check: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(sql_failure)?;
        if check != "ok" {
            return Err(INVALID.into());
        }
    }
    // Vorversionen haben dasselbe Journal, aber noch keine Zusatzspalten.
    // Auf der Sicherung selbst bleibt ausschließlich der Lesezugriff offen.
    let version = ensure_known_schema(&ledger)?;
    if !(9..=SCHEMA_VERSION).contains(&version) {
        return Err(INVALID.into());
    }
    let ledger = if version < SCHEMA_VERSION {
        let mut copy = Connection::open_in_memory().map_err(sql_failure)?;
        let result = rusqlite::backup::Backup::new(&ledger, &mut copy)
            .map_err(sql_failure)?
            .step(-1)
            .map_err(sql_failure)?;
        if !matches!(result, rusqlite::backup::StepResult::Done) {
            return Err(IO.into());
        }
        crate::store::migrate_database(&mut copy).map_err(classified)?;
        copy
    } else {
        ledger
    };
    check_journal_complete(&ledger).map_err(classified)?;
    // Beträge, Zeitpunkte, Baranteile und Zuordnungen müssen übereinstimmen.
    Store::verify_journal(&ledger).map_err(classified)?;
    let token = |conn: &Connection| -> Result<String, String> {
        conn.query_row("SELECT token FROM register_pair WHERE slot=1", [], |r| {
            r.get(0)
        })
        .map_err(sql_failure)
    };
    if token(&ledger)? != token(&journal)? {
        return Err(PAIR.into());
    }
    let (known, pending): (i64, Option<i64>) = journal
        .query_row(
            "SELECT known, pending FROM register_generation WHERE slot=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(sql_failure)?;
    let generation: i64 = ledger
        .query_row(
            "SELECT generation FROM ledger_generation WHERE slot=1",
            [],
            |r| r.get(0),
        )
        .map_err(sql_failure)?;
    if pending.is_some() || generation != known {
        return Err(PAIR.into());
    }
    let confirmed: Option<(String, i64)> = journal
        .query_row(
            "SELECT request_id, sale_id FROM confirmed_sale WHERE slot=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql_failure)?;
    if let Some((request_id, sale_id)) = confirmed {
        let present: bool = ledger
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sales WHERE id=?1 AND request_id=?2 AND is_reversal=0)",
                rusqlite::params![sale_id, request_id],
                |r| r.get(0),
            )
            .map_err(sql_failure)?;
        if !present {
            return Err(PAIR.into());
        }
    }
    Ok(known)
}

impl Session {
    fn open(
        dir: &Path,
        guard: &mut Option<RegisterLock>,
        mode: Mode,
        approval: &mut Approval,
    ) -> Result<Self, String> {
        let preview = matches!(approval, Approval::Preview(_));
        private_directory(dir).map_err(|_| UNAVAILABLE)?;
        // Die Sperre gilt genau für das geöffnete Verzeichnis.
        if guard.as_ref().is_some_and(|locked| locked.0 != dir) {
            *guard = None;
        }
        if guard.is_none() {
            let lock = File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join("register.lock"))
                .map_err(|_| UNAVAILABLE)?;
            lock.try_lock()
                .map_err(|_| "Die Kasse ist bereits geöffnet. Schließen Sie das andere Fenster.")?;
            *guard = Some(RegisterLock(dir.to_path_buf(), lock));
        }
        if dir
            .join("register.restored")
            .try_exists()
            .map_err(|_| UNAVAILABLE)?
            || dir.join("Bestand").is_dir()
        {
            return Err("Kassenstand wurde gewechselt. Kasse bitte neu starten.".into());
        }
        if mode == Mode::Productive {
            crate::recovery::cleanup_imports(dir)?;
        }
        let sales_path = dir.join("demo.sqlite3");
        let journal_path = dir.join("checkout.sqlite3");
        // Einrichtungsmarke oder Kontrollstand: beide belegen ein bestehendes Paar.
        let initialized = dir
            .join(control::MARKER)
            .try_exists()
            .map_err(|_| UNAVAILABLE)?
            || control::exists(dir)?;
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
        // Vertauschte oder doppelte Dateien vor jedem Schreibzugriff erkennen:
        // Store::open würde sonst ein Journal zur Verkaufsdatei migrieren.
        for (path, exists, expected) in [
            (&sales_path, sales_exists, FileRole::Ledger),
            (&journal_path, journal_exists, FileRole::Journal),
        ] {
            if exists && !empty(path) {
                let role = file_role(path);
                if role != expected && role != FileRole::Unknown {
                    return Err(PAIR.into());
                }
            }
        }
        // Store::open prüft die Schemaversion vor jedem Schreibzugriff.
        let mut store = Store::open(&sales_path).map_err(|e| match classified(e).as_str() {
            NEWER_SCHEMA => NEWER_SCHEMA.to_owned(),
            FULL => FULL.to_owned(),
            IO => IO.to_owned(),
            _ => UNAVAILABLE.to_owned(),
        })?;
        store.require_shifts();
        if !initialized {
            // Verkaufsdatei migriert, Journal noch unverändert.
            boundary("verkaufsdatei-migriert");
        }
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
        journal
            .execute_batch(JOURNAL_SCHEMA)
            .and_then(|_| journal.execute_batch(include_str!("../migrations/terminal_journal.sql")))
            .map_err(|_| UNAVAILABLE)?;
        let journal_token = pair_token(&journal, "main")?;
        let ledger_token = pair_token(&journal, "ledger")?;
        let paired = matches!((&journal_token, &ledger_token), (Some(a), Some(b)) if a == b);
        if !initialized && !paired {
            // Während des Abgleichs beide Dateien gegen weitere Schreiber
            // sperren, bis die geprüfte Freigabe im Journal feststeht.
            let tx = rusqlite::Transaction::new_unchecked(
                &journal,
                rusqlite::TransactionBehavior::Immediate,
            )
            .map_err(sql_error)?;
            let data = ledger_data || has_journal_data(&journal)?;
            if !data {
                if preview {
                    return Err(LEGACY_NO_REVIEW.into());
                }
                // Erststart oder abgebrochene Einrichtung ohne Daten.
                if matches!(approval, Approval::Approve(_)) {
                    return Err(LEGACY_STALE.into());
                }
                form_pair(&journal, tx, None, None)?;
            } else {
                // Zwei verschiedene bestehende Paare werden nie vereinigt.
                if journal_token.is_some() && ledger_token.is_some() {
                    return Err(PAIR.into());
                }
                // Altbestand oder einseitiger Teilstand einer unterbrochenen
                // Übernahme: nur bei eindeutig passendem Journal oder nach
                // ausdrücklicher Freigabe genau dieses Inhalts fortsetzen.
                let approved = match verify_legacy(&journal, &store)? {
                    Legacy::Clear if preview => return Err(LEGACY_NO_REVIEW.into()),
                    Legacy::Clear if matches!(approval, Approval::Approve(_)) => {
                        return Err(LEGACY_STALE.into())
                    }
                    Legacy::Clear => None,
                    Legacy::Review(review) => match approval {
                        Approval::Preview(slot) => {
                            *slot = Some(review);
                            return Err(LEGACY_REVIEW.into());
                        }
                        Approval::Approve(expected) if **expected == *review => Some(review.digest),
                        Approval::Approve(_) => return Err(LEGACY_STALE.into()),
                        Approval::Auto => {
                            // Abbruch nach erteilter Freigabe: unverändert fortsetzen.
                            if stored_approval(&journal)?.as_deref() == Some(review.digest.as_str())
                            {
                                Some(review.digest)
                            } else {
                                return Err(LEGACY_REVIEW.into());
                            }
                        }
                    },
                };
                form_pair(
                    &journal,
                    tx,
                    journal_token.or(ledger_token),
                    approved.as_deref(),
                )?;
            }
        } else if preview {
            return Err(LEGACY_NO_REVIEW.into());
        } else if !paired {
            // Im Vorgängerformat kann die Verkaufsdatei den vorgemerkten
            // Token schon übernommen haben. Nur upgrade_generation kennt ihn.
            if journal_token.is_none()
                || ledger_token.is_none()
                || !table_exists(&journal, "register_pending")?
            {
                return Err(PAIR.into());
            }
        }
        upgrade_generation(&journal)?;
        let session = Self {
            store,
            journal,
            dir: dir.to_path_buf(),
            mode,
            hold: Cell::new(None),
            persisted: RefCell::new(None),
        };
        session.check_pair()?;
        let current = session.fingerprint()?;
        let (hold, persisted) = control::reconcile(dir, &session.journal, &current, mode)?;
        session.hold.set(hold);
        *session.persisted.borrow_mut() = persisted;
        Ok(session)
    }

    /// Aktueller, abgeschlossener Stand des Paars.
    fn fingerprint(&self) -> Result<Fingerprint, String> {
        let (known, pending, ledger) = self.generation()?;
        if pending.is_some() || known != ledger {
            return Err(UNKNOWN.into());
        }
        let (fiscal_count, fiscal_qr) = control::fiscal_head(&self.journal, "ledger")?;
        Ok(Fingerprint {
            pair: pair_token(&self.journal, "main")?.ok_or(PAIR)?,
            generation: known,
            fiscal_count,
            fiscal_qr,
        })
    }

    /// Schreibt den Kontrollstand nach einer Änderung fort. Der neue Stand
    /// muss den zuletzt geschriebenen fortsetzen.
    fn sync_control(&self) -> Result<(), String> {
        if self.mode == Mode::Trial {
            return Ok(());
        }
        self.check_pair()?;
        let current = self.fingerprint()?;
        let mut previous = self.persisted.borrow_mut();
        let control = previous.as_mut().ok_or(PAIR)?;
        if control.state == current {
            return Ok(());
        }
        control::continues(&control.state, &current, &self.journal, "ledger")?;
        // Der Nachweis der Freigabe gehört dauerhaft zur Installation.
        let mut next = control.clone();
        next.state = current;
        control::write(&self.dir, &next)?;
        *control = next;
        Ok(())
    }

    /// Buchende oder ändernde Operationen nur produktiv und ohne Sperre.
    fn writable(&self) -> Result<(), String> {
        if self.mode == Mode::Trial {
            return Err(control::TRIAL.into());
        }
        match self.hold.get() {
            Some(hold) => Err(hold.message().into()),
            None => Ok(()),
        }
    }

    fn continuity(&self) -> Result<Continuity, String> {
        self.check_pair()?;
        let current = self.fingerprint()?;
        let hold = self.hold.get();
        let mode = match (self.mode, hold) {
            (Mode::Trial, _) => ContinuityMode::Trial,
            (_, Some(_)) => ContinuityMode::Hold,
            _ => ContinuityMode::Productive,
        };
        let message = match mode {
            ContinuityMode::Trial => Some(control::TRIAL.to_string()),
            ContinuityMode::Hold => hold.map(|h| h.message().to_string()),
            ContinuityMode::Productive => None,
        };
        let evidence = hold.map(|_| {
            if current.fiscal_count > 0 {
                "lastReceipt"
            } else {
                "noFiscalHistory"
            }
        });
        Ok(Continuity {
            mode,
            hold,
            message,
            generation: current.generation,
            fiscal_receipts: current.fiscal_count,
            evidence,
        })
    }

    /// Prüft den Nachweis und gibt den Stand frei.
    fn accept(&self, evidence: &ContinuityEvidence) -> Result<(), String> {
        if self.hold.get().is_none() {
            return Ok(());
        }
        let current = self.fingerprint()?;
        control::check_evidence(evidence, &current, &self.journal)?;
        let released = control::release(&self.dir, &current, evidence)?;
        self.hold.set(None);
        *self.persisted.borrow_mut() = Some(released);
        Ok(())
    }

    /// Letzter oder offener Vorgang; ein bereits gespeicherter Verkauf wird
    /// vor jeder Erfolgsanzeige dauerhaft verankert und erneut geprüft.
    fn recover_current(&self) -> Result<Option<Checkout>, String> {
        let current = self.current()?;
        if let Some(Checkout {
            request,
            result: Some(result),
            ..
        }) = &current
        {
            self.anchor_recovered(&request.request_id, result)?;
            self.verify_booked(request, result)?;
        }
        Ok(current)
    }

    /// Identische Wiederholung eines bereits gebuchten Verkaufs.
    fn replayed(&self, request: &SaleRequest) -> Result<Option<SaleResult>, String> {
        let Some(current) = self.current()? else {
            return Ok(None);
        };
        match current {
            Checkout {
                reserved: false,
                request: booked,
                result: Some(result),
                ..
            } if booked == *request => {
                self.anchor_recovered(&booked.request_id, &result)?;
                self.verify_booked(request, &result)?;
                Ok(Some(result))
            }
            _ => Ok(None),
        }
    }

    /// Erfolgsnachweis: Journal enthält genau diese vollständige Anfrage, die
    /// Verkaufsdatei ordnet sie vollständig diesem Verkauf zu, und die
    /// bestätigte Buchung ist dauerhaft verankert.
    fn verify_booked(&self, request: &SaleRequest, result: &SaleResult) -> Result<(), String> {
        let stored = self.last_checkout()?.ok_or(UNKNOWN)?;
        if stored.request != *request
            || stored.result.as_ref() != Some(result)
            || result.request_id != request.request_id
        {
            return Err(UNKNOWN.into());
        }
        let confirmed: Option<(String, i64)> = self
            .journal
            .query_row(
                "SELECT request_id, sale_id FROM main.confirmed_sale WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(sql_error)?;
        if confirmed != Some((result.request_id.clone(), result.sale_id)) {
            return Err(UNKNOWN.into());
        }
        Ok(())
    }

    /// Prüft Paarkennung, Generationsstand und die zuletzt bestätigte
    /// Buchung. Schließt einen unterbrochenen Generationswechsel ab, sofern
    /// er eindeutig ist; sonst bleibt die Kasse gesperrt.
    fn check_pair(&self) -> Result<(), String> {
        let journal = pair_token(&self.journal, "main")?;
        let ledger = pair_token(&self.journal, "ledger")?;
        if journal.is_none() || journal != ledger {
            return Err(PAIR.into());
        }
        self.verify_confirmed()?;
        self.settle_generation()
    }

    fn generation(&self) -> Result<(i64, Option<i64>, i64), String> {
        let (known, pending): (i64, Option<i64>) = self
            .journal
            .query_row(
                "SELECT known, pending FROM main.register_generation WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(sql_error)?
            .ok_or(PAIR)?;
        let ledger: i64 = self
            .journal
            .query_row(
                "SELECT generation FROM ledger.ledger_generation WHERE slot=1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(sql_error)?
            .ok_or(PAIR)?;
        Ok((known, pending, ledger))
    }

    /// Schritte 2 und 3 des Generationswechsels. Eine Vormerkung wird nur
    /// abgeschlossen, wenn die Verkaufsdatei genau auf dem bekannten oder dem
    /// vorgemerkten Stand ist. Eine ältere oder neuere Datei wird gesperrt.
    fn settle_generation(&self) -> Result<(), String> {
        let (known, pending, ledger) = self.generation()?;
        match pending {
            None if ledger == known => Ok(()),
            Some(next) if next == known + 1 && (ledger == known || ledger == next) => {
                if ledger == known {
                    // Die Änderung der Verkaufsdatei ist nicht erfolgt (oder es
                    // gab keine); nur den Zähler nachziehen.
                    let updated = self
                        .journal
                        .execute(
                            "UPDATE ledger.ledger_generation SET generation=?1 WHERE slot=1 AND generation=?2",
                            rusqlite::params![next, known],
                        )
                        .map_err(sql_error)?;
                    if updated != 1 {
                        return Err(UNKNOWN.into());
                    }
                    boundary("generation-verkaufsdatei");
                }
                let updated = self
                    .journal
                    .execute(
                        "UPDATE main.register_generation SET known=?1, pending=NULL \
                         WHERE slot=1 AND known=?2 AND pending=?1",
                        rusqlite::params![next, known],
                    )
                    .map_err(sql_error)?;
                if updated != 1 {
                    return Err(UNKNOWN.into());
                }
                boundary("generation-abgeschlossen");
                Ok(())
            }
            _ => Err(PAIR.into()),
        }
    }

    /// Die zuletzt bestätigte Buchung muss mit Buchungs-ID und Verkaufsnummer
    /// in der Verkaufsdatei vorhanden sein.
    fn verify_confirmed(&self) -> Result<(), String> {
        let confirmed: Option<(String, i64)> = self
            .journal
            .query_row(
                "SELECT request_id, sale_id FROM main.confirmed_sale WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(sql_error)?;
        if let Some((request_id, sale_id)) = confirmed {
            let present: bool = self
                .journal
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM ledger.sales WHERE id=?1 AND request_id=?2 AND is_reversal=0)",
                    rusqlite::params![sale_id, request_id],
                    |r| r.get(0),
                )
                .map_err(sql_error)?;
            if !present {
                return Err(PAIR.into());
            }
        }
        Ok(())
    }

    /// Verankert eine bestätigte Buchung dauerhaft und liest sie zur Prüfung zurück.
    fn anchor(&self, result: &SaleResult) -> Result<(), String> {
        let tx = self.journal.unchecked_transaction().map_err(sql_error)?;
        tx.execute(
            "INSERT OR REPLACE INTO checkout_anchor(slot,request_id,sale_id) VALUES(1,?1,?2)",
            rusqlite::params![result.request_id, result.sale_id],
        )
        .map_err(sql_error)?;
        tx.execute(
            "INSERT OR REPLACE INTO confirmed_sale(slot,request_id,sale_id) VALUES(1,?1,?2)",
            rusqlite::params![result.request_id, result.sale_id],
        )
        .map_err(sql_error)?;
        tx.commit().map_err(sql_error)?;
        boundary("verankert");
        let stored: (String, Option<i64>, String, i64) = self
            .journal
            .query_row(
                "SELECT a.request_id, a.sale_id, c.request_id, c.sale_id \
                 FROM checkout_anchor a, confirmed_sale c WHERE a.slot=1 AND c.slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(sql_error)?;
        if stored
            != (
                result.request_id.clone(),
                Some(result.sale_id),
                result.request_id.clone(),
                result.sale_id,
            )
        {
            return Err(UNKNOWN.into());
        }
        self.verify_confirmed()
    }

    /// Trägt beim Wiederanlauf eine fehlende Verankerung eines bereits
    /// gespeicherten Verkaufs nach. Eine neuere bestätigte Buchung als der
    /// Journalvorgang deutet auf ein veraltetes Journal und sperrt.
    fn anchor_recovered(&self, request_id: &str, result: &SaleResult) -> Result<(), String> {
        if result.request_id != request_id {
            return Err(UNKNOWN.into());
        }
        let confirmed: Option<(String, i64)> = self
            .journal
            .query_row(
                "SELECT request_id, sale_id FROM confirmed_sale WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(sql_error)?;
        let anchored: Option<(String, Option<i64>)> = self
            .journal
            .query_row(
                "SELECT request_id, sale_id FROM checkout_anchor WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(sql_error)?;
        let expected = (result.request_id.clone(), result.sale_id);
        if let Some((_, sale_id)) = &confirmed {
            if *sale_id > result.sale_id {
                return Err(PAIR.into());
            }
        }
        if confirmed.as_ref() == Some(&expected)
            && anchored == Some((expected.0.clone(), Some(expected.1)))
        {
            return Ok(());
        }
        self.anchor(result)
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
            .map_err(sql_error)?;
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
            .map_err(sql_error)?;
        if let Some((json, card_confirmed)) = reserved {
            let request = crate::store::parse_reservation_request(&json).map_err(|_| UNKNOWN)?;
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
            self.check_reservation(&request, card_confirmed)?;
            return Ok(Some(Checkout {
                request,
                reserved: true,
                card_confirmed,
                result: None,
                reversed_by_sale_id: None,
                migrated: false,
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
            .map_err(sql_error)?;
        let Some(json) = json else { return Ok(None) };
        let request = parse_journal_request(&json).map_err(|_| UNKNOWN)?;
        // Eine noch offene Phase-2-Anfrage wird mit den migrierten
        // Steuersätzen abgeglichen. Eine bereits gebuchte bleibt unverändert.
        let migrated = if open_phase_two(&self.journal, &json, &request.request_id)? {
            migrated_rates(&request)
        } else {
            None
        };
        let (request, migrated) = match migrated {
            Some(copy) => (copy, true),
            None => (request, false),
        };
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
            migrated,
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

    /// Schritt 1 des Generationswechsels innerhalb einer Journaltransaktion.
    fn rotate(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
        let updated = tx
            .execute(
                "UPDATE main.register_generation SET pending=known+1 WHERE slot=1 AND pending IS NULL",
                [],
            )
            .map_err(sql_error)?;
        if updated != 1 {
            return Err(UNKNOWN.into());
        }
        Ok(())
    }

    /// Führt eine Änderung der Verkaufsdatei mit vollständigem
    /// Generationswechsel aus.
    fn ledger_change<T>(
        &self,
        action: impl FnOnce(&Store) -> Result<T, String>,
    ) -> Result<T, String> {
        if self
            .journal
            .query_row("PRAGMA ledger.user_version", [], |row| row.get::<_, i64>(0))
            .map_err(sql_error)?
            != SCHEMA_VERSION
        {
            return Err(NEWER_SCHEMA.into());
        }
        let tx = self.journal.unchecked_transaction().map_err(sql_error)?;
        Self::rotate(&tx)?;
        tx.commit().map_err(sql_error)?;
        boundary("aenderung-vorgemerkt");
        let outcome = action(&self.store);
        boundary("aenderung-gespeichert");
        let settled = self.settle_generation();
        let value = outcome?;
        settled?;
        Ok(value)
    }

    fn backup(&self, target: &Path) -> Result<i64, String> {
        self.check_pair()?;
        private_directory(target).map_err(|_| UNAVAILABLE)?;
        let ledger = target.join("demo.sqlite3");
        let journal = target.join("checkout.sqlite3");
        for path in [&ledger, &journal] {
            if path.try_exists().map_err(|_| UNAVAILABLE)? {
                return Err("Das Sicherungsziel enthält bereits Kassendaten.".into());
            }
        }
        for (schema, path) in [("ledger", &ledger), ("main", &journal)] {
            self.journal
                .execute(
                    &format!("VACUUM {schema} INTO ?1"),
                    [path.to_str().ok_or(UNAVAILABLE)?],
                )
                .map_err(sql_error)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(path, fs::Permissions::from_mode(0o600))
                    .map_err(|_| UNAVAILABLE)?;
            }
        }
        verify_backup(target)
    }

    fn reserve(
        &self,
        request: SaleRequest,
        previous_id: Option<&str>,
        mode: Option<CardMode>,
    ) -> Result<String, String> {
        if (mode.is_some() && !has_card(&request)) || request.payments.iter().any(|p| p.confirmed) {
            return Err(UNKNOWN.into());
        }
        match self.current()? {
            Some(c)
                if c.reserved
                    && c.request == request
                    && terminal::matches_mode(&self.journal, &request.request_id, mode)? =>
            {
                return Ok(request.request_id)
            }
            Some(c) if c.result.is_some() && previous_id == Some(c.request.request_id.as_str()) => {
            }
            None if previous_id.is_none() => {}
            _ => return Err(UNKNOWN.into()),
        }
        if self.store.status(&planned(&request))?.is_some() {
            return Err(UNKNOWN.into());
        }
        self.store.allow_payment()?;
        // Neue Zahlungen nur in offener Schicht; bestehende bleiben abschließbar.
        if !self.store.has_open_shift().map_err(storage_error)? {
            return Err(NO_OPEN_SHIFT.into());
        }
        let json = serde_json::to_string(&request).map_err(|_| UNKNOWN)?;
        let tx = self.journal.unchecked_transaction().map_err(sql_error)?;
        let inserted=tx.execute("INSERT INTO main.reservation(slot,request) SELECT 1,?1 WHERE NOT EXISTS(SELECT 1 FROM released WHERE request_id=?2)",rusqlite::params![json,request.request_id]).map_err(sql_error)?;
        if inserted != 1 {
            return Err(UNKNOWN.into());
        }
        terminal::reserve(&tx, &request, mode)?;
        // Die zuletzt bestätigte Buchung bleibt in confirmed_sale erhalten.
        tx.execute(
            "INSERT OR REPLACE INTO checkout_anchor(slot,request_id) VALUES(1,?1)",
            [&request.request_id],
        )
        .map_err(sql_error)?;
        Self::rotate(&tx)?;
        tx.commit().map_err(sql_error)?;
        boundary("reserviert");
        self.settle_generation()?;
        Ok(request.request_id)
    }

    fn confirm_card(&self, id: &str) -> Result<(), String> {
        self.guard_terminal(id, false)?;
        let c = self.current()?.ok_or(UNKNOWN)?;
        if !c.reserved || c.request.request_id != id || !has_card(&c.request) {
            return Err(UNKNOWN.into());
        }
        if c.card_confirmed {
            // Wiederholte Bestätigung derselben Zahlung: kein neuer Stand.
            return Ok(());
        }
        let tx = self.journal.unchecked_transaction().map_err(sql_error)?;
        tx.execute(
            "UPDATE main.reservation SET card_confirmed=1 WHERE slot=1",
            [],
        )
        .map_err(sql_error)?;
        Self::rotate(&tx)?;
        tx.commit().map_err(sql_error)?;
        boundary("karte-bestaetigt");
        self.settle_generation()
    }

    fn release(&self, id: &str) -> Result<Option<String>, String> {
        self.guard_terminal(id, true)?;
        let c = self.current()?.ok_or(UNKNOWN)?;
        if !c.reserved || c.request.request_id != id {
            return Err(UNKNOWN.into());
        }
        let previous = self.last_checkout()?.and_then(|c| c.result);
        let tx = self.journal.unchecked_transaction().map_err(sql_error)?;
        tx.execute("INSERT INTO released SELECT ?1,request,card_confirmed,datetime('now') FROM reservation WHERE slot=1",[id]).map_err(sql_error)?;
        tx.execute("DELETE FROM reservation WHERE slot=1", [])
            .map_err(sql_error)?;
        tx.execute("DELETE FROM checkout_anchor", [])
            .map_err(sql_error)?;
        if let Some(sale) = &previous {
            tx.execute(
                "INSERT INTO checkout_anchor(slot,request_id,sale_id) VALUES(1,?1,?2)",
                rusqlite::params![sale.request_id, sale.sale_id],
            )
            .map_err(sql_error)?;
        }
        Self::rotate(&tx)?;
        tx.commit().map_err(sql_error)?;
        boundary("freigegeben");
        self.settle_generation()?;
        Ok(previous.map(|r| r.request_id))
    }

    /// Schreibt den Vorgang ins Journal und merkt im selben Schritt den
    /// Generationswechsel für die anschließende Buchung vor.
    fn prepare(&self, request: &SaleRequest) -> Result<(), String> {
        let current = self.current()?.ok_or(UNKNOWN)?;
        if !current.reserved {
            if current.request != *request {
                return Err(UNKNOWN.into());
            }
            let tx = self.journal.unchecked_transaction().map_err(sql_error)?;
            if current.migrated {
                // Das Journal muss genau die gebuchte Anfrage enthalten.
                let json = serde_json::to_string(request).map_err(|_| UNKNOWN)?;
                let updated = tx
                    .execute("UPDATE main.checkout SET request=?1 WHERE slot=1", [json])
                    .map_err(sql_error)?;
                if updated != 1 {
                    return Err(UNKNOWN.into());
                }
            }
            Self::rotate(&tx)?;
            return tx.commit().map_err(sql_error);
        }
        if planned(&current.request) != *request || (has_card(request) && !current.card_confirmed) {
            return Err(UNKNOWN.into());
        }
        let json = serde_json::to_string(request).map_err(|_| UNKNOWN)?;
        // Nur das Journal schreiben. Bei gesperrtem Verkaufsbestand kann
        // die bestätigte Zahlung danach mit derselben ID fortgesetzt werden.
        let tx = self.journal.unchecked_transaction().map_err(sql_error)?;
        tx.execute(
            "INSERT OR REPLACE INTO main.checkout(slot,request) VALUES(1,?1)",
            [json],
        )
        .map_err(sql_error)?;
        tx.execute("DELETE FROM main.reservation", [])
            .map_err(sql_error)?;
        Self::rotate(&tx)?;
        tx.commit().map_err(sql_error)
    }
}

/// Übernimmt ein Journal des Stands 09362b6 (wechselnde Paarkennung mit
/// `register_pending`) in den Generationszähler. Die bisher zuletzt
/// bestätigte Buchung wird dabei bestimmt und muss in der Verkaufsdatei
/// vorhanden sein; eine ältere Verkaufsdatei bleibt so gesperrt.
fn upgrade_generation(journal: &Connection) -> Result<(), String> {
    let present: bool = journal
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM main.register_generation WHERE slot=1)",
            [],
            |r| r.get(0),
        )
        .map_err(|_| PAIR)?;
    if present {
        return Ok(());
    }
    // Nur ein frisch migrierter Bestand darf ein Journal ohne Zähler übernehmen.
    let generation: i64 = journal
        .query_row(
            "SELECT generation FROM ledger.ledger_generation WHERE slot=1",
            [],
            |r| r.get(0),
        )
        .map_err(|_| PAIR)?;
    if generation != 0 {
        return Err(PAIR.into());
    }
    let (Some(journal_token), Some(ledger_token)) =
        (pair_token(journal, "main")?, pair_token(journal, "ledger")?)
    else {
        return Err(PAIR.into());
    };
    let pending: Option<String> = if table_exists(journal, "register_pending")? {
        journal
            .query_row(
                "SELECT token FROM main.register_pending WHERE slot=1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| PAIR)?
    } else {
        None
    };
    if ledger_token != journal_token && Some(&ledger_token) != pending.as_ref() {
        return Err(PAIR.into());
    }
    let anchored: Option<(String, i64)> = journal
        .query_row(
            "SELECT request_id, sale_id FROM main.checkout_anchor WHERE slot=1 AND sale_id IS NOT NULL",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| PAIR)?;
    let confirmed = match anchored {
        Some(anchored) => Some(anchored),
        None => {
            // Eine Reservierung setzt eine bestätigte vorherige Buchung des
            // Journalvorgangs voraus, deren Anker der alte Stand überschrieb.
            let reserved: bool = journal
                .query_row("SELECT EXISTS(SELECT 1 FROM main.reservation)", [], |r| {
                    r.get(0)
                })
                .map_err(|_| PAIR)?;
            let checkout: Option<String> = journal
                .query_row("SELECT request FROM main.checkout WHERE slot=1", [], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(|_| PAIR)?;
            match (reserved, checkout) {
                (true, Some(json)) => {
                    let request = parse_journal_request(&json).map_err(|_| UNKNOWN)?;
                    let sale_id: i64 = journal
                        .query_row(
                            "SELECT id FROM ledger.sales WHERE request_id=?1 AND is_reversal=0",
                            [&request.request_id],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(|_| PAIR)?
                        .ok_or(PAIR)?;
                    Some((request.request_id, sale_id))
                }
                _ => None,
            }
        }
    };
    let tx = journal.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
    tx.execute(
        "UPDATE main.register_pair SET token=?1 WHERE slot=1",
        [&ledger_token],
    )
    .map_err(|_| UNAVAILABLE)?;
    tx.execute_batch("DROP TABLE IF EXISTS main.register_pending;")
        .map_err(|_| UNAVAILABLE)?;
    tx.execute(
        "INSERT INTO main.register_generation(slot,known,pending) \
         SELECT 1, generation, NULL FROM ledger.ledger_generation WHERE slot=1",
        [],
    )
    .map_err(|_| UNAVAILABLE)?;
    if let Some((request_id, sale_id)) = confirmed {
        tx.execute(
            "INSERT OR REPLACE INTO main.confirmed_sale(slot,request_id,sale_id) VALUES(1,?1,?2)",
            rusqlite::params![request_id, sale_id],
        )
        .map_err(|_| UNAVAILABLE)?;
    }
    tx.commit().map_err(|_| UNAVAILABLE.into())
}

/// Gibt an, ob das Journal bereits Kassendaten enthält.
fn has_journal_data(journal: &Connection) -> Result<bool, String> {
    for table in [
        "checkout",
        "reservation",
        "released",
        "checkout_anchor",
        "confirmed_sale",
    ] {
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
    Ok(false)
}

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

    #[path = "fiscal_test.rs"]
    mod fiscal_test;
    #[path = "pair_test.rs"]
    mod pair_test;
    #[path = "phase_two_test.rs"]
    mod phase_two_test;
    #[path = "recovery_test.rs"]
    mod recovery_test;
    mod terminal_test;
    fn bosna(id: &str) -> SaleRequest {
        let product = catalog::product("bosna").unwrap();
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

    /// Öffnet bei Bedarf eine Schicht (Voraussetzung für neue Zahlungen).
    fn ensure_shift(register: &Register, path: &Path) {
        if let Ok(None) = register.get_shift(path) {
            register
                .open_shift(
                    path,
                    OpenShiftRequest {
                        cash_counts: Default::default(),
                        employee_id: None,
                        request_id: "test-schicht".into(),
                        opening_cents: 0,
                    },
                )
                .unwrap();
        }
    }

    fn reserve_cash(register: &Register, path: &Path, id: &str, previous: Option<String>) {
        ensure_shift(register, path);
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
            foreign: None,
            method: PaymentMethod::Card,
            amount_cents: first.total_cents,
            tendered_cents: first.total_cents,
            tip_cents: 0,
            confirmed: true,
        }];
        assert!(register
            .with_session(&dir.0, Access::Read, |session| session
                .store
                .status(&tampered))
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
                    employee_id: None,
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
        ensure_shift(&register, &dir.0);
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

    /// (known, pending) aus dem Journal und generation der Verkaufsdatei.
    fn generations(dir: &Path) -> (i64, Option<i64>, i64) {
        let journal = Connection::open(dir.join("checkout.sqlite3")).unwrap();
        let ledger = Connection::open(dir.join("demo.sqlite3")).unwrap();
        let (known, pending) = journal
            .query_row("SELECT known, pending FROM register_generation", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        let generation = ledger
            .query_row("SELECT generation FROM ledger_generation", [], |r| r.get(0))
            .unwrap();
        (known, pending, generation)
    }

    fn sql(path: &Path, statement: &str) {
        Connection::open(path)
            .unwrap()
            .execute_batch(statement)
            .unwrap();
    }

    fn count(path: &Path, query: &str) -> i64 {
        Connection::open(path)
            .unwrap()
            .query_row(query, [], |r| r.get(0))
            .unwrap()
    }

    /// Ersetzt Verkaufsdatei und Journal durch die angegebenen Kopien.
    fn restore(dir: &Path, ledger: &Path, journal: &Path) {
        for name in [
            "demo.sqlite3",
            "demo.sqlite3-wal",
            "demo.sqlite3-shm",
            "checkout.sqlite3",
            "checkout.sqlite3-journal",
        ] {
            let _ = fs::remove_file(dir.join(name));
        }
        fs::copy(ledger, dir.join("demo.sqlite3")).unwrap();
        fs::copy(journal, dir.join("checkout.sqlite3")).unwrap();
    }

    fn card_request(id: &str) -> SaleRequest {
        let mut req = bosna(id);
        req.payments[0].method = PaymentMethod::Card;
        req.payments[0].confirmed = false;
        req
    }

    /// Phase-1-Bestand ohne Paarkennung: ein Verkauf und ein Journal.
    fn legacy_phase_one(dir: &Path, journal_request_id: &str) {
        fs::create_dir_all(dir).unwrap();
        sql(
            &dir.join("demo.sqlite3"),
            &(include_str!("../migrations/0001_init.sql").to_string()
                + "INSERT INTO sales (request_id, created_at, is_demo_bar_sale, total_cents) \
                   VALUES ('old-req', '2026-01-01T00:00:00.000Z', 1, 490); \
                   INSERT INTO sale_lines \
                   (sale_id, line_index, product_id, name, unit_price_cents, quantity, line_total_cents) \
                   VALUES (1, 0, 'bosna', 'Bosna', 490, 1, 490);"),
        );
        let journal = Connection::open(dir.join("checkout.sqlite3")).unwrap();
        journal
            .execute_batch(
                "CREATE TABLE checkout (slot INTEGER PRIMARY KEY CHECK(slot=1), request TEXT NOT NULL);",
            )
            .unwrap();
        journal
            .execute(
                "INSERT INTO checkout(slot, request) VALUES(1, ?1)",
                [format!(
                    r#"{{"requestId":"{journal_request_id}","lines":[{{"productId":"bosna","name":"Bosna","unitPriceCents":490,"quantity":1}}]}}"#
                )],
            )
            .unwrap();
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
        let journal = dir.0.join("checkout.sqlite3");
        let ledger = dir.0.join("demo.sqlite3");
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        drop(register);
        let (start, pending, generation) = generations(&dir.0);
        assert_eq!((pending, generation), (None, start));

        // Absturz nach Schritt 1 (Journal), vor der Verkaufsdatei.
        sql(
            &journal,
            "UPDATE register_generation SET pending = known + 1",
        );
        Register::default().recover(&dir.0).unwrap();
        assert_eq!(generations(&dir.0), (start + 1, None, start + 1));

        // Absturz nach Schritt 2 (Verkaufsdatei), vor dem Abschluss im Journal.
        sql(
            &journal,
            "UPDATE register_generation SET pending = known + 1",
        );
        sql(
            &ledger,
            "UPDATE ledger_generation SET generation = generation + 1",
        );
        Register::default().recover(&dir.0).unwrap();
        assert_eq!(generations(&dir.0), (start + 2, None, start + 2));

        // Ältere Verkaufsdatei: auch eine Vormerkung legitimiert sie nicht.
        sql(
            &ledger,
            "UPDATE ledger_generation SET generation = generation - 1",
        );
        sql(
            &journal,
            "UPDATE register_generation SET pending = known + 1",
        );
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        sql(&journal, "UPDATE register_generation SET pending = NULL");
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        // Neuere Verkaufsdatei (älteres Journal) ebenso.
        sql(
            &ledger,
            "UPDATE ledger_generation SET generation = generation + 2",
        );
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        assert_eq!(generations(&dir.0), (start + 2, None, start + 3));

        // Regulärer Wechsel hinterlässt keine Vormerkung.
        sql(
            &ledger,
            "UPDATE ledger_generation SET generation = generation - 1",
        );
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        // Schichtbeginn und Reservierung sind je ein vollständiger Wechsel.
        ensure_shift(&register, &dir.0);
        reserve_cash(&register, &dir.0, "x", None);
        assert_eq!(generations(&dir.0), (start + 4, None, start + 4));
    }

    /// Befunde f-mxu9y01ckayz und f-mxuq19mnv6n9: Abbruch direkt nach dem
    /// Journal-Commit der nächsten Reservierung, danach ältere Verkaufsdatei.
    #[test]
    fn abort_after_journal_commit_never_accepts_older_ledger() {
        let dir = Directory::new();
        let ledger = dir.0.join("demo.sqlite3");
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        reserve_cash(&register, &dir.0, "eins", None);
        // Sicherung der Verkaufsdatei unmittelbar vor Verkauf 1.
        register.backup(&dir.0, &dir.0.join("vorher")).unwrap();
        let first = register.save(bosna("eins"), None).unwrap();
        assert_eq!((first.sale_id, first.total_cents), (1, 490));

        // Nächste Reservierung bei gesperrter Verkaufsdatei: Journal-Commit
        // gelingt, die Fortschreibung der Verkaufsdatei nicht.
        let lock = Connection::open(&ledger).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        let mut second = card_request("zwei");
        second.lines[0].quantity = 2;
        second.payments[0].amount_cents = 980;
        second.payments[0].tendered_cents = 980;
        assert!(register
            .reserve(&dir.0, second.clone(), Some("eins".into()))
            .is_err());
        drop(lock);
        drop(register);
        let (known, pending, generation) = generations(&dir.0);
        assert_eq!((pending, generation), (Some(known + 1), known));
        let current = dir.0.join("aktuell.sqlite3");
        fs::copy(&ledger, &current).unwrap();

        // Neues Journal mit älterer Verkaufsdatei: gesperrt, nichts verändert.
        let journal = dir.0.join("checkout.sqlite3");
        let journal_copy = dir.0.join("journal.sqlite3");
        fs::copy(&journal, &journal_copy).unwrap();
        restore(&dir.0, &dir.0.join("vorher/demo.sqlite3"), &journal_copy);
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        assert_eq!(count(&ledger, "SELECT COUNT(*) FROM sales"), 0);
        assert_eq!(generations(&dir.0), (known, Some(known + 1), known - 1));

        // Mit der richtigen Verkaufsdatei wird der Wechsel abgeschlossen;
        // Verkauf 1 bleibt erhalten und die nächste Nummer ist 2.
        restore(&dir.0, &current, &journal_copy);
        let register = Register::default();
        let open = register.recover(&dir.0).unwrap().unwrap();
        assert!(open.reserved && open.request == second);
        assert_eq!(generations(&dir.0), (known + 1, None, known + 1));
        register.confirm_card(&dir.0, "zwei").unwrap();
        let next = register.save(planned(&second), None).unwrap();
        assert_eq!((next.sale_id, next.total_cents), (2, 980));
        let sales = register.list_sales(&dir.0, None).unwrap().sales;
        assert_eq!(
            sales
                .iter()
                .map(|s| (s.sale_id, s.request_id.as_str(), s.total_cents))
                .collect::<Vec<_>>(),
            vec![(2, "zwei", 980), (1, "eins", 490)]
        );
    }

    /// Befund f-mxu9y01c65hw: Jede Änderungsart bindet Sicherungsstände.
    #[test]
    fn every_change_kind_binds_ledger_and_journal_backups() {
        type Change = fn(&Register, &Path);
        let kinds: Vec<(&str, Change, Change)> = vec![
            (
                "sortiment",
                |_, _| {},
                |r, d| {
                    let mut catalog = r.get_catalog(d).unwrap();
                    catalog
                        .products
                        .iter_mut()
                        .find(|p| p.product_id == "bosna")
                        .unwrap()
                        .archived = true;
                    r.save_catalog(d, catalog).unwrap();
                },
            ),
            (
                "parken",
                |_, _| {},
                |r, d| {
                    r.park_order(
                        d,
                        ParkedOrder {
                            id: "otto".into(),
                            name: "Otto".into(),
                            lines: bosna("p").lines,
                            note: String::new(),
                            discount_cents: 0,
                        },
                    )
                    .unwrap();
                },
            ),
            (
                "verwerfen",
                |r, d| {
                    r.park_order(
                        d,
                        ParkedOrder {
                            id: "otto".into(),
                            name: "Otto".into(),
                            lines: bosna("p").lines,
                            note: String::new(),
                            discount_cents: 0,
                        },
                    )
                    .unwrap();
                },
                |r, d| r.discard(d, "otto").unwrap(),
            ),
            (
                "reservieren",
                |r, d| ensure_shift(r, d),
                |r, d| reserve_cash(r, d, "neu", None),
            ),
            ("schichtbeginn", |_, _| {}, |r, d| ensure_shift(r, d)),
            (
                "einlage",
                |r, d| {
                    ensure_shift(r, d);
                    r.prepare_movement(d, movement("einlage", true, 5000))
                        .unwrap();
                },
                |r, d| {
                    r.cash_movement(d, movement("einlage", true, 5000)).unwrap();
                },
            ),
            (
                "entnahme",
                |r, d| {
                    ensure_shift(r, d);
                    r.prepare_movement(d, movement("einlage", true, 5000))
                        .unwrap();
                    r.cash_movement(d, movement("einlage", true, 5000)).unwrap();
                    r.acknowledge_movement(d, "einlage", true).unwrap();
                    r.prepare_movement(d, movement("entnahme", false, 1000))
                        .unwrap();
                },
                |r, d| {
                    r.cash_movement(d, movement("entnahme", false, 1000))
                        .unwrap();
                },
            ),
            (
                "belegkopf",
                |_, _| {},
                |r, d| {
                    r.save_business(
                        d,
                        crate::store::ReceiptBusiness {
                            name: "Stand Nord".into(),
                            address: "Markt 1, 1010 Wien".into(),
                            register_id: "NORD-01".into(),
                        },
                    )
                    .unwrap();
                },
            ),
            (
                "schichtabschluss",
                |r, d| ensure_shift(r, d),
                |r, d| {
                    r.close_shift(
                        d,
                        CloseShiftRequest {
                            foreign_counts: Default::default(),
                            cash_counts: Default::default(),
                            employee_id: None,
                            request_id: "abschluss".into(),
                            shift_id: 1,
                            counted_cents: 0,
                            note: String::new(),
                        },
                    )
                    .unwrap();
                },
            ),
            (
                "kartenbestaetigung",
                |r, d| {
                    ensure_shift(r, d);
                    r.reserve(d, card_request("karte"), None).unwrap();
                },
                |r, d| r.confirm_card(d, "karte").unwrap(),
            ),
            (
                "freigabe",
                |r, d| reserve_cash(r, d, "frei", None),
                |r, d| {
                    r.release(d, "frei").unwrap();
                },
            ),
            (
                "verkauf",
                |r, d| reserve_cash(r, d, "verkauf", None),
                |r, _| {
                    r.save(bosna("verkauf"), None).unwrap();
                },
            ),
            (
                "storno",
                |r, d| {
                    reserve_cash(r, d, "s", None);
                    r.save(bosna("s"), None).unwrap();
                },
                |r, d| {
                    r.reverse_sale(
                        d,
                        ReverseSaleRequest {
                            employee_id: None,
                            request_id: "s-rev".into(),
                            sale_id: 1,
                            reason: "Retour".into(),
                        },
                    )
                    .unwrap();
                },
            ),
            (
                "erstattung",
                |r, d| {
                    ensure_shift(r, d);
                    r.reserve(d, card_request("k"), None).unwrap();
                    r.confirm_card(d, "k").unwrap();
                    r.save(planned(&card_request("k")), None).unwrap();
                    r.reverse_sale(
                        d,
                        ReverseSaleRequest {
                            employee_id: None,
                            request_id: "k-rev".into(),
                            sale_id: 1,
                            reason: "Retour".into(),
                        },
                    )
                    .unwrap();
                },
                |r, d| r.refund(d, 2).unwrap(),
            ),
        ];
        let base = Directory::new();
        for (name, setup, change) in kinds {
            let dir = base.0.join(name);
            let register = Register::default();
            register.recover(&dir).unwrap();
            setup(&register, &dir);
            let old = dir.join("alt");
            let new = dir.join("neu");
            let before = register.backup(&dir, &old).unwrap();
            change(&register, &dir);
            let after = register.backup(&dir, &new).unwrap();
            assert_eq!(after, before + 1, "{name}");
            assert!(register.backup(&dir, &new).is_err(), "{name}");
            drop(register);
            // Ein gemeinsam zurückgespieltes, in sich konsistentes älteres
            // Paar widerspricht dem Kontrollstand außerhalb des Paars.
            for (ledger, journal, expected) in [
                (&old, &new, Err(PAIR)),
                (&new, &old, Err(PAIR)),
                (&old, &old, Err(control::STALE)),
                (&new, &new, Ok(())),
            ] {
                restore(
                    &dir,
                    &ledger.join("demo.sqlite3"),
                    &journal.join("checkout.sqlite3"),
                );
                let outcome = Register::default().recover(&dir);
                assert_eq!(
                    outcome.as_ref().map(|_| ()).map_err(String::as_str),
                    expected,
                    "{name}: {outcome:?}"
                );
            }
            assert_eq!(verify_backup(&new).unwrap(), after);
            // Gemischte Sicherung wird bereits bei der Prüfung abgelehnt.
            fs::copy(old.join("demo.sqlite3"), new.join("demo.sqlite3")).unwrap();
            assert!(verify_backup(&new).is_err(), "{name}");
        }
    }

    /// Befund f-mxu9y01c0v6u: Fehlgeschlagene Verankerung wird beim
    /// Wiederanlauf vor der Erfolgsanzeige nachgeholt und geprüft.
    #[test]
    fn missing_anchor_is_written_before_recovery_reports_success() {
        let dir = Directory::new();
        let journal = dir.0.join("checkout.sqlite3");
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        reserve_cash(&register, &dir.0, "anker", None);
        register.backup(&dir.0, &dir.0.join("vorher")).unwrap();
        sql(
            &journal,
            "CREATE TRIGGER no_anchor BEFORE INSERT ON checkout_anchor WHEN NEW.sale_id IS NOT NULL \
             BEGIN SELECT RAISE(ABORT, 'simulierter Schreibfehler'); END;",
        );
        assert_eq!(register.save(bosna("anker"), None).unwrap_err(), UNKNOWN);
        drop(register);
        assert_eq!(
            count(&dir.0.join("demo.sqlite3"), "SELECT COUNT(*) FROM sales"),
            1
        );
        assert_eq!(
            count(
                &journal,
                "SELECT COUNT(*) FROM checkout_anchor WHERE sale_id IS NOT NULL"
            ),
            0
        );
        assert_eq!(count(&journal, "SELECT COUNT(*) FROM confirmed_sale"), 0);

        // Solange die Verankerung scheitert, meldet der Wiederanlauf keinen Erfolg.
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), UNKNOWN);

        sql(&journal, "DROP TRIGGER no_anchor;");
        let register = Register::default();
        let open = register.recover(&dir.0).unwrap().unwrap();
        assert_eq!(open.result.as_ref().unwrap().sale_id, 1);
        assert_eq!(count(&journal, "SELECT sale_id FROM checkout_anchor"), 1);
        assert_eq!(
            count(
                &journal,
                "SELECT COUNT(*) FROM confirmed_sale WHERE request_id='anker' AND sale_id=1"
            ),
            1
        );
        drop(register);

        // Ältere Verkaufsdatei: der verankerte Verkauf erscheint nicht wieder offen.
        let journal_copy = dir.0.join("journal.sqlite3");
        fs::copy(&journal, &journal_copy).unwrap();
        restore(&dir.0, &dir.0.join("vorher/demo.sqlite3"), &journal_copy);
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
        // Selbst mit angepasstem Zähler fehlt die bestätigte Buchung.
        let (known, _, _) = generations(&dir.0);
        sql(
            &dir.0.join("demo.sqlite3"),
            &format!("UPDATE ledger_generation SET generation = {known}"),
        );
        assert_eq!(Register::default().recover(&dir.0).unwrap_err(), PAIR);
    }

    #[test]
    fn automatic_backup_restores_sales_and_parked_orders() {
        let dir = Directory::new();
        let reg = Register::default();
        reg.recover(&dir.0).unwrap();
        reserve_cash(&reg, &dir.0, "bar", None);
        let sale = reg.save(bosna("bar"), None).unwrap();
        let order = ParkedOrder {
            id: "p".into(),
            name: "Otto".into(),
            lines: bosna("ot").lines,
            note: "Abholung".into(),
            discount_cents: 55,
        };
        reg.park_order(&dir.0, order.clone()).unwrap();
        let mut catalog = reg.get_catalog(&dir.0).unwrap();
        catalog
            .products
            .iter_mut()
            .find(|p| p.product_id == "bosna")
            .unwrap()
            .unit_price_cents = 590;
        let saved = reg.save_catalog(&dir.0, catalog).unwrap();
        assert!(!crate::backup::maintain(&reg, &dir.0).unwrap().failed);
        let set = fs::read_dir(dir.0.join("sicherungen"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(set.join("geprueft").is_file());
        let copy = dir.0.join("wiederhergestellt");
        fs::create_dir(&copy).unwrap();
        for name in ["demo.sqlite3", "checkout.sqlite3"] {
            fs::copy(set.join(name), copy.join(name)).unwrap();
        }
        let restored = Register::default();
        assert_eq!(restored.recover(&copy).unwrap().unwrap().result, Some(sale));
        assert_eq!(restored.list_parked_orders(&copy).unwrap(), vec![order]);
        assert_eq!(
            restored.list_sales(&copy, None).unwrap(),
            reg.list_sales(&dir.0, None).unwrap()
        );
        assert_eq!(restored.get_catalog(&copy).unwrap(), saved);

        // Die einzige alte Position durch eine aktuelle ersetzen und bezahlen.
        let mut parked = restored.get_parked_order(&copy, "p").unwrap().unwrap();
        let mut replacement = bosna("ersatz");
        replacement.lines[0].unit_price_cents = 590;
        parked.lines.clone_from(&replacement.lines);
        restored.park_order(&copy, parked.clone()).unwrap();
        replacement.note = parked.note.clone();
        replacement.discount_cents = parked.discount_cents;
        replacement.parked_order_id = Some(parked.id.clone());
        replacement.payments[0].amount_cents = 535;
        replacement.payments[0].tendered_cents = 535;
        replacement.payments[0].confirmed = false;
        restored
            .reserve(&copy, replacement.clone(), Some("bar".into()))
            .unwrap();
        let paid = restored
            .save(planned(&replacement), Some("bar".into()))
            .unwrap();
        assert_eq!((paid.sale_id, paid.total_cents), (2, 535));
        assert!(restored.list_parked_orders(&copy).unwrap().is_empty());
        assert!(restored.park_order(&copy, parked).is_err());
    }

    #[test]
    fn newer_schema_is_reported_without_writing() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        drop(register);
        let ledger = dir.0.join("demo.sqlite3");
        sql(
            &ledger,
            &format!("PRAGMA user_version = {};", SCHEMA_VERSION + 1),
        );
        let before = fs::read(&ledger).unwrap();
        assert_eq!(
            Register::default().recover(&dir.0).unwrap_err(),
            NEWER_SCHEMA
        );
        assert_eq!(fs::read(&ledger).unwrap(), before);
    }

    /// Befund f-mxu9y01ctm7q: beide einseitigen Teilstände einer
    /// unterbrochenen Altübernahme werden fortgesetzt.
    #[test]
    fn interrupted_legacy_pairing_resumes_from_either_side() {
        let base = Directory::new();
        for side in ["checkout.sqlite3", "demo.sqlite3"] {
            let dir = base.0.join(side.replace('.', "-"));
            legacy_phase_one(&dir, "old-req");
            sql(
                &dir.join(side),
                "CREATE TABLE register_pair(slot INTEGER PRIMARY KEY CHECK(slot=1), token TEXT NOT NULL); \
                 INSERT INTO register_pair VALUES(1, 'teilstand');",
            );
            let register = Register::default();
            let open = register.recover(&dir).unwrap().unwrap();
            assert_eq!(open.result.as_ref().unwrap().sale_id, 1, "{side}");
            for file in ["checkout.sqlite3", "demo.sqlite3"] {
                assert_eq!(
                    Connection::open(dir.join(file))
                        .unwrap()
                        .query_row("SELECT token FROM register_pair", [], |r| r
                            .get::<_, String>(0))
                        .unwrap(),
                    "teilstand"
                );
            }
            assert_eq!(
                count(
                    &dir.join("checkout.sqlite3"),
                    "SELECT sale_id FROM confirmed_sale"
                ),
                1
            );
            reserve_cash(&register, &dir, "danach", Some("old-req".into()));
            assert_eq!(register.save(bosna("danach"), None).unwrap().sale_id, 2);
            drop(register);
            assert!(Register::default().recover(&dir).is_ok());
        }
    }

    /// Befund f-mxu9y01c1gml: ein fremdes oder unvollständiges Altjournal
    /// wird nicht übernommen und erzeugt keinen weiteren Verkauf.
    #[test]
    fn foreign_or_ambiguous_legacy_journal_is_blocked() {
        let base = Directory::new();
        let dir = base.0.join("fremd");
        legacy_phase_one(&dir, "fremd-req");
        let register = Register::default();
        assert_eq!(register.recover(&dir).unwrap_err(), LEGACY);
        assert!(register.save(bosna("fremd-req"), None).is_err());
        assert!(register.reserve(&dir, card_request("x"), None).is_err());
        drop(register);
        assert_eq!(
            count(&dir.join("demo.sqlite3"), "SELECT COUNT(*) FROM sales"),
            1
        );
        assert!(!dir.join("register.initialized").exists());
        assert_eq!(Register::default().recover(&dir).unwrap_err(), LEGACY);

        // Ohne Journalvorgang ist der Altbestand ebenfalls uneindeutig.
        let dir = base.0.join("leer");
        legacy_phase_one(&dir, "old-req");
        sql(&dir.join("checkout.sqlite3"), "DELETE FROM checkout;");
        assert_eq!(Register::default().recover(&dir).unwrap_err(), LEGACY);

        // Journal eines älteren Verkaufs als des neuesten: uneindeutig.
        let dir = base.0.join("aelter");
        legacy_phase_one(&dir, "old-req");
        sql(
            &dir.join("demo.sqlite3"),
            "INSERT INTO sales (request_id, created_at, is_demo_bar_sale, total_cents) \
             VALUES ('later', '2026-01-02T00:00:00.000Z', 1, 490); \
             INSERT INTO sale_lines \
             (sale_id, line_index, product_id, name, unit_price_cents, quantity, line_total_cents) \
             VALUES (2, 0, 'bosna', 'Bosna', 490, 1, 490);",
        );
        assert_eq!(Register::default().recover(&dir).unwrap_err(), LEGACY);
        assert_eq!(
            count(&dir.join("demo.sqlite3"), "SELECT COUNT(*) FROM sales"),
            2
        );
    }

    /// Übernahme eines Journals im Format 09362b6 (wechselnde Kennung):
    /// die zuletzt bestätigte Buchung wird bestimmt und eine ältere
    /// Verkaufsdatei bleibt trotz Vormerkung gesperrt.
    #[test]
    fn previous_rotation_format_is_upgraded_without_accepting_older_ledger() {
        let base = Directory::new();
        for older in [false, true] {
            let dir = base.0.join(if older { "alt" } else { "passend" });
            let register = Register::default();
            register.recover(&dir).unwrap();
            reserve_cash(&register, &dir, "eins", None);
            register.backup(&dir, &dir.join("vorher")).unwrap();
            register.save(bosna("eins"), None).unwrap();
            reserve_cash(&register, &dir, "zwei", Some("eins".into()));
            drop(register);
            // Installation aus der Zeit vor dem Kontrollstand: leere Marke.
            fs::remove_file(dir.join(control::FILE)).unwrap();
            fs::write(dir.join(control::MARKER), b"").unwrap();
            if older {
                let journal_copy = dir.join("journal.sqlite3");
                fs::copy(dir.join("checkout.sqlite3"), &journal_copy).unwrap();
                restore(&dir, &dir.join("vorher/demo.sqlite3"), &journal_copy);
            }
            sql(
                &dir.join("checkout.sqlite3"),
                "DROP TABLE confirmed_sale; DROP TABLE register_generation; \
                 CREATE TABLE register_pending(slot INTEGER PRIMARY KEY CHECK(slot=1), token TEXT NOT NULL); \
                 INSERT INTO register_pending VALUES(1, 'vorgemerkt');",
            );
            sql(
                &dir.join("demo.sqlite3"),
                "DROP TABLE ledger_generation; PRAGMA user_version = 5;",
            );
            let outcome = Register::default().recover(&dir);
            if older {
                assert_eq!(outcome.unwrap_err(), PAIR);
                assert_eq!(
                    count(&dir.join("demo.sqlite3"), "SELECT COUNT(*) FROM sales"),
                    0
                );
            } else {
                let open = outcome.unwrap().unwrap();
                assert!(open.reserved && open.request.request_id == "zwei");
                assert_eq!(
                    count(
                        &dir.join("checkout.sqlite3"),
                        "SELECT COUNT(*) FROM confirmed_sale WHERE request_id='eins' AND sale_id=1"
                    ),
                    1
                );
            }
        }
    }

    /// Eine vor der Schichtführung reservierte Zahlung bleibt nach der
    /// Migration abschließbar; neue Zahlungen brauchen eine offene Schicht,
    /// und eine offene Zahlung verhindert den Schichtabschluss.
    #[test]
    fn operator_survives_reserved_sale_but_login_expires() {
        let dir = Directory::new();
        let d = &dir.0;
        let r = Register::default();
        r.recover(d).unwrap();
        let employee = |id: &str, role: &str, pin: &str| {
            serde_json::from_value(serde_json::json!({"requestId":id,"id":id,"name":"Monika","active":true,"role":role,"pin":pin})).unwrap()
        };
        assert!(r
            .save_employee(d, employee("1", "mitarbeiter", ""))
            .is_err());
        assert!(r.save_employee(d, employee("1", "leitung", "12")).is_err());
        r.save_employee(d, employee("1", "leitung", "1234"))
            .unwrap();
        r.save_employee(d, employee("1", "leitung", "1234"))
            .unwrap();
        let open = OpenShiftRequest {
            cash_counts: Default::default(),
            employee_id: Some("1".into()),
            request_id: "open".into(),
            opening_cents: 0,
        };
        assert!(r.open_shift(d, open.clone()).is_err());
        r.verify_employee_pin(d, "1", "1234").unwrap();
        assert_eq!(
            r.open_shift(d, open).unwrap().opened_by_name.as_deref(),
            Some("Monika")
        );
        r.save_employee(d, employee("2", "mitarbeiter", ""))
            .unwrap();
        r.verify_employee_pin(d, "2", "").unwrap();
        assert!(r.save_settings(d, "forbidden", Default::default()).is_err());
        let mut req = bosna("staff-sale");
        req.payments[0].confirmed = false;
        assert!(r.reserve(d, req.clone(), None).is_err());
        req.employee_id = Some("2".into());
        r.reserve(d, req.clone(), None).unwrap();
        drop(r);
        let r = Register::default();
        let pending = r.recover(d).unwrap().unwrap();
        assert_eq!(pending.request, req);
        let sale = r.save(planned(&pending.request), None).unwrap();
        let receipt = r.get_receipt(d, sale.sale_id).unwrap();
        assert_eq!(receipt.employee_id, req.employee_id);
        assert_eq!(receipt.employee_name.as_deref(), Some("Monika"));
        let mut changed = planned(&req);
        changed.employee_id = Some("1".into());
        assert!(r.save(changed, None).is_err());
        r.recover(d).unwrap();
        for _ in 0..5 {
            assert!(r.verify_employee_pin(d, "1", "1235").is_err());
        }
        assert!(r
            .verify_employee_pin(d, "1", "1234")
            .unwrap_err()
            .contains("30 Sekunden"));
    }

    #[test]
    fn version_ten_backup_and_reservation_survive_upgrade() {
        let d = Directory::new();
        let r = Register::default();
        r.recover(&d.0).unwrap();
        reserve_cash(&r, &d.0, "legacy-ten", None);
        drop(r);
        let db = d.0.join("demo.sqlite3");
        sql(&db, include_str!("store/v10_fixture.sql"));
        let original = fs::read(&db).unwrap();
        verify_backup(&d.0).unwrap();
        assert_eq!(original, fs::read(&db).unwrap());
        let r = Register::default();
        let pending = r.recover(&d.0).unwrap().unwrap();
        assert_eq!(pending.request.request_id, "legacy-ten");
        let sale = r.save(planned(&pending.request), None).unwrap();
        assert_eq!(r.get_receipt(&d.0, sale.sale_id).unwrap().employee_id, None);
    }

    #[test]
    fn open_payment_survives_migration_and_shift_rules_apply() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        reserve_cash(&register, &dir.0, "offen", None);
        drop(register);
        // Stand vor Phase 4 mit offener Reservierung.
        sql(
            &dir.0.join("demo.sqlite3"),
            "DROP TABLE journal_entries; DROP TABLE cash_movements; DROP TABLE shifts; \
             ALTER TABLE sales DROP COLUMN employee_id; ALTER TABLE sales DROP COLUMN employee_name; \
             DROP TABLE employee_requests; DROP TABLE employees; \
             PRAGMA user_version = 6;",
        );
        let register = Register::default();
        let open = register.recover(&dir.0).unwrap().unwrap();
        assert!(open.reserved && open.request.request_id == "offen");
        assert_eq!(register.get_shift(&dir.0).unwrap(), None);
        let sale = register.save(bosna("offen"), None).unwrap();
        assert_eq!(
            count(
                &dir.0.join("demo.sqlite3"),
                "SELECT COUNT(*) FROM journal_entries WHERE kind='sale' AND shift_id IS NULL"
            ),
            1
        );
        let mut next = bosna("neu");
        next.payments[0].confirmed = false;
        assert_eq!(
            register
                .reserve(&dir.0, next.clone(), Some("offen".into()))
                .unwrap_err(),
            NO_OPEN_SHIFT
        );
        assert_eq!(
            register
                .reverse_sale(
                    &dir.0,
                    ReverseSaleRequest {
                        employee_id: None,
                        request_id: "r".into(),
                        sale_id: sale.sale_id,
                        reason: "Retour".into(),
                    },
                )
                .unwrap_err(),
            NO_OPEN_SHIFT
        );

        let shift = register
            .open_shift(
                &dir.0,
                OpenShiftRequest {
                    cash_counts: Default::default(),
                    employee_id: None,
                    request_id: "s1".into(),
                    opening_cents: 1000,
                },
            )
            .unwrap();
        register
            .reserve(&dir.0, next, Some("offen".into()))
            .unwrap();
        let closing = CloseShiftRequest {
            foreign_counts: Default::default(),
            cash_counts: Default::default(),
            employee_id: None,
            request_id: "s1-ende".into(),
            shift_id: shift.shift_id,
            counted_cents: 1000,
            note: String::new(),
        };
        assert_eq!(
            register.close_shift(&dir.0, closing.clone()).unwrap_err(),
            OPEN_PAYMENT
        );
        register.release(&dir.0, "neu").unwrap();
        let closed = register.close_shift(&dir.0, closing.clone()).unwrap();
        assert_eq!(closed.difference_cents, Some(0));
        // Wiederholung nach Neustart liefert denselben Abschluss.
        drop(register);
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        assert_eq!(register.close_shift(&dir.0, closing).unwrap(), closed);
        assert_eq!(
            register.list_shifts(&dir.0, None).unwrap().shifts,
            vec![closed]
        );
        let receipt = register.get_receipt(&dir.0, sale.sale_id).unwrap();
        assert_eq!(receipt.request_id, "offen");
        let found = register
            .search_sales(
                &dir.0,
                SalesQuery {
                    number: Some(sale.sale_id.to_string()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(found.sales.len(), 1);
        let report = register
            .daily_report(
                &dir.0,
                "2000-01-01T00:00:00.000Z",
                "2999-01-01T00:00:00.000Z",
            )
            .unwrap();
        assert_eq!(report.sales.gross_cents, sale.total_cents);
    }

    #[test]
    fn foreign_sale_with_reserved_id_is_not_taken_as_confirmation() {
        let dir = Directory::new();
        let register = Register::default();
        register.recover(&dir.0).unwrap();
        let mut req = bosna("fremd");
        req.payments[0].method = PaymentMethod::Card;
        req.payments[0].confirmed = false;
        ensure_shift(&register, &dir.0);
        register.reserve(&dir.0, req.clone(), None).unwrap();
        // Eine außerhalb des Zahlungsablaufs entstandene Buchung mit derselben ID.
        Store::open(&dir.0.join("demo.sqlite3"))
            .unwrap()
            .save_demo_sale(planned(&req))
            .unwrap();
        // Die fremde Schreibung erhöht den Zähler ohne Journalvormerkung.
        assert_eq!(register.recover(&dir.0).unwrap_err(), PAIR);
        assert!(register.save(planned(&req), None).is_err());
        assert!(register.confirm_card(&dir.0, "fremd").is_err());
        // Auch mit nachgestelltem Zähler wird sie nicht als Bestätigung übernommen.
        sql(
            &dir.0.join("demo.sqlite3"),
            "UPDATE ledger_generation SET generation = generation - 1",
        );
        assert_eq!(register.recover(&dir.0).unwrap_err(), UNKNOWN);
        assert!(register.save(planned(&req), None).is_err());
    }
    /// Dauerhafte Schichtvorgänge mit fester Buchungs-ID: Name, Vorbereitung
    /// und wiederholbarer Vorgang.
    type ShiftOp = (
        &'static str,
        fn(&Register, &Path),
        fn(&Register, &Path) -> Result<(), String>,
    );

    fn shift_ops() -> Vec<ShiftOp> {
        fn opened(r: &Register, d: &Path) {
            r.open_shift(
                d,
                OpenShiftRequest {
                    cash_counts: Default::default(),
                    employee_id: None,
                    request_id: "auf".into(),
                    opening_cents: 1_000,
                },
            )
            .unwrap();
        }
        vec![
            (
                "eroeffnung",
                |_, _| {},
                |r, d| {
                    r.open_shift(
                        d,
                        OpenShiftRequest {
                            cash_counts: Default::default(),
                            employee_id: None,
                            request_id: "auf".into(),
                            opening_cents: 1_000,
                        },
                    )
                    .map(drop)
                },
            ),
            (
                "einlage",
                |r, d| {
                    opened(r, d);
                    r.prepare_movement(d, movement("ein", true, 500)).unwrap();
                },
                |r, d| r.cash_movement(d, movement("ein", true, 500)).map(drop),
            ),
            (
                "entnahme",
                |r, d| {
                    opened(r, d);
                    r.prepare_movement(d, movement("aus", false, 300)).unwrap();
                },
                |r, d| r.cash_movement(d, movement("aus", false, 300)).map(drop),
            ),
            ("abschluss", opened, |r, d| {
                r.close_shift(
                    d,
                    CloseShiftRequest {
                        foreign_counts: Default::default(),
                        cash_counts: Default::default(),
                        employee_id: None,
                        request_id: "zu".into(),
                        shift_id: 1,
                        counted_cents: 990,
                        note: "Zählung".into(),
                    },
                )
                .map(drop)
            }),
            (
                "belegkopf",
                |_, _| {},
                |r, d| {
                    r.save_business(
                        d,
                        crate::store::ReceiptBusiness {
                            name: "Stand Nord".into(),
                            address: "Markt 1, 1010 Wien".into(),
                            register_id: "NORD-01".into(),
                        },
                    )
                },
            ),
        ]
    }

    /// Alle Schicht-, Bewegungs-, Journal- und Belegkopfzeilen als Text.
    fn ledger_state(dir: &Path) -> String {
        let conn = Connection::open(dir.join("demo.sqlite3")).unwrap();
        [
            "SELECT group_concat(id||'|'||open_request_id||'|'||opened_at||'|'||opening_cents||'|'||\
             ifnull(close_request_id,'-')||'|'||ifnull(closed_at,'-')||'|'||ifnull(counted_cents,'-')||'|'||\
             ifnull(expected_cents,'-')||'|'||close_note, ';') FROM shifts",
            "SELECT group_concat(id||'|'||request_id||'|'||shift_id||'|'||kind||'|'||amount_cents||'|'||created_at, ';') \
             FROM cash_movements",
            "SELECT group_concat(id||'|'||kind||'|'||ifnull(shift_id,'-')||'|'||ifnull(movement_id,'-')||'|'||\
             amount_cents||'|'||cash_cents||'|'||created_at, ';') FROM journal_entries",
            "SELECT group_concat(first_sale_id||'|'||name||'|'||address||'|'||register_id, ';') FROM receipt_profiles",
        ]
        .map(|q| {
            conn.query_row(q, [], |r| r.get::<_, Option<String>>(0))
                .unwrap()
                .unwrap_or_default()
        })
        .join("\n")
    }

    /// Befund f-mxuvlds1qp63: Schreibfehler vor dem Ledger-Commit und Abbruch
    /// nach dem Commit vor dem Journalabgleich hinterlassen für Eröffnung,
    /// Einlage, Entnahme, Abschluss und Belegkopf entweder nichts oder alles.
    /// Nach dem Neustart ist die Generation abgeglichen, die Sicherung
    /// geprüft, und die Wiederholung mit gleicher ID bucht genau einmal.
    #[test]
    fn shift_operations_fail_atomically_and_retry_idempotently() {
        let base = Directory::new();
        for (name, setup, op) in shift_ops() {
            for committed in [false, true] {
                let dir = base.0.join(format!("{name}-{committed}"));
                let (ledger, journal) = (dir.join("demo.sqlite3"), dir.join("checkout.sqlite3"));
                let register = Register::default();
                register.recover(&dir).unwrap();
                setup(&register, &dir);
                let before = ledger_state(&dir);
                let (known, pending, generation) = generations(&dir);
                assert_eq!((pending, generation), (None, known), "{name}");
                if committed {
                    // Ledger-Commit gelingt, der Journalabgleich nicht.
                    sql(
                        &journal,
                        "CREATE TRIGGER fault BEFORE UPDATE ON register_generation WHEN NEW.pending IS NULL \
                         BEGIN SELECT RAISE(ABORT, 'simulierter Abbruch'); END;",
                    );
                } else {
                    // Letzte Anweisung vor dem Ledger-Commit scheitert.
                    sql(
                        &ledger,
                        "CREATE TRIGGER fault BEFORE UPDATE ON ledger_generation \
                         BEGIN SELECT RAISE(ABORT, 'simulierter Schreibfehler'); END;",
                    );
                }
                assert!(op(&register, &dir).is_err(), "{name}/{committed}");
                drop(register);
                let interrupted = ledger_state(&dir);
                if committed {
                    assert_ne!(interrupted, before, "{name}");
                    assert_eq!(generations(&dir), (known, Some(known + 1), known + 1));
                    sql(&journal, "DROP TRIGGER fault;");
                } else {
                    assert_eq!(interrupted, before, "{name}");
                    assert_eq!(generations(&dir), (known, Some(known + 1), known));
                    sql(&ledger, "DROP TRIGGER fault;");
                }

                // Neustart: Generationswechsel abgeschlossen, Bestand prüfbar.
                let register = Register::default();
                register.recover(&dir).unwrap();
                assert_eq!(generations(&dir), (known + 1, None, known + 1), "{name}");
                assert_eq!(ledger_state(&dir), interrupted, "{name}");
                register.backup(&dir, &dir.join("probe")).unwrap();
                op(&register, &dir).unwrap();
                let done = ledger_state(&dir);
                assert_ne!(done, before, "{name}");
                if committed {
                    assert_eq!(done, interrupted, "{name}");
                    assert_eq!(generations(&dir), (known + 1, None, known + 1));
                }
                let settled = generations(&dir);
                op(&register, &dir).unwrap();
                drop(register);
                let register = Register::default();
                register.recover(&dir).unwrap();
                op(&register, &dir).unwrap();
                assert_eq!(generations(&dir), settled, "{name}");
                assert_eq!(ledger_state(&dir), done, "{name}");
                register.backup(&dir, &dir.join("danach")).unwrap();
            }
        }
    }

    /// Befund f-mxuvlds1qp63: Dateigrößenlimit (wie ein voller Datenträger)
    /// in einem eigenen Prozess, da das Limit prozessweit gilt.
    #[cfg(target_os = "linux")]
    #[test]
    fn shift_operations_survive_file_size_limit() {
        const NAME: &str = "checkout::tests::shift_operations_survive_file_size_limit";
        if let (Ok(dir), Ok(name)) = (
            std::env::var("IMBUSS_FSIZE_DIR"),
            std::env::var("IMBUSS_FSIZE_OP"),
        ) {
            let (_, _, op) = shift_ops().into_iter().find(|o| o.0 == name).unwrap();
            let dir = PathBuf::from(dir);
            let register = Register::default();
            register.recover(&dir).unwrap();
            // SAFETY: Nur in diesem Kindprozess; Schreibfehler statt Signal.
            unsafe {
                libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
                let mut limit = std::mem::zeroed::<libc::rlimit>();
                assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut limit), 0);
                limit.rlim_cur = 1;
                assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &limit), 0);
            }
            let outcome = op(&register, &dir);
            println!(
                "IMBUSS-ERGEBNIS {}",
                if outcome.is_err() {
                    "fehler"
                } else {
                    "gebucht"
                }
            );
            return;
        }
        let base = Directory::new();
        for (name, setup, op) in shift_ops() {
            let dir = base.0.join(name);
            {
                let register = Register::default();
                register.recover(&dir).unwrap();
                setup(&register, &dir);
            }
            let before = ledger_state(&dir);
            let (known, _, _) = generations(&dir);
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([NAME, "--exact", "--nocapture", "--test-threads=1"])
                .env("IMBUSS_FSIZE_DIR", &dir)
                .env("IMBUSS_FSIZE_OP", name)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{name}: {stdout}");
            assert!(
                stdout.contains("IMBUSS-ERGEBNIS fehler"),
                "{name}: {stdout}"
            );
            assert_eq!(ledger_state(&dir), before, "{name}");
            let register = Register::default();
            register.recover(&dir).unwrap();
            let (now, pending, generation) = generations(&dir);
            assert!(
                pending.is_none() && now == generation && now >= known,
                "{name}"
            );
            assert_eq!(ledger_state(&dir), before, "{name}");
            op(&register, &dir).unwrap();
            let done = ledger_state(&dir);
            assert_ne!(done, before, "{name}");
            let settled = generations(&dir);
            op(&register, &dir).unwrap();
            assert_eq!(
                (generations(&dir), ledger_state(&dir)),
                (settled, done),
                "{name}"
            );
            register.backup(&dir, &dir.join("probe")).unwrap();
        }
    }

    /// Ein Tag mit Eröffnung, Einlage, Entnahme, Bar- und Kartenverkauf,
    /// Bar- und Kartenstorno, bestätigter Kartenerstattung, Abschluss mit
    /// Differenz und einer neuen offenen Schicht mit offener Erstattung.
    fn phase_four_day(register: &Register, dir: &Path) {
        register.recover(dir).unwrap();
        let shift = register
            .open_shift(
                dir,
                OpenShiftRequest {
                    cash_counts: Default::default(),
                    employee_id: None,
                    request_id: "auf".into(),
                    opening_cents: 10_000,
                },
            )
            .unwrap();
        for (id, kind, amount) in [
            ("ein", crate::store::CashMovementKind::Deposit, 2_000),
            ("aus", crate::store::CashMovementKind::Withdrawal, 500),
        ] {
            let req = CashMovementRequest {
                employee_id: None,
                shift_id: shift.shift_id,
                request_id: id.into(),
                kind,
                amount_cents: amount,
                reason: "Wechselgeld".into(),
            };
            register.prepare_movement(dir, req.clone()).unwrap();
            register.cash_movement(dir, req).unwrap();
            register.acknowledge_movement(dir, id, true).unwrap();
        }
        reserve_cash(register, dir, "bar", None);
        register.save(bosna("bar"), None).unwrap();
        let mut previous = Some("bar".to_string());
        for id in ["karte", "karte2"] {
            register
                .reserve(dir, card_request(id), previous.clone())
                .unwrap();
            register.confirm_card(dir, id).unwrap();
            register.save(planned(&card_request(id)), None).unwrap();
            previous = Some(id.into());
        }
        for (id, sale_id) in [("bar-storno", 1), ("karte-storno", 2)] {
            register
                .reverse_sale(
                    dir,
                    ReverseSaleRequest {
                        employee_id: None,
                        request_id: id.into(),
                        sale_id,
                        reason: "Retour".into(),
                    },
                )
                .unwrap();
        }
        register.refund(dir, 5).unwrap();
        let expected = register.get_shift(dir).unwrap().unwrap().expected_cents;
        assert_eq!(expected, 10_000 + 2_000 - 500);
        register
            .close_shift(
                dir,
                CloseShiftRequest {
                    foreign_counts: Default::default(),
                    cash_counts: Default::default(),
                    employee_id: None,
                    request_id: "zu".into(),
                    shift_id: shift.shift_id,
                    counted_cents: expected - 20,
                    note: "Fehlbetrag".into(),
                },
            )
            .unwrap();
        register
            .open_shift(
                dir,
                OpenShiftRequest {
                    cash_counts: Default::default(),
                    employee_id: None,
                    request_id: "auf2".into(),
                    opening_cents: expected - 20,
                },
            )
            .unwrap();
        register
            .reverse_sale(
                dir,
                ReverseSaleRequest {
                    employee_id: None,
                    request_id: "karte2-storno".into(),
                    sale_id: 3,
                    reason: "Retour".into(),
                },
            )
            .unwrap();
    }

    /// Alles, was die Kasse nach einer Wiederherstellung anzeigt.
    fn register_view(register: &Register, dir: &Path) -> String {
        let mut view = vec![
            format!("{:?}", register.get_shift(dir).unwrap()),
            format!("{:?}", register.list_shifts(dir, None).unwrap()),
            format!("{:?}", register.business(dir).unwrap()),
            format!("{:?}", register.list_sales(dir, None).unwrap()),
        ];
        for sale_id in 1..=6 {
            view.push(format!("{:?}", register.get_receipt(dir, sale_id).unwrap()));
        }
        for day in register.booking_days(dir).unwrap() {
            let (from, to) = crate::store::vienna_day_bounds(&day).unwrap();
            view.push(format!(
                "{:?}",
                register.daily_report(dir, &from, &to).unwrap()
            ));
            let query = SalesQuery {
                date: Some(day),
                ..SalesQuery::default()
            };
            view.push(format!("{:?}", register.search_sales(dir, query).unwrap()));
        }
        view.join("\n")
    }

    /// Befund f-mxuvlds11axe: Die geprüfte Sicherung enthält Schichten,
    /// Bewegungen, Belege, Stornos, Erstattungen und Berichte unverändert.
    /// Ein widersprüchlicher Bestand erhält nie das Kennzeichen „geprueft“.
    #[test]
    fn verified_backup_restores_shifts_movements_receipts_and_reports() {
        let dir = Directory::new();
        let live = dir.0.join("live");
        let register = Register::default();
        phase_four_day(&register, &live);
        let shift = register.get_shift(&live).unwrap().unwrap();
        assert_eq!(
            (shift.open_card_refund_count, shift.open_card_refund_cents),
            (1, 490)
        );
        let closed = register.list_shifts(&live, None).unwrap().shifts;
        assert_eq!(closed[0].difference_cents, Some(-20));
        assert_eq!(closed[0].open_card_refund_count, 0);
        let expected = register_view(&register, &live);
        let status = crate::backup::maintain(&register, &live).unwrap();
        assert!(!status.failed && !status.overdue && !status.cleanup_failed);
        let set = fs::read_dir(live.join("sicherungen"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.join("geprueft").is_file())
            .unwrap();
        let restored_dir = dir.0.join("wiederhergestellt");
        fs::create_dir(&restored_dir).unwrap();
        for name in ["demo.sqlite3", "checkout.sqlite3"] {
            fs::copy(set.join(name), restored_dir.join(name)).unwrap();
        }
        let restored = Register::default();
        restored.recover(&restored_dir).unwrap();
        assert_eq!(register_view(&restored, &restored_dir), expected);
        drop(restored);

        // Jeder einzelne Widerspruch lässt die Prüfung der Kopie scheitern.
        let unlock =
            "DROP TRIGGER journal_entries_no_update; DROP TRIGGER cash_movements_no_update; \
                      DROP TRIGGER shifts_closed_immutable;";
        let corruptions = [
            "UPDATE journal_entries SET amount_cents = amount_cents + 1 WHERE kind = 'shift_open' AND shift_id = 1",
            "UPDATE journal_entries SET created_at = '2001-01-01T00:00:00.000Z' WHERE kind = 'shift_close'",
            "UPDATE journal_entries SET created_at = '2001-01-01T00:00:00.000Z' WHERE kind = 'card_refund'",
            "UPDATE journal_entries SET amount_cents = amount_cents + 1 WHERE kind = 'card_refund'",
            "UPDATE journal_entries SET cash_cents = 0 WHERE kind = 'sale' AND cash_cents > 0",
            "UPDATE journal_entries SET created_at = '2001-01-01T00:00:00.000Z' WHERE kind = 'sale'",
            "UPDATE journal_entries SET shift_id = 2 WHERE kind = 'deposit'",
            "UPDATE journal_entries SET shift_id = 2 WHERE kind = 'reversal' AND sale_id = 4",
            "UPDATE cash_movements SET created_at = '2001-01-01T00:00:00.000Z' WHERE kind = 'withdrawal'",
            "UPDATE cash_movements SET amount_cents = amount_cents + 1 WHERE kind = 'deposit'",
            "UPDATE shifts SET expected_cents = expected_cents + 5, difference_cents = difference_cents - 5 WHERE id = 1",
            "UPDATE shifts SET opened_at = '2001-01-01T00:00:00.000Z' WHERE id = 1",
            "UPDATE payments SET refund_confirmed_at = '2001-01-01T00:00:00.000Z' WHERE refund_status = 'confirmed'",
        ];
        for (i, corruption) in corruptions.iter().enumerate() {
            let copy = dir.0.join(format!("kaputt-{i}"));
            fs::create_dir(&copy).unwrap();
            for name in ["demo.sqlite3", "checkout.sqlite3"] {
                fs::copy(set.join(name), copy.join(name)).unwrap();
            }
            assert!(verify_backup(&copy).is_ok(), "{corruption}");
            sql(
                &copy.join("demo.sqlite3"),
                &format!("{unlock} {corruption};"),
            );
            assert!(verify_backup(&copy).is_err(), "{corruption}");
        }

        // Ein widersprüchlicher Live-Bestand wird nicht als geprüft veröffentlicht.
        let broken = dir.0.join("defekt");
        let register = Register::default();
        phase_four_day(&register, &broken);
        sql(
            &broken.join("demo.sqlite3"),
            &format!("{unlock} {};", corruptions[1]),
        );
        let status = crate::backup::maintain(&register, &broken).unwrap();
        assert!(status.failed && !status.cleanup_failed);
        assert_eq!(fs::read_dir(broken.join("sicherungen")).unwrap().count(), 0);
    }

    fn movement(id: &str, deposit: bool, amount_cents: i64) -> CashMovementRequest {
        use crate::store::CashMovementKind;
        CashMovementRequest {
            employee_id: None,
            shift_id: 1,
            request_id: id.into(),
            kind: if deposit {
                CashMovementKind::Deposit
            } else {
                CashMovementKind::Withdrawal
            },
            amount_cents,
            reason: "Wechselgeld".into(),
        }
    }

    #[test]
    fn movement_intent_survives_restart_until_confirmed() {
        let dir = Directory::new();
        let d = &dir.0;
        let r = Register::default();
        r.recover(d).unwrap();
        ensure_shift(&r, d);
        let req = movement("ein", true, 500);
        r.prepare_movement(d, req.clone()).unwrap();
        drop(r);
        let r = Register::default();
        r.recover(d).unwrap();
        assert_eq!(r.pending_movement(d).unwrap().as_ref(), Some(&req));
        r.cash_movement(d, req.clone()).unwrap();
        drop(r);
        let r = Register::default();
        r.recover(d).unwrap();
        assert_eq!(r.pending_movement(d).unwrap().as_ref(), Some(&req));
        assert!(r
            .prepare_movement(d, movement("ein-neu", true, 500))
            .is_err());
        assert!(r.acknowledge_movement(d, "ein", false).is_err());
        assert!(r
            .close_shift(
                d,
                CloseShiftRequest {
                    foreign_counts: Default::default(),
                    cash_counts: Default::default(),
                    employee_id: None,
                    shift_id: 1,
                    request_id: "ende".into(),
                    counted_cents: 500,
                    note: String::new()
                }
            )
            .is_err());
        assert_eq!(r.cash_movement(d, req).unwrap().expected_cents, 500);
        r.acknowledge_movement(d, "ein", true).unwrap();
        assert_eq!(r.pending_movement(d).unwrap(), None);
        let canceled = movement("abbruch", true, 100);
        r.prepare_movement(d, canceled.clone()).unwrap();
        r.acknowledge_movement(d, "abbruch", false).unwrap();
        assert!(r.cash_movement(d, canceled).is_err());
        assert_eq!(r.get_shift(d).unwrap().unwrap().movements.len(), 1);
    }

    #[test]
    fn round_up_survives_recovery_and_verified_backup() {
        let dir = Directory::new();
        let r = Register::default();
        r.recover(&dir.0).unwrap();
        ensure_shift(&r, &dir.0);
        let mut req = bosna("runde");
        req.payments[0].tendered_cents = 500;
        req.payments[0].tip_cents = 10;
        req.payments[0].confirmed = false;
        r.reserve(&dir.0, req.clone(), None).unwrap();
        drop(r);
        let r = Register::default();
        let resumed = r.recover(&dir.0).unwrap().unwrap();
        assert_eq!(resumed.request, req);
        let sale = r.save(planned(&req), None).unwrap();
        assert_eq!((sale.total_cents, sale.change_cents), (490, 0));
        let target = dir.0.join("probe");
        r.backup(&dir.0, &target).unwrap();
        verify_backup(&target).unwrap();
        let restored = Register::default();
        restored.recover(&target).unwrap();
        assert_eq!(
            restored
                .get_receipt(&target, sale.sale_id)
                .unwrap()
                .payments[0]
                .tip_cents,
            10
        );
        assert_eq!(
            restored.get_shift(&target).unwrap().unwrap().expected_cents,
            500
        );
    }
}
