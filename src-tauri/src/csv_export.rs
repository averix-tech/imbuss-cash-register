//! Schreibt Tagesberichte als CSV-Datei in den privaten Exportordner.
//!
//! Der Dateiname enthält die Berichtsart und das Datum. Dieses wird
//! vollständig geprüft, daher kann kein Pfadbestandteil eingeschleust werden.
//! Vorhandene Dateien und Links werden nie überschrieben oder verfolgt
//! (`create_new`), sondern mit `-1` bis `-9999` ausgewichen. Eine nicht
//! vollständig gespeicherte Datei wird wieder entfernt.
use crate::checkout::private_directory;
use crate::store::vienna_day_bounds;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

const INVALID_NAME: &str = "Ungültiger Dateiname.";
const NO_DIRECTORY: &str = "Exportordner konnte nicht angelegt werden.";
const NOT_CREATED: &str = "CSV-Datei konnte nicht angelegt werden.";
const INCOMPLETE: &str = "CSV konnte nicht vollständig gespeichert werden. Speicherplatz prüfen.";
const EXHAUSTED: &str = "Bitte ältere Tagesberichte aus dem Exportordner verschieben.";
const MAX_SUFFIX: u32 = 9999;

/// Speichert `content` als neue Datei in `dir` und liefert ihren Pfad.
pub fn write_report(dir: &Path, filename: &str, content: &str) -> Result<PathBuf, String> {
    write_with(dir, filename, content, |file, bytes| {
        file.write_all(bytes)?;
        file.sync_all()
    })
}

fn write_with(
    dir: &Path,
    filename: &str,
    content: &str,
    write: impl Fn(&mut File, &[u8]) -> io::Result<()>,
) -> Result<PathBuf, String> {
    let prefix = if filename.starts_with("kassenbericht-") {
        "kassenbericht-"
    } else if filename.starts_with("arbeitszeit-") {
        "arbeitszeit-"
    } else {
        "tagesbericht-"
    };
    let date = filename
        .strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(".csv"))
        .ok_or(INVALID_NAME)?;
    if prefix == "kassenbericht-" {
        let (from, to) = date.split_once("_").ok_or(INVALID_NAME)?;
        if from > to {
            return Err(INVALID_NAME.into());
        }
        vienna_day_bounds(from).map_err(|_| INVALID_NAME)?;
        vienna_day_bounds(to).map_err(|_| INVALID_NAME)?;
    } else {
        vienna_day_bounds(date).map_err(|_| INVALID_NAME)?;
    }
    private_directory(dir).map_err(|_| NO_DIRECTORY)?;
    for i in 0..=MAX_SUFFIX {
        let path = if i == 0 {
            dir.join(format!("{prefix}{date}.csv"))
        } else {
            dir.join(format!("{prefix}{date}-{i}.csv"))
        };
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(NOT_CREATED.into()),
        };
        if write(&mut file, content.as_bytes()).is_err() {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(INCOMPLETE.into());
        }
        // Verzeichniseintrag ebenfalls dauerhaft machen (bestmöglich).
        #[cfg(unix)]
        let _ = File::open(dir).and_then(|d| d.sync_all());
        return Ok(path);
    }
    Err(EXHAUSTED.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    const NAME: &str = "tagesbericht-2026-12-19.csv";

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "imbuss-csv-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn exports(&self) -> PathBuf {
            self.0.join("Exporte")
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
            }
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn writes_private_complete_file() {
        let temp = Temp::new();
        let path = write_report(&temp.exports(), NAME, "Datum;Summe\n2026-12-19;4,90\n").unwrap();
        assert_eq!(path, temp.exports().join(NAME));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "Datum;Summe\n2026-12-19;4,90\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&path), 0o600);
            assert_eq!(mode(&temp.exports()), 0o700);
        }
    }

    #[test]
    fn rejects_hostile_and_invalid_names_without_touching_disk() {
        let temp = Temp::new();
        for name in [
            "",
            "bericht.csv",
            "tagesbericht-.csv",
            "tagesbericht-2026-12-19",
            "tagesbericht-2026-12-19.CSV",
            "tagesbericht-2026-12-19.csv.exe",
            "tagesbericht-2026-02-30.csv",
            "tagesbericht-2026-13-01.csv",
            "tagesbericht-1969-12-31.csv",
            "tagesbericht-26-12-19.csv",
            "tagesbericht-2026-12-19\n.csv",
            "tagesbericht-2026-12-19/../../x.csv",
            "tagesbericht-../../etc/passwd.csv",
            "../tagesbericht-2026-12-19.csv",
            "/tmp/tagesbericht-2026-12-19.csv",
            "tagesbericht-2026-12-19\\..\\x.csv",
            "tagesbericht-2026-12-19\0.csv",
            "tagesbericht-２０２６-12-19.csv",
        ] {
            assert_eq!(
                write_report(&temp.exports(), name, "x").unwrap_err(),
                INVALID_NAME,
                "{name:?}"
            );
        }
        assert!(!temp.exports().exists());
        assert_eq!(files(&temp.0), Vec::<String>::new());
    }

    #[test]
    fn collisions_never_overwrite_or_follow_links() {
        let temp = Temp::new();
        let dir = temp.exports();
        private_directory(&dir).unwrap();
        fs::write(dir.join(NAME), "alt").unwrap();
        let outside = temp.0.join("fremd.txt");
        fs::write(&outside, "fremd").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, dir.join("tagesbericht-2026-12-19-1.csv")).unwrap();
        #[cfg(not(unix))]
        fs::write(dir.join("tagesbericht-2026-12-19-1.csv"), "fremd").unwrap();
        let second = write_report(&dir, NAME, "neu").unwrap();
        assert_eq!(second, dir.join("tagesbericht-2026-12-19-2.csv"));
        let third = write_report(&dir, NAME, "neuer").unwrap();
        assert_eq!(third, dir.join("tagesbericht-2026-12-19-3.csv"));
        assert_eq!(fs::read_to_string(dir.join(NAME)).unwrap(), "alt");
        assert_eq!(fs::read_to_string(&outside).unwrap(), "fremd");
        assert_eq!(fs::read_to_string(second).unwrap(), "neu");
        assert_eq!(fs::read_to_string(third).unwrap(), "neuer");
    }

    #[test]
    fn all_names_taken_is_reported() {
        let temp = Temp::new();
        let dir = temp.exports();
        private_directory(&dir).unwrap();
        File::create(dir.join(NAME)).unwrap();
        for i in 1..=MAX_SUFFIX {
            File::create(dir.join(format!("tagesbericht-2026-12-19-{i}.csv"))).unwrap();
        }
        assert_eq!(write_report(&dir, NAME, "x").unwrap_err(), EXHAUSTED);
        assert_eq!(files(&dir).len(), MAX_SUFFIX as usize + 1);
    }

    #[cfg(unix)]
    #[test]
    fn unusable_export_directory_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        // Exportordner ist eine Datei oder ein Link: nie verfolgen.
        let temp = Temp::new();
        fs::write(temp.exports(), "keine Mappe").unwrap();
        assert_eq!(
            write_report(&temp.exports(), NAME, "x").unwrap_err(),
            NO_DIRECTORY
        );
        let temp = Temp::new();
        let target = temp.0.join("ziel");
        fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, temp.exports()).unwrap();
        assert_eq!(
            write_report(&temp.exports(), NAME, "x").unwrap_err(),
            NO_DIRECTORY
        );
        assert_eq!(files(&target), Vec::<String>::new());
        // Ohne Schreibrecht im Datenordner entsteht nichts.
        let temp = Temp::new();
        fs::set_permissions(&temp.0, fs::Permissions::from_mode(0o500)).unwrap();
        if fs::write(temp.0.join("probe"), "x").is_ok() {
            // Als root greifen Dateirechte nicht; dieser Teil ist dann nicht prüfbar.
            return;
        }
        assert_eq!(
            write_report(&temp.exports(), NAME, "x").unwrap_err(),
            NO_DIRECTORY
        );
        assert!(!temp.exports().exists());
    }

    #[test]
    fn failed_write_removes_incomplete_file() {
        let temp = Temp::new();
        let dir = temp.exports();
        let error = write_with(&dir, NAME, "Datum;Summe\n", |file, bytes| {
            file.write_all(&bytes[..4])?;
            Err(io::Error::new(ErrorKind::StorageFull, "voll"))
        })
        .unwrap_err();
        assert_eq!(error, INCOMPLETE);
        assert_eq!(files(&dir), Vec::<String>::new());
        // Danach wird wieder der eigentliche Name verwendet.
        assert_eq!(write_report(&dir, NAME, "ok").unwrap(), dir.join(NAME));
    }

    /// Echter Schreibfehler durch ein Dateigrößenlimit im Kindprozess.
    #[cfg(target_os = "linux")]
    #[test]
    fn file_size_limit_leaves_no_partial_file() {
        const TEST: &str = "csv_export::tests::file_size_limit_leaves_no_partial_file";
        if let Ok(dir) = std::env::var("IMBUSS_CSV_DIR") {
            // SAFETY: Nur in diesem Kindprozess; Schreibfehler statt Signal.
            unsafe {
                libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
                let mut limit = std::mem::zeroed::<libc::rlimit>();
                assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut limit), 0);
                limit.rlim_cur = 64;
                assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &limit), 0);
            }
            let outcome = write_report(Path::new(&dir), NAME, &"x;1\n".repeat(1000));
            println!("IMBUSS-CSV {outcome:?}");
            return;
        }
        let temp = Temp::new();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([TEST, "--exact", "--nocapture", "--test-threads=1"])
            .env("IMBUSS_CSV_DIR", temp.exports())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        assert!(
            stdout.contains(&format!("IMBUSS-CSV Err({INCOMPLETE:?})")),
            "{stdout}"
        );
        assert_eq!(files(&temp.exports()), Vec::<String>::new());
    }
}
