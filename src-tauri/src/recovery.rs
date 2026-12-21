//! Der Import ersetzt nie einzelne Live-Dateien. Die Umbenennung des
//! geprüften Verzeichnisses ist der einzige Umschaltpunkt.
use crate::{
    backup::{self, BackupSummary},
    checkout::{self, Continuity, ContinuityEvidence, Register, UNAVAILABLE},
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tauri::{Manager, State};
use zeroize::Zeroizing;

const ACTIVE: &str = "Bestand";
const MARKER: &str = "register.restored";
const MISSING: &str = "Der wiederhergestellte Bestand fehlt oder ist unvollständig. Datenordner und Laufwerk prüfen. Keine neue Kasse anlegen.";
pub(crate) const CHECK: &str =
    "Übernahme unterbrochen. Kasse neu starten und Datenstand prüfen. Bis dahin nicht kassieren.";

// Alle entschlüsselten Zwischendaten eines Imports liegen unter genau
// einem privaten Ordner. Erst nach dauerhaftem Eigentumsvermerk darf
// restore_protected darin seine Kopien und die Probeöffnung anlegen.
const OWNER: &str = ".imbuss-uebernahme";
// Das Format bleibt stabil, damit auch abgebrochene Importe älterer Versionen erkannt werden.
const SIGN: &[u8] = b"Imbuss-bude import v1\n";
pub(crate) struct ImportWorkspace(PathBuf);

impl ImportWorkspace {
    // Aufruf unter Prozess- und Kassensperre nach der Leerstandsprüfung.
    pub fn create(root: &Path) -> Result<Self, String> {
        cleanup_imports(root)?;
        let dir = root.join(format!(
            ".import-{}",
            jiff::Timestamp::now().as_nanosecond()
        ));
        fs::create_dir(&dir).map_err(backup::write_error)?;
        let workspace = Self(dir);
        checkout::private_directory(&workspace.0).map_err(backup::write_error)?;
        let mut file =
            fs::File::create_new(workspace.0.join(OWNER)).map_err(backup::write_error)?;
        file.write_all(SIGN)
            .and_then(|_| file.sync_all())
            .map_err(backup::write_error)?;
        #[cfg(unix)]
        for path in [root, &workspace.0] {
            fs::File::open(path)
                .and_then(|d| d.sync_all())
                .map_err(backup::write_error)?;
        }
        Ok(workspace)
    }
    pub fn staging_path(&self) -> PathBuf {
        self.0.join("daten")
    }
}

impl Drop for ImportWorkspace {
    fn drop(&mut self) {
        let _ = remove_workspace(&self.0);
    }
}

// Den Vermerk zuletzt entfernen, damit auch eine unterbrochene Bereinigung
// wiederaufnehmbar bleibt. Links und unbekannte Einträge nicht anfassen.
fn remove_workspace(dir: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == OWNER {
            continue;
        }
        let known = name == "daten"
            || [".daten.wiederherstellung-", ".daten.probe-"]
                .iter()
                .any(|prefix| {
                    name.strip_prefix(prefix)
                        .is_some_and(|id| id.parse::<u128>().is_ok())
                });
        if !known || !entry.file_type()?.is_dir() {
            return Ok(());
        }
        fs::remove_dir_all(entry.path())?;
    }
    if dir.join(OWNER).try_exists()? {
        fs::remove_file(dir.join(OWNER))?;
    }
    fs::remove_dir(dir)
}

pub(crate) fn cleanup_imports(root: &Path) -> Result<(), String> {
    for entry in fs::read_dir(root).map_err(|_| UNAVAILABLE)? {
        let entry = entry.map_err(|_| UNAVAILABLE)?;
        if !entry
            .file_name()
            .to_string_lossy()
            .strip_prefix(".import-")
            .is_some_and(|id| id.parse::<u128>().is_ok())
            || !entry.file_type().map_err(|_| UNAVAILABLE)?.is_dir()
        {
            continue;
        }
        let marker = entry.path().join(OWNER);
        if !marker
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == SIGN.len() as u64)
            || fs::read(marker).map_err(|_| CHECK)? != SIGN
        {
            continue;
        }
        remove_workspace(&entry.path()).map_err(|_| CHECK)?;
    }
    Ok(())
}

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
        // Nach der Umschaltung kann der alte Prozess hier nur noch den
        // leeren, markierten Arbeitsordner hinterlassen haben.
        cleanup_imports(&root)?;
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
    register.install_clean(root, &target, |stage| {
        let summary = backup::restore_protected(source, stage, password)?;
        if &summary != expected {
            return Err(
                "Die Datei hat sich seit der Prüfung geändert. Sicherung erneut prüfen.".into(),
            );
        }
        Ok(())
    })?;
    active_dir(root.to_owned())?;
    Ok(expected.clone())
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

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Startup {
    Normal(Continuity),
    Review {
        mode: &'static str,
        review: Box<checkout::LegacyReview>,
    },
}

#[tauri::command(async)]
pub fn continuity(app: tauri::AppHandle, register: State<'_, Register>) -> Result<Startup, String> {
    let dir = super::data_dir(&app)?;
    match register.recover(&dir) {
        Ok(_) => register.continuity(&dir).map(Startup::Normal),
        Err(error) if error == checkout::LEGACY_REVIEW => Ok(Startup::Review {
            mode: "legacy",
            review: Box::new(register.legacy_review(&dir)?),
        }),
        Err(error) => Err(error),
    }
}

#[tauri::command(async)]
pub fn approve_legacy(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    review: checkout::LegacyReview,
) -> Result<Continuity, String> {
    let dir = super::data_dir(&app)?;
    register.approve_legacy(&dir, &review)?;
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
