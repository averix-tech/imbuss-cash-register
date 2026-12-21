//! Bondrucker und Kassenlade über die Windows-Druckwarteschlange.
//!
//! Vorgesehenes Zielmodell: ESC/POS-kompatibler 80-mm-Thermodrucker
//! (Referenz Epson TM-T20III) mit Kassenlade am DK-Anschluss, siehe
//! `docs/geraeteabnahme.md`.
//! Testbon, Dokumente und Ladenimpuls laufen als getrennte RAW-Aufträge.
//!
//! Grundsätze:
//! - Nichts hier bucht, ändert oder liest Verkaufsdaten. Die Geräteauswahl
//!   liegt getrennt im Konfigurationsordner der App (`geraete.json`).
//! - Jeder Auftrag wird genau einmal übergeben. Es gibt keine automatische
//!   Wiederholung. Ein Auftrag, den die Warteschlange nicht an den Drucker
//!   weitergeben konnte, wird gelöscht, damit er weder später unerwartet
//!   druckt noch die Lade verspätet öffnet.
//! - `Ok(())` bedeutet: Windows hat den Auftrag an den Drucker übergeben.
//!   Ob Papier tatsächlich bedruckt wurde oder die Lade aufsprang, kann nur
//!   das Personal bestätigen. Die Oberfläche fragt das ausdrücklich ab.
//! - Die Lade öffnet nur über `open_drawer` mit einem festen Impuls und nur,
//!   wenn sie in der Geräteauswahl aktiviert ist (Standard: aus).

#[cfg(windows)]
mod spooler;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard,
    },
    time::Duration,
};

const CONFIG_FILE: &str = "geraete.json";
const CONFIG_TEMP: &str = "geraete.json.neu";
/// Bestätigter Gerätetest, gebunden an genau eine Geräteauswahl.
const TESTED_FILE: &str = "geraete-test.json";
const TESTED_TEMP: &str = "geraete-test.json.neu";
/// Windows begrenzt Druckernamen deutlich darunter. Längere Eingaben sind nie gültig.
const MAX_PRINTER_NAME: usize = 256;

const NO_PRINTER: &str =
    "Kein Bondrucker gewählt. Bitte zuerst unter Geräte einen Drucker speichern.";
const NO_DRAWER: &str = "Die Kassenlade ist nicht eingerichtet. Sie lässt sich erst nach Aktivierung unter Geräte öffnen.";
const DRAWER_WITHOUT_PRINTER: &str =
    "Die Kassenlade hängt am Bondrucker. Bitte zuerst einen Drucker wählen.";
const INVALID_NAME: &str = "Ungültiger Druckername.";
const CONFIG_UNREADABLE: &str = "Geräteeinstellung konnte nicht gelesen werden.";
const CONFIG_UNSAVED: &str =
    "Geräteeinstellung konnte nicht gespeichert werden. Speicherplatz und Zugriffsrechte prüfen.";
const TESTED_UNSAVED: &str =
    "Gerätetest konnte nicht gespeichert werden. Speicherplatz und Zugriffsrechte prüfen.";
const TESTED_STALE: &str = "Die Geräteeinstellung wurde inzwischen geändert. Bitte den Gerätetest mit der aktuellen Einstellung wiederholen.";
const TESTED_NO_PRINTER: &str = "Ohne gewählten Bondrucker kann kein Gerätetest bestätigt werden.";
const NO_CONFIG_DIR: &str = "Konfigurationsordner der Kasse ist nicht verfügbar.";
/// Maschinenlesbarer Vorsatz für Aufträge, die noch hängen oder deren Stand
/// unklar ist. Die Oberfläche sperrt daran weitere Geräteaufträge.
pub const QUEUE_UNCLEAR: &str = "WARTESCHLANGE_UNKLAR: ";
const BUSY: &str =
    "Der Bondrucker bearbeitet noch den vorherigen Geräteauftrag. Bitte kurz warten.";

/// Lokale Geräteauswahl, im IPC als `{ printer: string | null, drawerEnabled: boolean }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceConfig {
    pub printer: Option<String>,
    pub drawer_enabled: bool,
}

/// Fehler eines Geräteauftrags. Die Texte erscheinen unverändert in der Oberfläche.
// Einige Varianten entstehen nur auf Windows, `Unsupported` nur außerhalb.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceError {
    Unsupported,
    NotFound(String),
    Unreachable(String),
    PaperOut(String),
    Fault(String),
    Paused(String),
    QueueNotEmpty(String),
    /// Die Warteschlange hat den Auftrag nicht angenommen.
    Rejected(String),
    /// Auftrag wurde angenommen, kam aber nicht beim Drucker an und wurde gelöscht.
    Discarded(String, Failure),
    /// Wie `Discarded`, aber das Löschen schlug fehl: Auftrag hängt noch.
    Stuck(String),
    /// Löschen schlug fehl und der Stand des Auftrags ließ sich nicht feststellen.
    Unclear(String),
    System(String),
}

/// Grund, warum ein angenommener Auftrag nicht beim Drucker ankam.
// Außerhalb von Windows liefert nur die Attrappe in den Tests diese Werte.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Offline,
    PaperOut,
    Fault,
    Timeout,
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(
                f,
                "Bondrucker und Kassenlade werden nur unter Windows unterstützt. Auf diesem System bitte über den Druckdialog drucken."
            ),
            Self::NotFound(p) => write!(
                f,
                "Bondrucker „{p}“ ist in Windows nicht eingerichtet. Drucker anschließen oder neu auswählen."
            ),
            Self::Unreachable(p) => write!(
                f,
                "Bondrucker „{p}“ ist nicht erreichbar. Einschalten, Kabel prüfen und erneut versuchen."
            ),
            Self::PaperOut(p) => write!(
                f,
                "Bondrucker „{p}“ meldet Papiermangel. Papierrolle einlegen und erneut versuchen."
            ),
            Self::Fault(p) => write!(
                f,
                "Bondrucker „{p}“ meldet eine Störung. Deckel schließen, Papierstau beseitigen und erneut versuchen."
            ),
            Self::Paused(p) => write!(
                f,
                "Die Druckwarteschlange von „{p}“ ist angehalten. In Windows fortsetzen und erneut versuchen."
            ),
            Self::QueueNotEmpty(p) => write!(
                f,
                "In der Warteschlange von „{p}“ warten noch Aufträge. Erst abwarten oder dort löschen, dann erneut versuchen."
            ),
            Self::Rejected(p) => write!(
                f,
                "Windows hat den Auftrag für „{p}“ nicht angenommen. Nichts wurde gedruckt."
            ),
            Self::Discarded(p, why) => {
                let reason = match why {
                    Failure::Offline => "ist nicht erreichbar",
                    Failure::PaperOut => "meldet Papiermangel",
                    Failure::Fault => "meldet eine Störung",
                    Failure::Timeout => "hat den Auftrag nicht rechtzeitig übernommen",
                };
                write!(
                    f,
                    "Bondrucker „{p}“ {reason}. Der Auftrag wurde verworfen. Gerät und Warteschlange vor einem weiteren Versuch prüfen."
                )
            }
            Self::Stuck(p) => write!(
                f,
                "{QUEUE_UNCLEAR}Der Auftrag für „{p}“ hängt noch in der Windows-Warteschlange und konnte nicht gelöscht werden. Dort löschen, bevor erneut gedruckt wird, sonst wird er später ausgeführt."
            ),
            Self::Unclear(p) => write!(
                f,
                "{QUEUE_UNCLEAR}Der Stand des Auftrags für „{p}“ ist unklar. Er konnte weder gelöscht noch geprüft werden. In der Windows-Warteschlange nachsehen und dort löschen, bevor erneut gedruckt oder die Lade geöffnet wird."
            ),
            Self::System(_) => write!(f, "Die Windows-Druckwarteschlange ist nicht verfügbar."),
        }
    }
}

/// Zustand eines Druckers laut Warteschlange vor dem Senden.
// Außerhalb von Windows liefert nur die Attrappe in den Tests diese Werte.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrinterState {
    Ready,
    Offline,
    PaperOut,
    Fault,
    Paused,
    /// Andere Aufträge warten noch.
    Queued(u32),
}

/// Stand eines übergebenen Auftrags.
// Außerhalb von Windows liefert nur die Attrappe in den Tests diese Werte.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    /// Noch in der Warteschlange oder in Übertragung.
    Pending,
    /// Vollständig an den Drucker übergeben (oder bereits aus der Warteschlange entfernt).
    Delivered,
    Failed(Failure),
}

/// Austauschbarer Weg zum Drucker. Windows: Druckwarteschlange, Tests: Attrappe.
pub trait Transport {
    fn printers(&self) -> Result<Vec<String>, DeviceError>;
    fn state(&self, printer: &str) -> Result<PrinterState, DeviceError>;
    /// Übergibt `data` unverändert als RAW-Auftrag und liefert die Auftragsnummer.
    fn submit(&self, printer: &str, document: &str, data: &[u8]) -> Result<u32, DeviceError>;
    fn job(&self, printer: &str, job: u32) -> Result<JobState, DeviceError>;
    fn cancel(&self, printer: &str, job: u32) -> Result<(), DeviceError>;
}

/// Wie lange auf die Übergabe an den Drucker gewartet wird.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    pub checks: u32,
    pub interval: Duration,
}

const PRINT_PATIENCE: Patience = Patience {
    checks: 100,
    interval: Duration::from_millis(200),
};
const DRAWER_PATIENCE: Patience = Patience {
    checks: 40,
    interval: Duration::from_millis(200),
};

/// Feste Befehle für den ESC/POS-Referenzdrucker.
pub mod escpos {
    /// ESC p 0 25 250: Anschluss Pin 2, 50 ms Impuls, 500 ms Pause.
    /// Passend für 24-V-Kassenladen am DK-Anschluss (Epson-Vorgabe 50–200 ms).
    pub const DRAWER_PULSE: [u8; 5] = [0x1B, 0x70, 0x00, 0x19, 0xFA];
    /// Zeichen je Zeile in Schrift A auf 80-mm-Papier.
    pub const COLUMNS: usize = 48;

    const INIT: [u8; 2] = [0x1B, 0x40];
    /// ESC t 16: Codetabelle WPC1252 für Umlaute und Euro.
    const CODEPAGE_1252: [u8; 3] = [0x1B, 0x74, 0x10];
    const CENTER: [u8; 3] = [0x1B, 0x61, 0x01];
    const LEFT: [u8; 3] = [0x1B, 0x61, 0x00];
    const DOUBLE: [u8; 3] = [0x1D, 0x21, 0x11];
    const NORMAL: [u8; 3] = [0x1D, 0x21, 0x00];
    const BOLD_ON: [u8; 3] = [0x1B, 0x45, 0x01];
    const BOLD_OFF: [u8; 3] = [0x1B, 0x45, 0x00];
    const FEED: [u8; 3] = [0x1B, 0x64, 0x04];
    /// GS V 66 0: vorschieben und teilweise abschneiden.
    const CUT: [u8; 4] = [0x1D, 0x56, 0x42, 0x00];

    /// Inhalt des QR-Codes auf dem Testbon. Kein Belegformat, nichts Verwertbares.
    pub const QR_CONTENT: &[u8] = b"IMBUSS GERAETETEST - KEIN BELEG";

    /// QR-Code Modell 2, variable Modulgröße, Fehlerkorrektur M (GS ( k).
    fn qr(out: &mut Vec<u8>, content: &[u8], size: u8) {
        out.extend_from_slice(&[0x1D, 0x28, 0x6B, 0x04, 0x00, 0x31, 0x41, 0x32, 0x00]);
        out.extend_from_slice(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x43, size]);
        out.extend_from_slice(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x45, 0x31]);
        let len = (content.len() + 3) as u16;
        out.extend_from_slice(&[0x1D, 0x28, 0x6B]);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&[0x31, 0x50, 0x30]);
        out.extend_from_slice(content);
        out.extend_from_slice(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x51, 0x30]);
    }

    /// Text für Codetabelle 1252. Steuerzeichen entfallen, Unbekanntes wird „?“.
    pub fn text(value: &str) -> Vec<u8> {
        value
            .chars()
            .filter(|c| !c.is_control())
            .map(|c| match c {
                ' '..='~' => c as u8,
                '\u{A0}'..='\u{FF}' => c as u32 as u8,
                '€' => 0x80,
                '–' => 0x96,
                '—' => 0x97,
                '„' => 0x84,
                '“' => 0x93,
                _ => b'?',
            })
            .collect()
    }

    fn line(out: &mut Vec<u8>, value: &str) {
        let mut bytes = text(value);
        bytes.truncate(COLUMNS);
        out.extend_from_slice(&bytes);
        out.push(b'\n');
    }

    #[derive(serde::Deserialize)]
    #[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
    pub enum Row {
        Text {
            text: String,
            #[serde(default)]
            center: bool,
            #[serde(default)]
            bold: bool,
            #[serde(default)]
            double: bool,
        },
        Pair {
            left: String,
            right: String,
        },
        Rule,
        Feed,
    }

    /// Die IPC-Nutzdaten enthalten weder Rohbefehle noch einen QR-Code.
    pub fn document(rows: &[Row], payload: Option<&str>) -> Result<Vec<u8>, String> {
        const INVALID: &str = "Ungültiger Druckauftrag.";
        if rows.is_empty() || rows.len() > 10000 {
            return Err(INVALID.into());
        }
        let mut out = [INIT.as_slice(), CODEPAGE_1252.as_slice()].concat();
        for row in rows {
            match row {
                Row::Rule => line(&mut out, &"-".repeat(COLUMNS)),
                Row::Feed => out.push(b'\n'),
                Row::Text {
                    text: value,
                    center,
                    bold,
                    double,
                } => {
                    let bytes = text(value);
                    let width = if *double { COLUMNS / 2 } else { COLUMNS };
                    if bytes.len() > width {
                        return Err(INVALID.into());
                    }
                    if *center {
                        out.extend_from_slice(&CENTER);
                    }
                    if *bold {
                        out.extend_from_slice(&BOLD_ON);
                    }
                    if *double {
                        out.extend_from_slice(&DOUBLE);
                    }
                    out.extend(bytes);
                    out.push(b'\n');
                    if *double {
                        out.extend_from_slice(&NORMAL);
                    }
                    if *bold {
                        out.extend_from_slice(&BOLD_OFF);
                    }
                    if *center {
                        out.extend_from_slice(&LEFT);
                    }
                }
                Row::Pair { left, right } => {
                    let mut a = text(left);
                    let b = text(right);
                    if a.len() + b.len() >= COLUMNS {
                        return Err(INVALID.into());
                    }
                    a.resize(COLUMNS - b.len(), b' ');
                    out.extend(a);
                    out.extend(b);
                    out.push(b'\n');
                }
            }
        }
        if let Some(code) = payload {
            if code.is_empty() || code.len() > 1000 || code.chars().any(char::is_control) {
                return Err(INVALID.into());
            }
            out.extend_from_slice(&CENTER);
            out.push(b'\n');
            qr(&mut out, code.as_bytes(), 4);
            out.push(b'\n');
            out.extend_from_slice(&LEFT);
        }
        out.extend_from_slice(&FEED);
        out.extend_from_slice(&CUT);
        Ok(out)
    }

    /// Testbon: deutlich als Gerätetest ohne Verkauf gekennzeichnet, ohne Ladenimpuls.
    pub fn test_ticket(printer: &str, time: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(512);
        out.extend_from_slice(&INIT);
        out.extend_from_slice(&CODEPAGE_1252);
        out.extend_from_slice(&CENTER);
        out.extend_from_slice(&DOUBLE);
        line(&mut out, "GERÄTETEST");
        out.extend_from_slice(&NORMAL);
        out.extend_from_slice(&BOLD_ON);
        line(&mut out, "KEIN BELEG - UNVERKÄUFLICH");
        out.extend_from_slice(&BOLD_OFF);
        line(&mut out, "Kein Verkauf, keine Zahlung, kein Umsatz");
        out.extend_from_slice(&LEFT);
        line(&mut out, &"-".repeat(COLUMNS));
        line(&mut out, &format!("Drucker: {printer}"));
        line(&mut out, &format!("Zeit:    {time}"));
        line(&mut out, "Umlaute: ÄÖÜ äöü ß €");
        line(&mut out, "Breite:  ....:....1....:....2....:....3....:...4");
        line(&mut out, &"-".repeat(COLUMNS));
        line(&mut out, "Prüfen: Schrift lesbar, Umlaute richtig,");
        line(&mut out, "Zeilen vollständig, QR-Code scanbar,");
        line(&mut out, "Bon sauber geschnitten.");
        out.extend_from_slice(&CENTER);
        qr(&mut out, QR_CONTENT, 6);
        out.push(b'\n');
        out.extend_from_slice(&BOLD_ON);
        line(&mut out, "Nicht an Gäste ausgeben.");
        out.extend_from_slice(&BOLD_OFF);
        out.extend_from_slice(&FEED);
        out.extend_from_slice(&CUT);
        out
    }
}

/// Verhindert, dass ein Doppeltipp zwei Aufträge gleichzeitig übergibt.
static ACTIVE: AtomicBool = AtomicBool::new(false);

struct Exclusive<'a>(&'a AtomicBool);

impl<'a> Exclusive<'a> {
    fn acquire(flag: &'a AtomicBool) -> Result<Self, String> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Exclusive(flag))
            .map_err(|_| BUSY.to_string())
    }
}

impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub fn validate(config: &DeviceConfig) -> Result<(), String> {
    match &config.printer {
        Some(name) => {
            if name.trim().is_empty()
                || name.encode_utf16().count() > MAX_PRINTER_NAME
                || name.chars().any(char::is_control)
            {
                return Err(INVALID_NAME.into());
            }
        }
        None if config.drawer_enabled => return Err(DRAWER_WITHOUT_PRINTER.into()),
        None => {}
    }
    Ok(())
}

/// Liest die Geräteauswahl. Fehlt oder ist sie unlesbar, gilt: kein Drucker, Lade aus.
pub fn load_config(dir: &Path) -> Result<DeviceConfig, String> {
    let raw = match fs::read(dir.join(CONFIG_FILE)) {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(DeviceConfig::default()),
        Err(_) => return Err(CONFIG_UNREADABLE.into()),
    };
    Ok(serde_json::from_slice::<DeviceConfig>(&raw)
        .ok()
        .filter(|config| validate(config).is_ok())
        .unwrap_or_default())
}

/// Schützt Geräteauswahl und Testbestätigung gegen gleichzeitiges Schreiben.
static STORE: Mutex<()> = Mutex::new(());

fn store_lock() -> MutexGuard<'static, ()> {
    // Ein abgebrochener Schreibvorgang hinterlässt keinen halben Stand, die
    // Sperre darf daher trotz Vergiftung weiterverwendet werden.
    STORE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Entfernt einen verwaisten Zwischenstand eines früheren, abgebrochenen
/// Speicherns. Nur eine einfache Datei oder ein Verweis selbst wird gelöscht,
/// nie ein Verweisziel. Ordner oder andere Einträge bleiben unberührt und
/// lassen das Speichern scheitern.
fn clear_orphan(temp: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(temp) {
        Ok(meta) if meta.is_file() || meta.file_type().is_symlink() => fs::remove_file(temp),
        Ok(_) => Err(std::io::Error::new(
            ErrorKind::AlreadyExists,
            "Zwischenstand ist keine Datei",
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Schreibt `bytes` vollständig oder gar nicht nach `dir/name`.
/// Aufrufer halten `store_lock`.
fn write_atomic(dir: &Path, name: &str, temp_name: &str, bytes: &[u8]) -> std::io::Result<()> {
    create_dir(dir)?;
    let temp = dir.join(temp_name);
    clear_orphan(&temp)?;
    let written = (|| {
        let mut options = OpenOptions::new();
        // Neu anlegen statt überschreiben: folgt keinem fremden Verweis.
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, dir.join(name))
    })();
    if let Err(e) = written {
        if e.kind() != ErrorKind::AlreadyExists {
            let _ = fs::remove_file(&temp);
        }
        return Err(e);
    }
    sync_dir(dir);
    Ok(())
}

fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    {
        let _ = fs::File::open(dir).and_then(|d| d.sync_all());
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

/// Entfernt eine Testbestätigung. Fehlt sie bereits, ist das in Ordnung.
fn clear_tested(dir: &Path) -> std::io::Result<()> {
    match fs::remove_file(dir.join(TESTED_FILE)) {
        Ok(()) => {
            sync_dir(dir);
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Speichert die Geräteauswahl vollständig oder gar nicht. Weicht sie von der
/// bisherigen ab, wird eine vorhandene Testbestätigung vorher verworfen.
pub fn store_config(dir: &Path, config: &DeviceConfig) -> Result<(), String> {
    validate(config)?;
    let bytes = serde_json::to_vec_pretty(config).map_err(|_| CONFIG_UNSAVED)?;
    let _guard = store_lock();
    // Unlesbare bisherige Auswahl gilt als geändert.
    let unchanged = load_config(dir).is_ok_and(|previous| previous == *config)
        && dir.join(CONFIG_FILE).exists();
    if !unchanged {
        clear_tested(dir).map_err(|_| CONFIG_UNSAVED)?;
    }
    write_atomic(dir, CONFIG_FILE, CONFIG_TEMP, &bytes).map_err(|_| CONFIG_UNSAVED.into())
}

/// Inhalt von `geraete-test.json`: die Auswahl, mit der der Test bestanden wurde.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TestedRecord {
    tested_config: DeviceConfig,
}

fn read_tested(dir: &Path) -> Option<DeviceConfig> {
    let raw = fs::read(dir.join(TESTED_FILE)).ok()?;
    serde_json::from_slice::<TestedRecord>(&raw)
        .ok()
        .map(|record| record.tested_config)
        .filter(|config| validate(config).is_ok() && config.printer.is_some())
}

/// Gilt die Testbestätigung für die aktuell gespeicherte Geräteauswahl?
/// Fehlende, beschädigte oder zu einer anderen Auswahl gehörende Bestätigungen
/// ergeben `false`.
pub fn load_tested(dir: &Path) -> Result<bool, String> {
    let _guard = store_lock();
    let current = load_config(dir)?;
    if current.printer.is_none() {
        return Ok(false);
    }
    Ok(read_tested(dir).is_some_and(|tested| tested == current))
}

/// Bestätigt oder widerruft den Gerätetest für `config`. Eine Bestätigung wird
/// nur angenommen, wenn `config` der gespeicherten Auswahl entspricht.
/// Löst selbst keinen Geräteauftrag aus.
pub fn store_tested(dir: &Path, config: &DeviceConfig, tested: bool) -> Result<(), String> {
    let _guard = store_lock();
    if !tested {
        return clear_tested(dir).map_err(|_| TESTED_UNSAVED.into());
    }
    validate(config)?;
    if config.printer.is_none() {
        return Err(TESTED_NO_PRINTER.into());
    }
    if !dir.join(CONFIG_FILE).exists() || load_config(dir)? != *config {
        return Err(TESTED_STALE.into());
    }
    let record = TestedRecord {
        tested_config: config.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&record).map_err(|_| TESTED_UNSAVED)?;
    write_atomic(dir, TESTED_FILE, TESTED_TEMP, &bytes).map_err(|_| TESTED_UNSAVED.into())
}

fn create_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    if fs::symlink_metadata(dir)?.is_dir() {
        Ok(())
    } else {
        Err(std::io::Error::other("kein Verzeichnis"))
    }
}

/// Sortierte, eindeutige Druckernamen.
pub fn printers(transport: &dyn Transport) -> Result<Vec<String>, String> {
    let mut list = transport.printers().map_err(|e| e.to_string())?;
    list.retain(|name| !name.trim().is_empty());
    list.sort_by_key(|name| name.to_lowercase());
    list.dedup();
    Ok(list)
}

/// Prüft den Drucker, übergibt genau einen Auftrag und wartet auf die Übergabe.
fn deliver(
    transport: &dyn Transport,
    printer: &str,
    document: &str,
    data: &[u8],
    patience: Patience,
) -> Result<(), DeviceError> {
    let name = printer.to_string();
    if !transport.printers()?.iter().any(|p| p == printer) {
        return Err(DeviceError::NotFound(name));
    }
    match transport.state(printer)? {
        PrinterState::Ready => {}
        PrinterState::Offline => return Err(DeviceError::Unreachable(name)),
        PrinterState::PaperOut => return Err(DeviceError::PaperOut(name)),
        PrinterState::Fault => return Err(DeviceError::Fault(name)),
        PrinterState::Paused => return Err(DeviceError::Paused(name)),
        PrinterState::Queued(_) => return Err(DeviceError::QueueNotEmpty(name)),
    }
    let job = transport.submit(printer, document, data)?;
    // `None`: Der Auftrag hat die Warteschlange nicht rechtzeitig verlassen.
    // `Some`: Die Warteschlange hat einen Fehler gemeldet. Dieser Auftrag kann
    // danach nie mehr als erfolgreich gelten.
    let mut failed: Option<Failure> = None;
    for check in 0..patience.checks {
        if check > 0 {
            std::thread::sleep(patience.interval);
        }
        match transport.job(printer, job) {
            Ok(JobState::Delivered) => return Ok(()),
            Ok(JobState::Pending) => {}
            Ok(JobState::Failed(why)) => {
                failed = Some(why);
                break;
            }
            Err(_) => {}
        }
    }
    // Nicht übergebene Aufträge nie liegen lassen: kein verspäteter Druck, keine späte Ladenöffnung.
    if transport.cancel(printer, job).is_ok() {
        return Err(DeviceError::Discarded(
            name,
            failed.unwrap_or(Failure::Timeout),
        ));
    }
    settle_after_failed_cancel(transport.job(printer, job), failed, name)
}

/// Ergebnis, wenn das Löschen eines nicht übergebenen Auftrags scheiterte.
fn settle_after_failed_cancel(
    state: Result<JobState, DeviceError>,
    failed: Option<Failure>,
    name: String,
) -> Result<(), DeviceError> {
    match (state, failed) {
        // Nach einer Zeitüberschreitung hat Windows den Auftrag inzwischen übergeben.
        (Ok(JobState::Delivered), None) => Ok(()),
        // Gemeldeter Fehler, Auftrag ist aber nicht mehr in der Warteschlange:
        // nichts kann später drucken, der Fehler bleibt bestehen.
        (Ok(JobState::Delivered), Some(why)) => Err(DeviceError::Discarded(name, why)),
        (Ok(JobState::Pending | JobState::Failed(_)), _) => Err(DeviceError::Stuck(name)),
        (Err(_), _) => Err(DeviceError::Unclear(name)),
    }
}

/// Ein Bondrucker samt Wartezeit und Sperre gegen gleichzeitige Aufträge.
pub struct Station<'a> {
    pub transport: &'a dyn Transport,
    pub patience: Patience,
    pub lock: &'a AtomicBool,
}

impl Station<'_> {
    fn print_document(
        &self,
        config: &DeviceConfig,
        rows: &[escpos::Row],
        payload: Option<&str>,
    ) -> Result<(), String> {
        let printer = config.printer.as_deref().ok_or(NO_PRINTER)?;
        let _guard = Exclusive::acquire(self.lock)?;
        let bytes = escpos::document(rows, payload)?;
        deliver(self.transport, printer, "Imbuss", &bytes, self.patience).map_err(|e| e.to_string())
    }

    /// Druckt genau einen Testbon. Bucht nichts und öffnet keine Lade.
    pub fn print_test(&self, config: &DeviceConfig, time: &str) -> Result<(), String> {
        let printer = config.printer.as_deref().ok_or(NO_PRINTER)?;
        let _guard = Exclusive::acquire(self.lock)?;
        let ticket = escpos::test_ticket(printer, time);
        deliver(
            self.transport,
            printer,
            "Imbuss Gerätetest",
            &ticket,
            self.patience,
        )
        .map_err(|e| e.to_string())
    }

    /// Sendet genau einen festen Öffnungsimpuls, nur bei aktivierter Lade.
    pub fn kick_drawer(&self, config: &DeviceConfig) -> Result<(), String> {
        if !config.drawer_enabled {
            return Err(NO_DRAWER.into());
        }
        let printer = config.printer.as_deref().ok_or(NO_DRAWER)?;
        let _guard = Exclusive::acquire(self.lock)?;
        deliver(
            self.transport,
            printer,
            "Imbuss Kassenlade",
            &escpos::DRAWER_PULSE,
            self.patience,
        )
        .map_err(|e| e.to_string())
    }
}

/// Ersatz auf Systemen ohne unterstützte Anbindung.
#[cfg_attr(windows, allow(dead_code))]
pub struct Unsupported;

impl Transport for Unsupported {
    fn printers(&self) -> Result<Vec<String>, DeviceError> {
        Err(DeviceError::Unsupported)
    }
    fn state(&self, _: &str) -> Result<PrinterState, DeviceError> {
        Err(DeviceError::Unsupported)
    }
    fn submit(&self, _: &str, _: &str, _: &[u8]) -> Result<u32, DeviceError> {
        Err(DeviceError::Unsupported)
    }
    fn job(&self, _: &str, _: u32) -> Result<JobState, DeviceError> {
        Err(DeviceError::Unsupported)
    }
    fn cancel(&self, _: &str, _: u32) -> Result<(), DeviceError> {
        Err(DeviceError::Unsupported)
    }
}

fn transport() -> Box<dyn Transport> {
    #[cfg(windows)]
    {
        Box::new(spooler::Spooler)
    }
    #[cfg(not(windows))]
    {
        Box::new(Unsupported)
    }
}

fn config_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    app.path()
        .app_config_dir()
        .map_err(|_| NO_CONFIG_DIR.to_string())
}

fn now() -> String {
    jiff::Zoned::now().strftime("%d.%m.%Y %H:%M:%S").to_string()
}

// Treiberaufrufe können schon beim Öffnen der Warteschlange hängen.
// Keine Tokio-Worker blockieren, die Zahlungen und Abgleich bearbeiten.
#[tauri::command]
pub async fn list_printers() -> Result<Vec<String>, String> {
    static LISTING: AtomicBool = AtomicBool::new(false);
    let guard = Exclusive::acquire(&LISTING)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        printers(transport().as_ref())
    })
    .await
    .map_err(|_| "Druckerliste konnte nicht geladen werden.")?
}

#[tauri::command(async)]
pub fn get_device_config(app: tauri::AppHandle) -> Result<DeviceConfig, String> {
    load_config(&config_dir(&app)?)
}

pub fn save_device_config(app: tauri::AppHandle, config: DeviceConfig) -> Result<(), String> {
    let _guard = Exclusive::acquire(&ACTIVE)?;
    store_config(&config_dir(&app)?, &config)
}

#[tauri::command(async)]
pub fn get_device_tested(app: tauri::AppHandle) -> Result<bool, String> {
    load_tested(&config_dir(&app)?)
}

#[tauri::command(async)]
pub fn set_device_tested(
    app: tauri::AppHandle,
    config: DeviceConfig,
    tested: bool,
) -> Result<(), String> {
    store_tested(&config_dir(&app)?, &config, tested)
}

#[tauri::command]
pub async fn test_printer(app: tauri::AppHandle) -> Result<(), String> {
    let dir = config_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let config = load_config(&dir)?;
        store_tested(&dir, &config, false)?;
        let transport = transport();
        let station = Station {
            transport: transport.as_ref(),
            patience: PRINT_PATIENCE,
            lock: &ACTIVE,
        };
        station.print_test(&config, &now())
    })
    .await
    .map_err(|_| format!("{QUEUE_UNCLEAR}Testdruck abgebrochen."))?
}

pub async fn open_drawer(app: tauri::AppHandle, test: bool) -> Result<(), String> {
    let dir = config_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let config = load_config(&dir)?;
        if test {
            store_tested(&dir, &config, false)?;
        } else if !load_tested(&dir)? {
            return Err(
                "Bitte zuerst unter Schicht → Geräte Testbon und Lade bestätigen.".to_owned(),
            );
        }
        let transport = transport();
        let station = Station {
            transport: transport.as_ref(),
            patience: DRAWER_PATIENCE,
            lock: &ACTIVE,
        };
        station.kick_drawer(&config)
    })
    .await
    .map_err(|_| format!("{QUEUE_UNCLEAR}Ladenöffnung abgebrochen."))?
}

pub async fn print_document(
    app: tauri::AppHandle,
    rows: Vec<escpos::Row>,
    payload: Option<String>,
) -> Result<bool, String> {
    if !cfg!(windows) {
        return Ok(false);
    }
    let dir = config_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let config = load_config(&dir)?;
        if !load_tested(&dir)? {
            return Err("Bitte zuerst den Gerätetest bestätigen.".into());
        }
        let transport = transport();
        let station = Station {
            transport: transport.as_ref(),
            patience: PRINT_PATIENCE,
            lock: &ACTIVE,
        };
        station.print_document(&config, &rows, payload.as_deref())?;
        Ok(true)
    })
    .await
    .map_err(|_| format!("{QUEUE_UNCLEAR}Druckauftrag abgebrochen."))?
}
