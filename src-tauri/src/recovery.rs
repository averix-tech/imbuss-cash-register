//! Der Import ersetzt nie einzelne Live-Dateien. Die Umbenennung des
//! geprüften Verzeichnisses ist der einzige Umschaltpunkt.
use crate::{
    backup::{self, BackupSummary},
    checkout::{self, Continuity, ContinuityEvidence, Register, UNAVAILABLE},
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::{Manager, State};
use zeroize::Zeroizing;

const ACTIVE: &str = "Bestand";
const MARKER: &str = "register.restored";
const MISSING: &str = "Der wiederhergestellte Bestand fehlt oder ist unvollständig. Datenordner und Laufwerk prüfen. Keine neue Kasse anlegen.";
const CHECK: &str =
    "Übernahme unterbrochen. Kasse neu starten und Datenstand prüfen. Bis dahin nicht kassieren.";

pub fn active_dir(root: PathBuf) -> Result<PathBuf, String> {
    let dir = root.join(ACTIVE);
    let marker = root.join(MARKER);
    let activated = marker.try_exists().map_err(|_| UNAVAILABLE)?;
    if !dir.try_exists().map_err(|_| UNAVAILABLE)? {
        return if activated {
            Err(MISSING.into())
        } else {
            Ok(root)
        };
    }
    for file in ["register.initialized", "demo.sqlite3", "checkout.sqlite3"] {
        if !dir.join(file).is_file() {
            return Err(MISSING.into());
        }
    }
    // Ein Abbruch unmittelbar nach dem Umbenennen wird hier abgeschlossen.
    // Fehlt später das gesamte Verzeichnis, niemals auf die leere Kasse zurückfallen.
    if !activated {
        // Nur eine von dieser Installation vorbereitete Übernahme darf
        // den regulären Pfad verdrängen, kein fremder Unterordner.
        let origin = fs::read(dir.join("register.origin")).map_err(|_| MISSING)?;
        if origin.is_empty()
            || origin != fs::read(root.join("register.control")).map_err(|_| MISSING)?
        {
            return Err(MISSING.into());
        }
        fs::File::create_new(marker)
            .and_then(|f| f.sync_all())
            .map_err(|_| CHECK)?;
        #[cfg(unix)]
        fs::File::open(&root)
            .and_then(|f| f.sync_all())
            .map_err(|_| CHECK)?;
    }
    Ok(dir)
}

pub(crate) fn install(
    register: &Register,
    root: &Path,
    source: &Path,
    password: &str,
    expected: &BackupSummary,
) -> Result<BackupSummary, String> {
    let target = root.join(ACTIVE);
    if active_dir(root.to_owned())? != root {
        return Err(checkout::NOT_EMPTY.into());
    }
    let stage = root.join(format!(
        ".import-{}",
        jiff::Timestamp::now().as_nanosecond()
    ));
    let summary = backup::restore_protected(source, &stage, password)?;
    let result = (|| {
        if &summary != expected {
            return Err(
                "Die Datei hat sich seit der Prüfung geändert. Sicherung erneut prüfen.".into(),
            );
        }
        register.install_clean(root, &stage, &target)?;
        active_dir(root.to_owned())?;
        Ok(summary)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}

#[tauri::command(async)]
pub fn export_protected(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    destination: PathBuf,
    password: String,
) -> Result<BackupSummary, String> {
    if !destination.is_absolute() {
        return Err(
            "Vollständigen Zielpfad mit Laufwerk oder ab dem Stammverzeichnis angeben.".into(),
        );
    }
    backup::export_protected(
        &register,
        &super::data_dir(&app)?,
        &destination,
        &Zeroizing::new(password),
    )
}

#[tauri::command(async)]
pub fn inspect_protected(source: PathBuf, password: String) -> Result<BackupSummary, String> {
    backup::inspect_protected(&source, &Zeroizing::new(password))
}

#[tauri::command(async)]
pub fn restore_protected(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    source: PathBuf,
    password: String,
    expected: BackupSummary,
) -> Result<BackupSummary, String> {
    let root = app.path().app_local_data_dir().map_err(|_| UNAVAILABLE)?;
    install(
        &register,
        &root,
        &source,
        &Zeroizing::new(password),
        &expected,
    )
}

#[tauri::command(async)]
pub fn continuity(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<Continuity, String> {
    let dir = super::data_dir(&app)?;
    register.recover(&dir)?;
    register.continuity(&dir)
}

#[tauri::command(async)]
pub fn accept_restore(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    evidence: ContinuityEvidence,
) -> Result<Continuity, String> {
    register.accept_restore(&super::data_dir(&app)?, evidence)
}
