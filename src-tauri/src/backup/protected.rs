//! Geschützte, portable Sicherungsdatei.
//!
//! Die Datei enthält beide Kassendatenbanken eines konsistenten, vor dem
//! Schreiben vollständig geprüften Stands ([`Register::backup`],
//! [`verify_backup`], Probe-Wiederherstellung). Inhalt und Kopf sind mit
//! einem Passwort geschützt:
//!
//! * Passwortableitung: Argon2id (RustCrypto `argon2`), Zufallssalz.
//! * Verschlüsselung: XChaCha20-Poly1305 (RustCrypto `chacha20poly1305`),
//!   zufällige Nonce, der gesamte Kopf ist als zusätzliche Daten
//!   authentifiziert.
//!
//! Format Version 1 (Zahlen little-endian):
//!
//! | Bytes | Inhalt                                             |
//! |-------|----------------------------------------------------|
//! | 8     | Kennung `IMBUSSBK`                                 |
//! | 2     | Formatversion (1)                                  |
//! | 1     | Ableitungsverfahren (1 = Argon2id v1.3)            |
//! | 12    | Speicher (KiB), Durchläufe, Parallelität (je u32)  |
//! | 16    | Salz                                               |
//! | 24    | Nonce                                              |
//! | 32    | Passwort-Prüfwert (zweite Hälfte der Ableitung)    |
//! | Rest  | Chiffrat mit Poly1305-Prüfsumme                    |
//!
//! Klartext: Länge des Manifests (u32), Manifest (JSON mit
//! [`BackupSummary`] und Dateiliste), danach die Dateien in Listenreihenfolge.
//! Der Prüfwert trennt ein falsches Passwort von einer beschädigten Datei;
//! er erlaubt keine schnellere Suche als das Chiffrat selbst.
//!
//! Eine Wiederherstellung schreibt nur die beiden Datenbanken in ein neues
//! Verzeichnis: keine Einrichtungsmarke, kein Kontrollstand. Ein Bestand mit
//! RKSV-Belegen bleibt deshalb beim ersten produktiven Start gesperrt, bis
//! die Kontinuität bestätigt ist ([`Register::accept_restore`]).
use super::{probe_checked, sync_dir, ProbeFailure, RUNNING};
use crate::checkout::{
    private_directory, verify_backup, Register, FULL as STORE_FULL, IO as STORE_IO, NO_ACCESS,
    UNAVAILABLE,
};
use crate::store::NEWER_SCHEMA;
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{rand_core::RngCore, Aead, AeadCore, KeyInit, OsRng, Payload},
    Key, XChaCha20Poly1305, XNonce,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"IMBUSSBK";
const VERSION: u16 = 1;
const KDF_ARGON2ID: u8 = 1;
const SALT: usize = 16;
const NONCE: usize = 24;
const CHECK: usize = 32;
const HEADER: usize = 8 + 2 + 1 + 12 + SALT + NONCE + CHECK;
/// Neue Sicherungen: 64 MiB, 3 Durchläufe, 1 Spur.
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;
const LANES: u32 = 1;
/// Obergrenzen beim Lesen (gegen unsinnige Kopfwerte und Riesendateien).
const MAX_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_PASSES: u32 = 16;
const MAX_LANES: u32 = 8;
const MAX_ARCHIVE: u64 = 2 * 1024 * 1024 * 1024;
const TOO_LARGE: &str = "Die Sicherungsdatei überschreitet 2 GiB. Kassenordner vollständig auf einem geschützten Medium sichern und technische Unterstützung anfordern.";
const MIN_PASSWORD: usize = 10;
const FILES: [&str; 2] = ["demo.sqlite3", "checkout.sqlite3"];

pub const PASSWORD_SHORT: &str = "Das Passwort muss mindestens 10 Zeichen lang sein.";
pub const WRONG_PASSWORD: &str = "Das Passwort ist falsch. Bitte das beim Erstellen der Sicherung vergebene Passwort eingeben (Groß- und Kleinschreibung beachten).";
pub const DAMAGED: &str = "Die Sicherungsdatei ist beschädigt oder unvollständig. Bitte eine andere Sicherungsdatei verwenden. Es wurde nichts wiederhergestellt oder verändert.";
pub const NOT_BACKUP: &str = "Die Datei ist keine Imbuss-Sicherungsdatei. Bitte die richtige Datei (Endung .imbuss) auswählen.";
pub const NEWER: &str = "Die Sicherungsdatei stammt aus einer neueren Programmversion. Bitte die Kasse aktualisieren und erneut versuchen.";
pub const FULL: &str = "Der Datenträger ist voll. Es wurde nichts gespeichert. Bitte Speicherplatz freigeben oder ein anderes Ziel wählen und erneut versuchen.";
pub const MEDIUM: &str = "Das Zielmedium ist nicht verfügbar. Bitte USB-Stick oder Laufwerk anschließen, den Speicherort prüfen und erneut versuchen.";
pub const SOURCE_MISSING: &str = "Die Sicherungsdatei wurde nicht gefunden. Bitte das Medium anschließen und den Speicherort prüfen.";
pub const READONLY: &str = "Auf das Ziel kann nicht geschrieben werden (schreibgeschützt oder keine Berechtigung). Bitte ein anderes Ziel wählen.";
pub const FILE_EXISTS: &str = "Am Ziel gibt es bereits eine Datei mit diesem Namen. Bitte einen neuen Dateinamen wählen; bestehende Sicherungen werden nie überschrieben.";
pub const DIR_EXISTS: &str = "Das Zielverzeichnis existiert bereits. Bitte ein neues, noch nicht vorhandenes Verzeichnis angeben; bestehende Daten werden nie überschrieben.";
pub const WRITE_FAILED: &str = "Schreibfehler am Ziel. Es wurde nichts gespeichert. Bitte das Medium prüfen (nicht während des Schreibens entfernen) und erneut versuchen.";
pub const READ_FAILED: &str = "Die Sicherungsdatei konnte nicht gelesen werden. Bitte das Medium prüfen und erneut versuchen.";

/// Kurzbeschreibung einer Sicherung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupSummary {
    /// Zeitpunkt der Erstellung (ISO 8601, UTC).
    pub created_at: String,
    pub generation: i64,
    pub register_id: Option<String>,
    pub last_fiscal_receipt: Option<String>,
    pub sales_count: u64,
    pub parked_count: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    name: String,
    size: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    format: u16,
    summary: BackupSummary,
    files: Vec<Entry>,
}

// Testhaken an den Schreibstellen (Speicherfehler, Abbruch).
#[cfg(test)]
type Hook = Box<dyn FnMut(&'static str)>;
#[cfg(test)]
thread_local! {
    static HOOK: std::cell::RefCell<Option<Hook>> = std::cell::RefCell::new(None);
}
#[cfg(all(test, unix))]
pub(super) fn set_hook(hook: Option<Hook>) {
    HOOK.with(|h| *h.borrow_mut() = hook);
}
pub(crate) fn step(point: &'static str) {
    #[cfg(test)]
    HOOK.with(|h| {
        if let Some(hook) = h.borrow_mut().as_mut() {
            hook(point)
        }
    });
    #[cfg(not(test))]
    let _ = point;
}

/// Dateisystem- und SQLite-Fehler bei der lokalen Prüfung sagen nichts
/// über die Gültigkeit des Archivs aus.
fn content_error(message: &str) -> String {
    match message {
        NEWER_SCHEMA => NEWER,
        STORE_FULL => FULL,
        NO_ACCESS => READONLY,
        STORE_IO | UNAVAILABLE => WRITE_FAILED,
        _ => DAMAGED,
    }
    .into()
}

fn probe_error(failure: ProbeFailure) -> String {
    match failure {
        ProbeFailure::Local(error) => write_error(error),
        ProbeFailure::Check(message) => content_error(&message),
    }
}

/// Übersetzt Dateisystemfehler beim Schreiben in Handlungsanweisungen.
pub(crate) fn write_error(error: std::io::Error) -> String {
    #[cfg(unix)]
    if error.raw_os_error() == Some(28) {
        return FULL.into();
    }
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::FileTooLarge | ErrorKind::QuotaExceeded => FULL.into(),
        ErrorKind::NotFound => MEDIUM.into(),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => READONLY.into(),
        ErrorKind::AlreadyExists => FILE_EXISTS.into(),
        _ => WRITE_FAILED.into(),
    }
}

fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}

/// Entfernt ein Zwischenverzeichnis oder eine Zwischendatei beim Verlassen,
/// auch nach Fehlern oder Panik.
struct Scratch(Option<PathBuf>);
impl Scratch {
    fn keep(mut self) {
        self.0 = None;
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// Neue private Datei (nur Eigentümer), nie eine bestehende.
fn create_private(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn write_private(path: &Path, content: &[u8]) -> Result<(), String> {
    let mut file = create_private(path).map_err(write_error)?;
    file.write_all(content).map_err(write_error)?;
    file.sync_all().map_err(write_error)
}

/// Veröffentlicht `from` unter `to`, ohne ein vorhandenes Ziel zu ersetzen.
fn publish_new(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let c = |p: &Path| {
            CString::new(p.as_os_str().as_bytes())
                .map_err(|_| std::io::Error::from(ErrorKind::InvalidInput))
        };
        let (source, target) = (c(from)?, c(to)?);
        // SAFETY: gültige, nullterminierte Pfade; reiner Systemaufruf.
        let result = unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                source.as_ptr(),
                libc::AT_FDCWD,
                target.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if result == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        // Nur bei fehlender Unterstützung des Dateisystems ausweichen.
        if !matches!(error.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS)) {
            return Err(error);
        }
    }
    if from.is_file() {
        // Harte Verknüpfung scheitert atomar an einem vorhandenen Ziel.
        match fs::hard_link(from, to) {
            Ok(()) => return fs::remove_file(from),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(e),
            Err(_) => {}
        }
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

fn check_password(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(PASSWORD_SHORT.into());
    }
    Ok(())
}

/// Leitet 64 Byte ab: Schlüssel (0..32) und Prüfwert (32..64).
fn derive(
    password: &str,
    salt: &[u8],
    memory: u32,
    passes: u32,
    lanes: u32,
) -> Result<Zeroizing<[u8; 64]>, String> {
    let params = Params::new(memory, passes, lanes, Some(64)).map_err(|_| DAMAGED)?;
    let mut out = Zeroizing::new([0u8; 64]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *out)
        .map_err(|_| DAMAGED)?;
    Ok(out)
}

fn seal(plaintext: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let mut salt = [0u8; SALT];
    OsRng
        .try_fill_bytes(&mut salt)
        .map_err(|_| "Zufallsquelle des Systems nicht verfügbar.")?;
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let derived = derive(password, &salt, MEMORY_KIB, PASSES, LANES)?;
    let mut archive = Vec::with_capacity(HEADER + plaintext.len() + 16);
    archive.extend_from_slice(MAGIC);
    archive.extend_from_slice(&VERSION.to_le_bytes());
    archive.push(KDF_ARGON2ID);
    for value in [MEMORY_KIB, PASSES, LANES] {
        archive.extend_from_slice(&value.to_le_bytes());
    }
    archive.extend_from_slice(&salt);
    archive.extend_from_slice(&nonce);
    archive.extend_from_slice(&derived[32..]);
    debug_assert_eq!(archive.len(), HEADER);
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&derived[..32]));
    let sealed = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &archive,
            },
        )
        .map_err(|_| WRITE_FAILED)?;
    archive.extend_from_slice(&sealed);
    Ok(archive)
}

/// Prüft Kopf, Passwort und Prüfsumme und liefert den Klartext.
fn unseal(archive: &[u8], password: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    if archive.len() < MAGIC.len() || &archive[..MAGIC.len()] != MAGIC {
        return Err(NOT_BACKUP.into());
    }
    if archive.len() < HEADER + 16 {
        return Err(DAMAGED.into());
    }
    let version = u16::from_le_bytes([archive[8], archive[9]]);
    if version > VERSION {
        return Err(NEWER.into());
    }
    if version != VERSION || archive[10] != KDF_ARGON2ID {
        return Err(DAMAGED.into());
    }
    let number = |at: usize| u32::from_le_bytes(archive[at..at + 4].try_into().unwrap_or([0; 4]));
    let (memory, passes, lanes) = (number(11), number(15), number(19));
    if memory > MAX_MEMORY_KIB
        || !(1..=MAX_PASSES).contains(&passes)
        || !(1..=MAX_LANES).contains(&lanes)
    {
        return Err(DAMAGED.into());
    }
    let salt = &archive[23..23 + SALT];
    let nonce = XNonce::from_slice(&archive[23 + SALT..23 + SALT + NONCE]);
    let check = &archive[23 + SALT + NONCE..HEADER];
    let derived = derive(password, salt, memory, passes, lanes)?;
    if derived[32..] != *check {
        return Err(WRONG_PASSWORD.into());
    }
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&derived[..32]));
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &archive[HEADER..],
                aad: &archive[..HEADER],
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| DAMAGED.into())
}

fn pack(summary: &BackupSummary, files: &[(&str, &[u8])]) -> Result<Zeroizing<Vec<u8>>, String> {
    let manifest = Manifest {
        format: VERSION,
        summary: summary.clone(),
        files: files
            .iter()
            .map(|(name, data)| Entry {
                name: (*name).into(),
                size: data.len() as u64,
            })
            .collect(),
    };
    let manifest = serde_json::to_vec(&manifest).map_err(|_| WRITE_FAILED)?;
    let length = u32::try_from(manifest.len()).map_err(|_| WRITE_FAILED)?;
    let total = 4 + manifest.len() + files.iter().map(|(_, d)| d.len()).sum::<usize>();
    // Kein Archiv veröffentlichen, das der Import wegen seiner Größe ablehnt.
    if total as u64 + HEADER as u64 + 16 > MAX_ARCHIVE {
        return Err(TOO_LARGE.into());
    }
    let mut plain = Zeroizing::new(Vec::with_capacity(total));
    plain.extend_from_slice(&length.to_le_bytes());
    plain.extend_from_slice(&manifest);
    for (_, data) in files {
        plain.extend_from_slice(data);
    }
    Ok(plain)
}

/// Zerlegt den Klartext. Es sind genau die beiden Kassendateien zulässig.
/// Dateiname und Inhalt einer Kassendatei im Klartext.
type Files<'a> = Vec<(&'static str, &'a [u8])>;

fn unpack(plain: &[u8]) -> Result<(BackupSummary, Files<'_>), String> {
    let length = plain
        .get(..4)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or(DAMAGED)? as usize;
    let manifest: Manifest = plain
        .get(4..4 + length)
        .and_then(|raw| serde_json::from_slice(raw).ok())
        .ok_or(DAMAGED)?;
    if manifest.format != VERSION
        || manifest.files.len() != FILES.len()
        || manifest
            .summary
            .created_at
            .parse::<jiff::Timestamp>()
            .is_err()
    {
        return Err(DAMAGED.into());
    }
    let mut offset = 4 + length;
    let mut files = Vec::new();
    for (entry, name) in manifest.files.iter().zip(FILES) {
        if entry.name != name {
            return Err(DAMAGED.into());
        }
        let size = usize::try_from(entry.size).map_err(|_| DAMAGED)?;
        let end = offset.checked_add(size).ok_or(DAMAGED)?;
        files.push((name, plain.get(offset..end).ok_or(DAMAGED)?));
        offset = end;
    }
    if offset != plain.len() {
        return Err(DAMAGED.into());
    }
    Ok((manifest.summary, files))
}

fn read_source(source: &Path) -> Result<Vec<u8>, String> {
    let read_error = |e: std::io::Error| -> String {
        if e.kind() == ErrorKind::NotFound {
            SOURCE_MISSING.into()
        } else {
            READ_FAILED.into()
        }
    };
    let file = File::open(source).map_err(read_error)?;
    let metadata = file.metadata().map_err(read_error)?;
    if !metadata.is_file() {
        return Err(NOT_BACKUP.into());
    }
    let size = metadata.len();
    if size > MAX_ARCHIVE {
        return Err(TOO_LARGE.into());
    }
    let mut data = Vec::with_capacity(size as usize);
    file.take(MAX_ARCHIVE + 1)
        .read_to_end(&mut data)
        .map_err(read_error)?;
    if data.len() as u64 != size {
        return Err(DAMAGED.into());
    }
    Ok(data)
}

/// Schreibt die Dateien nach `dir` und prüft sie vollständig wie bei der
/// Sicherung: Integrität, Schema, Journal, Paar und Generation
/// ([`verify_backup`]) sowie die isolierte Probeöffnung ([`probe`]). Die
/// Kurzbeschreibung muss zum Inhalt passen.
fn materialize(
    dir: &Path,
    probe_dir: &Path,
    summary: &BackupSummary,
    files: &[(&str, &[u8])],
) -> Result<(), String> {
    for (name, data) in files {
        write_private(&dir.join(name), data)?;
    }
    let generation = verify_backup(dir).map_err(|e| content_error(&e))?;
    let checked = probe_checked(dir, probe_dir).map_err(probe_error)?;
    fs::remove_dir_all(probe_dir).map_err(write_error)?;
    if generation != summary.generation
        || checked.register_id != summary.register_id
        || checked.last_fiscal_receipt != summary.last_fiscal_receipt
        || checked.sales as u64 != summary.sales_count
        || checked.parked as u64 != summary.parked_count
    {
        return Err(DAMAGED.into());
    }
    Ok(())
}

/// Erstellt eine passwortgeschützte Sicherungsdatei unter `destination`.
///
/// Grundlage ist ein konsistenter Schnappschuss unter der Kassensperre
/// ([`Register::backup`]), der vor dem Verschlüsseln geprüft und isoliert
/// probegeöffnet wird. Die Datei entsteht als private Zwischendatei neben
/// dem Ziel, wird zurückgelesen und entschlüsselt verglichen und erst dann
/// atomar veröffentlicht. Eine vorhandene Datei wird nie überschrieben;
/// Zwischenstände werden bei jedem Fehler entfernt.
pub fn export_protected(
    register: &Register,
    dir: &Path,
    destination: &Path,
    password: &str,
) -> Result<BackupSummary, String> {
    check_password(password)?;
    let name = destination
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(MEDIUM)?;
    let parent = match destination.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    if !parent.is_dir() {
        return Err(MEDIUM.into());
    }
    if fs::symlink_metadata(destination).is_ok() {
        return Err(FILE_EXISTS.into());
    }
    // Nicht gleichzeitig mit der automatischen Sicherung; deren Aufräumen
    // entfernt verwaiste `.neu-*`-Stände eines abgebrochenen Exports.
    let _guard = RUNNING.lock().map_err(|_| WRITE_FAILED)?;
    let now = stamp();
    let root = dir.join("sicherungen");
    private_directory(&root).map_err(write_error)?;
    let stage = root.join(format!(".neu-export-{now}"));
    let stage_guard = Scratch(Some(stage.clone()));
    let generation = register.backup(dir, &stage)?;
    let checked = probe_checked(&stage, &stage.join("probe")).map_err(|failure| match failure {
        ProbeFailure::Local(error) => write_error(error),
        ProbeFailure::Check(message) => message,
    })?;
    let summary = BackupSummary {
        created_at: jiff::Timestamp::now().to_string(),
        generation,
        register_id: checked.register_id,
        last_fiscal_receipt: checked.last_fiscal_receipt,
        sales_count: checked.sales as u64,
        parked_count: checked.parked as u64,
    };
    let mut size = 0;
    for name in FILES {
        size += fs::metadata(stage.join(name)).map_err(write_error)?.len();
        if size > MAX_ARCHIVE {
            return Err(TOO_LARGE.into());
        }
    }
    let mut contents = Vec::new();
    for name in FILES {
        contents.push(Zeroizing::new(
            fs::read(stage.join(name)).map_err(|_| WRITE_FAILED)?,
        ));
    }
    drop(stage_guard);
    let files: Vec<(&str, &[u8])> = FILES
        .iter()
        .zip(&contents)
        .map(|(n, c)| (*n, c.as_slice()))
        .collect();
    let plain = pack(&summary, &files)?;
    drop(contents);
    let archive = seal(&plain, password)?;

    let temp = parent.join(format!(".{name}.{now}.teil"));
    let temp_guard = Scratch(Some(temp.clone()));
    step("archiv-schreiben");
    write_private(&temp, &archive)?;
    drop(archive);
    // Zurücklesen und vollständig entschlüsseln: nur eine lesbare Datei
    // wird veröffentlicht.
    let written = fs::read(&temp).map_err(write_error)?;
    if *unseal(&written, password)? != *plain {
        return Err(WRITE_FAILED.into());
    }
    step("archiv-veroeffentlichen");
    publish_new(&temp, destination).map_err(write_error)?;
    step("archiv-veroeffentlicht");
    temp_guard.keep();
    sync_dir(&parent).map_err(|_| WRITE_FAILED)?;
    Ok(summary)
}

/// Prüft eine Sicherungsdatei vollständig, ohne etwas wiederherzustellen.
///
/// Entschlüsselt, prüft beide Datenbanken und öffnet sie isoliert zur Probe
/// in einem privaten temporären Verzeichnis, das danach entfernt wird.
pub fn inspect_protected(source: &Path, password: &str) -> Result<BackupSummary, String> {
    let archive = read_source(source)?;
    let plain = unseal(&archive, password)?;
    drop(archive);
    let (summary, files) = unpack(&plain)?;
    let work = std::env::temp_dir().join(format!(
        "imbuss-pruefung-{}-{}",
        std::process::id(),
        stamp()
    ));
    if fs::symlink_metadata(&work).is_ok() {
        return Err(WRITE_FAILED.into());
    }
    let _guard = Scratch(Some(work.clone()));
    private_directory(&work).map_err(write_error)?;
    let data = work.join("daten");
    private_directory(&data).map_err(write_error)?;
    materialize(&data, &work.join("probe"), &summary, &files)?;
    Ok(summary)
}

/// Stellt eine Sicherungsdatei in das neue, noch nicht vorhandene
/// Verzeichnis `target` wieder her.
///
/// Der Inhalt wird in einem privaten Zwischenverzeichnis neben dem Ziel
/// vollständig geprüft und erst dann atomar unter `target` veröffentlicht.
/// Es entstehen nur die beiden Datenbanken: keine produktive Freigabe, kein
/// Kontrollstand. Ein Stand mit RKSV-Belegen verlangt beim ersten Start den
/// Kontinuitätsnachweis ([`Register::accept_restore`]).
pub fn restore_protected(
    source: &Path,
    target: &Path,
    password: &str,
) -> Result<BackupSummary, String> {
    if fs::symlink_metadata(target).is_ok() {
        return Err(DIR_EXISTS.into());
    }
    let name = target.file_name().and_then(|n| n.to_str()).ok_or(MEDIUM)?;
    let parent = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    if !parent.is_dir() {
        return Err(MEDIUM.into());
    }
    let archive = read_source(source)?;
    let plain = unseal(&archive, password)?;
    drop(archive);
    let (summary, files) = unpack(&plain)?;
    let stage = parent.join(format!(".{name}.wiederherstellung-{}", stamp()));
    let guard = Scratch(Some(stage.clone()));
    fs::create_dir(&stage).map_err(write_error)?;
    private_directory(&stage).map_err(write_error)?;
    let probe_dir = parent.join(format!(".{name}.probe-{}", stamp()));
    let _probe_guard = Scratch(Some(probe_dir.clone()));
    step("wiederherstellung-schreiben");
    materialize(&stage, &probe_dir, &summary, &files)?;
    sync_dir(&stage).map_err(|_| WRITE_FAILED)?;
    step("wiederherstellung-veroeffentlichen");
    publish_new(&stage, target).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => DIR_EXISTS.to_string(),
        _ => write_error(e),
    })?;
    step("wiederherstellung-veroeffentlicht");
    guard.keep();
    sync_dir(&parent).map_err(|_| WRITE_FAILED)?;
    Ok(summary)
}

#[cfg(test)]
#[path = "protected_tests.rs"]
mod tests;
