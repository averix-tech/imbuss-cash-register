//! Kontrollstand außerhalb des Datenbankpaars.
//!
//! `register.control` hält den zuletzt bestätigten Stand des Paars fest:
//! Paarkennung, Generation und den fiskalischen Kettenstand (Anzahl der
//! RKSV-Belege und QR-Inhalt des letzten Belegs). Die Datei wird nur über
//! eine vollständig geschriebene und synchronisierte Zwischendatei mit
//! anschließendem `rename` ersetzt; ein Abbruch hinterlässt immer entweder
//! den alten oder den neuen Stand.
//!
//! Beim Start muss das Paar den Kontrollstand fortsetzen:
//!
//! * gleiche Paarkennung (sonst fremde Kasse),
//! * Generation nicht kleiner (sonst wurden ältere Dateien gemeinsam
//!   zurückgespielt),
//! * der fiskalische Kettenstand des Kontrollstands ist unverändert im Paar
//!   enthalten (sonst abweichende Belegkette),
//! * bei gleicher Generation ist alles identisch.
//!
//! Ein Paar, das dem Kontrollstand höchstens voraus ist, ist legitim: Der
//! Kontrollstand wird stets erst nach der Änderung der Datenbanken
//! geschrieben, ein Abbruch dazwischen lässt ihn um einen Schritt zurück.
//!
//! Ohne Kontrollstand gilt:
//!
//! * Erststart ohne Daten oder Altbestand mit Einrichtungsmarke aus der Zeit
//!   vor dem Kontrollstand: Stand wird übernommen.
//! * Übertragener Bestand (keine Einrichtungsmarke) mit RKSV-Belegen: die
//!   Kasse bleibt bis zum Kontinuitätsnachweis gesperrt ([`Hold::Transfer`]).
//! * Einrichtungsmarke der aktuellen Form, aber kein oder ein unlesbarer
//!   Kontrollstand: gesperrt bis zum Nachweis ([`Hold::ControlLost`]).
use super::{boundary, pair_token, verify_backup, PAIR};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::Path,
};

pub(super) const FILE: &str = "register.control";
const TEMP: &str = "register.control.neu";
const DAMAGED: &str = "register.control.defekt";
pub(super) const MARKER: &str = "register.initialized";
const MARKER_TEMP: &str = "register.initialized.neu";
/// Inhalt der Einrichtungsmarke ab Einführung des Kontrollstands. Eine leere
/// Marke stammt aus der Zeit davor.
const MARKER_CURRENT: &str = "kontrollstand\n";

pub const STALE: &str = "Die Kassendaten sind älter als der zuletzt bestätigte Kassenstand dieses Geräts. Vermutlich wurden ältere Dateien oder eine ältere Sicherung zurückgespielt. Bitte den neuesten Stand wiederherstellen oder eine Sicherung in ein leeres Kassenverzeichnis einspielen. Es wurde nichts gebucht.";
pub const FOREIGN: &str = "Die Kassendaten gehören zu einer anderen Kasse als der Kontrollstand dieses Geräts. Eine Sicherung bitte in ein leeres Kassenverzeichnis wiederherstellen. Es wurde nichts gebucht.";
pub const DIVERGED: &str = "Die Kassendaten weichen vom bestätigten Kassenstand ab (abweichende RKSV-Belegkette). Bitte den zuletzt verwendeten Stand wiederherstellen. Es wurde nichts gebucht.";
pub const HOLD_TRANSFER: &str = "Übertragener Kassenstand. Bitte vor dem Weiterbuchen die Kontinuität bestätigen. Bei RKSV-Betrieb den QR-Code des letzten Originalbelegs erfassen.";
pub const HOLD_LOST: &str = "Der Kontrollstand fehlt oder ist unlesbar. Vor dem Weiterbuchen den neuesten Stand unabhängig prüfen und bei RKSV-Betrieb den QR-Code des letzten Originalbelegs erfassen.";
pub const TRIAL: &str =
    "Probeöffnung einer Wiederherstellung: Es kann nicht gebucht oder geändert werden.";
pub const CONTROL_FULL: &str = "Der Speicher ist voll: Der Kontrollstand der Kasse konnte nicht gespeichert werden. Bereits bestätigte Verkäufe bleiben gültig. Bitte Speicherplatz freigeben und den Buchungsstatus erneut prüfen, bevor weiter kassiert wird.";
pub const CONTROL_IO: &str = "Der Kontrollstand der Kasse konnte nicht gespeichert werden. Bereits bestätigte Verkäufe bleiben gültig. Bitte Speicher und Schreibrechte prüfen und den Buchungsstatus erneut prüfen, bevor weiter kassiert wird.";
pub const EVIDENCE_FISCAL: &str = "Dieser Kassenstand enthält RKSV-Belege. Als Nachweis bitte den QR-Code des zuletzt ausgegebenen Belegs erfassen.";
pub const EVIDENCE_NO_FISCAL: &str = "Dieser Kassenstand enthält keine RKSV-Belege. Bitte bestätigen, dass kein neuerer Kassenstand existiert.";
pub const EVIDENCE_NOT_LAST: &str = "Der erfasste Beleg ist in diesem Kassenstand enthalten, aber nicht der letzte. Bitte den QR-Code des zuletzt ausgegebenen Belegs erfassen.";
pub const EVIDENCE_UNKNOWN: &str = "Der erfasste Beleg ist in diesem Kassenstand nicht enthalten. Vermutlich ist die Sicherung älter als der letzte ausgegebene Beleg oder stammt von einer anderen Kasse. Bitte den neuesten Stand wiederherstellen. Es wurde nichts gebucht.";

/// Prüfbarer Stand des Datenbankpaars.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Fingerprint {
    pub pair: String,
    pub generation: i64,
    pub fiscal_count: u64,
    pub fiscal_qr: Option<String>,
}

/// Grund, warum eine geöffnete Kasse nicht produktiv buchen darf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Hold {
    /// Bestand ohne Einrichtungsmarke dieses Geräts mit RKSV-Belegen.
    Transfer,
    /// Kontrollstand fehlt oder ist unlesbar, obwohl die Kasse eingerichtet war.
    ControlLost,
}

impl Hold {
    pub fn message(self) -> &'static str {
        match self {
            Hold::Transfer => HOLD_TRANSFER,
            Hold::ControlLost => HOLD_LOST,
        }
    }
}

/// Nachweis zur Freigabe eines gesperrten Kassenstands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ContinuityEvidence {
    /// QR-Inhalt des zuletzt ausgegebenen RKSV-Belegs (Papierbeleg oder DEP).
    LastReceipt {
        #[serde(rename = "qrCode")]
        qr_code: String,
    },
    /// Bestätigung ohne RKSV-Belege, dass kein neuerer Stand existiert.
    NoFiscalHistory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Acceptance {
    at_unix: u64,
    evidence: String,
    fiscal_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ControlFile {
    version: u32,
    pub state: Fingerprint,
    pub hold: Option<Hold>,
    #[serde(default)]
    accepted: Option<Acceptance>,
}

impl ControlFile {
    pub fn new(state: Fingerprint, hold: Option<Hold>) -> Self {
        Self {
            version: 1,
            state,
            hold,
            accepted: None,
        }
    }
}

pub(super) enum Stored {
    Missing,
    Damaged,
    Present(ControlFile),
}

pub(super) fn read(dir: &Path) -> Result<Stored, String> {
    match fs::read(dir.join(FILE)) {
        Ok(raw) => Ok(match serde_json::from_slice::<ControlFile>(&raw) {
            Ok(c) if c.version == 1 => Stored::Present(c),
            _ => Stored::Damaged,
        }),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Stored::Missing),
        Err(_) => Err(super::UNAVAILABLE.into()),
    }
}

pub(super) fn exists(dir: &Path) -> Result<bool, String> {
    dir.join(FILE)
        .try_exists()
        .map_err(|_| super::UNAVAILABLE.into())
}

fn io_error(error: std::io::Error) -> String {
    if matches!(
        error.kind(),
        ErrorKind::StorageFull | ErrorKind::FileTooLarge | ErrorKind::QuotaExceeded
    ) {
        CONTROL_FULL.into()
    } else {
        CONTROL_IO.into()
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}
#[cfg(not(unix))]
fn sync_dir(_: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Ersetzt `name` atomar durch `content` (Zwischendatei, fsync, rename, fsync).
fn replace(dir: &Path, temp: &str, name: &str, content: &[u8]) -> Result<(), String> {
    let temp = dir.join(temp);
    let mut options = File::options();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp).map_err(io_error)?;
    file.write_all(content).map_err(io_error)?;
    file.sync_all().map_err(io_error)?;
    drop(file);
    boundary("kontrolle-zwischendatei");
    fs::rename(&temp, dir.join(name)).map_err(io_error)?;
    boundary("kontrolle-ersetzt");
    sync_dir(dir).map_err(io_error)
}

pub(super) fn write(dir: &Path, control: &ControlFile) -> Result<(), String> {
    let json = serde_json::to_vec(control).map_err(|_| CONTROL_IO)?;
    replace(dir, TEMP, FILE, &json)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Marker {
    Absent,
    /// Einrichtungsmarke aus der Zeit vor dem Kontrollstand.
    Legacy,
    Current,
}

pub(super) fn marker(dir: &Path) -> Result<Marker, String> {
    match fs::read(dir.join(MARKER)) {
        Ok(raw) if raw == MARKER_CURRENT.as_bytes() => Ok(Marker::Current),
        Ok(raw) if raw.is_empty() => Ok(Marker::Legacy),
        Ok(_) => Err(PAIR.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Marker::Absent),
        Err(_) => Err(super::UNAVAILABLE.into()),
    }
}

pub(super) fn write_marker(dir: &Path) -> Result<(), String> {
    replace(dir, MARKER_TEMP, MARKER, MARKER_CURRENT.as_bytes())
}

/// Anzahl der RKSV-Belege und QR-Inhalt des letzten Belegs in `schema`.
pub(super) fn fiscal_head(
    conn: &Connection,
    schema: &str,
) -> Result<(u64, Option<String>), String> {
    let head: Option<(i64, Option<String>)> = conn
        .query_row(
            &format!(
                "SELECT number, json_extract(receipt,'$.qrCode') FROM {schema}.fiscal_receipts \
                 ORDER BY number DESC LIMIT 1"
            ),
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| PAIR)?;
    match head {
        None => Ok((0, None)),
        Some((number, qr)) => Ok((u64::try_from(number).map_err(|_| PAIR)?, qr)),
    }
}

fn qr_at(conn: &Connection, schema: &str, number: u64) -> Result<Option<String>, String> {
    conn.query_row(
        &format!(
            "SELECT json_extract(receipt,'$.qrCode') FROM {schema}.fiscal_receipts WHERE number=?1"
        ),
        [number as i64],
        |r| r.get(0),
    )
    .optional()
    .map(Option::flatten)
    .map_err(|_| PAIR.into())
}

/// Prüft, ob `current` den Kontrollstand `control` fortsetzt.
pub(super) fn continues(
    control: &Fingerprint,
    current: &Fingerprint,
    conn: &Connection,
    schema: &str,
) -> Result<(), &'static str> {
    if control.pair != current.pair {
        return Err(FOREIGN);
    }
    if current.generation < control.generation || current.fiscal_count < control.fiscal_count {
        return Err(STALE);
    }
    if control.fiscal_count > 0
        && qr_at(conn, schema, control.fiscal_count).map_err(|_| DIVERGED)? != control.fiscal_qr
    {
        return Err(DIVERGED);
    }
    if current.generation == control.generation && current != control {
        return Err(DIVERGED);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Productive,
    Trial,
}

/// Abgleich beim Öffnen. Liefert eine eventuelle Sperre; nicht fortsetzende
/// Stände werden als Fehler gemeldet. In der Probeöffnung wird nichts
/// geschrieben.
pub(super) fn reconcile(
    dir: &Path,
    conn: &Connection,
    current: &Fingerprint,
    mode: Mode,
) -> Result<(Option<Hold>, Option<Fingerprint>), String> {
    let marker = marker(dir)?;
    let (hold, persisted) = match read(dir)? {
        Stored::Present(control) => {
            continues(&control.state, current, conn, "ledger")?;
            if mode == Mode::Productive && control.state != *current {
                write(
                    dir,
                    &ControlFile {
                        state: current.clone(),
                        ..control.clone()
                    },
                )?;
            }
            (control.hold, Some(current.clone()))
        }
        stored => {
            let hold = match (&stored, marker) {
                (Stored::Damaged, _) | (Stored::Missing, Marker::Current) => {
                    Some(Hold::ControlLost)
                }
                (_, Marker::Legacy) => None,
                (_, _) if current.fiscal_count > 0 => Some(Hold::Transfer),
                _ => None,
            };
            if mode == Mode::Productive {
                if matches!(stored, Stored::Damaged) {
                    // Unlesbaren Stand zur Auswertung aufbewahren.
                    fs::rename(dir.join(FILE), dir.join(DAMAGED)).map_err(io_error)?;
                }
                write(dir, &ControlFile::new(current.clone(), hold))?;
            }
            (hold, (mode == Mode::Productive).then(|| current.clone()))
        }
    };
    if mode == Mode::Productive && marker != Marker::Current {
        write_marker(dir)?;
    }
    Ok((hold, persisted))
}

/// Prüft einen Nachweis gegen den aktuellen Stand.
pub(super) fn check_evidence(
    evidence: &ContinuityEvidence,
    current: &Fingerprint,
    conn: &Connection,
) -> Result<(), String> {
    match evidence {
        ContinuityEvidence::NoFiscalHistory => {
            if current.fiscal_count > 0 {
                return Err(EVIDENCE_FISCAL.into());
            }
        }
        ContinuityEvidence::LastReceipt { qr_code } => {
            if current.fiscal_count == 0 {
                return Err(EVIDENCE_NO_FISCAL.into());
            }
            let qr = qr_code.trim();
            if current.fiscal_qr.as_deref() != Some(qr) {
                let known: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM ledger.fiscal_receipts \
                         WHERE json_extract(receipt,'$.qrCode')=?1)",
                        [qr],
                        |r| r.get(0),
                    )
                    .map_err(|_| PAIR)?;
                return Err(if known {
                    EVIDENCE_NOT_LAST
                } else {
                    EVIDENCE_UNKNOWN
                }
                .into());
            }
        }
    }
    Ok(())
}

/// Schreibt den freigegebenen Stand mit Protokoll des Nachweises.
pub(super) fn release(
    dir: &Path,
    current: &Fingerprint,
    evidence: &ContinuityEvidence,
) -> Result<(), String> {
    let at_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let evidence = match evidence {
        ContinuityEvidence::LastReceipt { .. } => "lastReceipt",
        ContinuityEvidence::NoFiscalHistory => "noFiscalHistory",
    };
    let control = ControlFile {
        version: 1,
        state: current.clone(),
        hold: None,
        accepted: Some(Acceptance {
            at_unix,
            evidence: evidence.into(),
            fiscal_count: current.fiscal_count,
        }),
    };
    write(dir, &control)?;
    if marker(dir)? != Marker::Current {
        write_marker(dir)?;
    }
    Ok(())
}

/// Ergebnis von [`assess_restore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RestoreVerdict {
    /// Zielinstallation ohne Kontrollstand (leeres Kassenverzeichnis).
    Fresh,
    /// Gleicher Stand wie der Kontrollstand des Ziels.
    Current,
    /// Setzt den Kontrollstand des Ziels fort.
    Newer,
    /// Älter als der Kontrollstand des Ziels.
    Stale,
    /// Gleiche Kasse, aber abweichende Belegkette.
    Diverged,
    /// Andere Kasse als der Kontrollstand des Ziels.
    Foreign,
}

/// Beschreibung eines Wiederherstellungsstands vor dem Einspielen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreAssessment {
    pub generation: i64,
    pub fiscal_receipts: u64,
    pub last_receipt_number: Option<String>,
    pub sales: i64,
    pub verdict: RestoreVerdict,
    /// Nach dem Einspielen ist ein Kontinuitätsnachweis nötig.
    pub requires_evidence: bool,
    /// Die Kasse würde nach dem Einspielen ohne weitere Schritte buchen.
    pub productive_without_evidence: bool,
    pub message: String,
}

/// Interne Schnittstelle zur Prüfung eines Wiederherstellungsstands.
///
/// Prüft das Datenbankpaar in `candidate` ausschließlich lesend wie
/// [`verify_backup`] und vergleicht es mit dem Kontrollstand der
/// Zielinstallation `installation` (falls angegeben und vorhanden). Ändert
/// weder Sicherung noch Ziel. Ein Stand mit RKSV-Belegen braucht in einer
/// leeren Installation immer einen Kontinuitätsnachweis
/// ([`super::Register::accept_restore`]); ein älterer, fremder oder
/// abweichender Stand ist nie produktiv nutzbar.
pub fn assess_restore(
    candidate: &Path,
    installation: Option<&Path>,
) -> Result<RestoreAssessment, String> {
    const INVALID: &str = "Die Sicherung ist unvollständig oder beschädigt.";
    let generation = verify_backup(candidate)?;
    let ledger = Connection::open_with_flags(
        candidate.join("demo.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| INVALID)?;
    let pair = pair_token(&ledger, "main")?.ok_or(INVALID)?;
    let (fiscal_count, fiscal_qr) = fiscal_head(&ledger, "main")?;
    let last_receipt_number = (fiscal_count > 0).then(|| fiscal_count.to_string());
    let sales: i64 = ledger
        .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
        .map_err(|_| INVALID)?;
    let current = Fingerprint {
        pair,
        generation,
        fiscal_count,
        fiscal_qr,
    };
    let control = match installation {
        Some(dir) => match read(dir)? {
            Stored::Present(control) => Some(control.state),
            Stored::Damaged => return Err(HOLD_LOST.into()),
            Stored::Missing => None,
        },
        None => None,
    };
    let verdict = match control {
        None => RestoreVerdict::Fresh,
        Some(control) => match continues(&control, &current, &ledger, "main") {
            Ok(()) if control == current => RestoreVerdict::Current,
            Ok(()) => RestoreVerdict::Newer,
            Err(STALE) => RestoreVerdict::Stale,
            Err(FOREIGN) => RestoreVerdict::Foreign,
            Err(_) => RestoreVerdict::Diverged,
        },
    };
    let requires_evidence = verdict == RestoreVerdict::Fresh && fiscal_count > 0;
    let usable = matches!(
        verdict,
        RestoreVerdict::Fresh | RestoreVerdict::Current | RestoreVerdict::Newer
    );
    let message = match verdict {
        RestoreVerdict::Stale => STALE.to_string(),
        RestoreVerdict::Foreign => FOREIGN.to_string(),
        RestoreVerdict::Diverged => DIVERGED.to_string(),
        _ if requires_evidence => HOLD_TRANSFER.to_string(),
        _ => "Die Sicherung ist vollständig und kann übernommen werden.".to_string(),
    };
    Ok(RestoreAssessment {
        generation,
        fiscal_receipts: fiscal_count,
        last_receipt_number,
        sales,
        verdict,
        requires_evidence,
        productive_without_evidence: usable && !requires_evidence,
        message,
    })
}
