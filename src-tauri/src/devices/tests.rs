use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;

/// Attrappe für die Druckwarteschlange: zeichnet jede Übergabe und Löschung auf.
struct FakeSpooler {
    printers: Result<Vec<String>, DeviceError>,
    state: PrinterState,
    accept: bool,
    /// Antworten auf aufeinanderfolgende Statusabfragen, danach `Pending`.
    jobs: RefCell<VecDeque<JobState>>,
    cancel_ok: bool,
    /// Antwort auf Statusabfragen nach einem gescheiterten Löschen.
    after_cancel: Option<Result<JobState, DeviceError>>,
    submitted: RefCell<Vec<(String, String, Vec<u8>)>>,
    cancelled: RefCell<Vec<u32>>,
}

impl FakeSpooler {
    fn ready() -> Self {
        Self {
            printers: Ok(vec![
                "EPSON TM-T20III Receipt".into(),
                "Microsoft Print to PDF".into(),
            ]),
            state: PrinterState::Ready,
            accept: true,
            jobs: RefCell::new(VecDeque::from([JobState::Pending, JobState::Delivered])),
            cancel_ok: true,
            after_cancel: None,
            submitted: RefCell::default(),
            cancelled: RefCell::default(),
        }
    }

    fn answers(self, states: &[JobState]) -> Self {
        *self.jobs.borrow_mut() = states.iter().copied().collect();
        self
    }

    fn sent(&self) -> usize {
        self.submitted.borrow().len()
    }
}

impl Transport for FakeSpooler {
    fn printers(&self) -> Result<Vec<String>, DeviceError> {
        self.printers.clone()
    }
    fn state(&self, _: &str) -> Result<PrinterState, DeviceError> {
        Ok(self.state)
    }
    fn submit(&self, printer: &str, document: &str, data: &[u8]) -> Result<u32, DeviceError> {
        if !self.accept {
            return Err(DeviceError::Rejected(printer.into()));
        }
        let mut submitted = self.submitted.borrow_mut();
        submitted.push((printer.into(), document.into(), data.to_vec()));
        Ok(submitted.len() as u32)
    }
    fn job(&self, _: &str, _: u32) -> Result<JobState, DeviceError> {
        if !self.cancelled.borrow().is_empty() {
            if let Some(answer) = &self.after_cancel {
                return answer.clone();
            }
        }
        Ok(self
            .jobs
            .borrow_mut()
            .pop_front()
            .unwrap_or(JobState::Pending))
    }
    fn cancel(&self, _: &str, job: u32) -> Result<(), DeviceError> {
        self.cancelled.borrow_mut().push(job);
        if self.cancel_ok {
            Ok(())
        } else {
            Err(DeviceError::System("test".into()))
        }
    }
}

const PRINTER: &str = "EPSON TM-T20III Receipt";
const QUICK: Patience = Patience {
    checks: 5,
    interval: Duration::ZERO,
};

fn configured(drawer: bool) -> DeviceConfig {
    DeviceConfig {
        printer: Some(PRINTER.into()),
        drawer_enabled: drawer,
    }
}

fn station<'a>(spooler: &'a FakeSpooler, lock: &'a AtomicBool) -> Station<'a> {
    Station {
        transport: spooler,
        patience: QUICK,
        lock,
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "imbuss-devices-{name}-{}-{}",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn config_defaults_to_no_printer_and_drawer_off() {
    let dir = TempDir::new("default");
    let config = load_config(&dir.0).unwrap();
    assert_eq!(
        config,
        DeviceConfig {
            printer: None,
            drawer_enabled: false
        }
    );
}

#[test]
fn config_round_trips_as_camel_case() {
    let dir = TempDir::new("roundtrip");
    store_config(&dir.0, &configured(true)).unwrap();
    assert_eq!(load_config(&dir.0).unwrap(), configured(true));
    let raw: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.0.join(CONFIG_FILE)).unwrap()).unwrap();
    assert_eq!(
        raw,
        serde_json::json!({ "printer": PRINTER, "drawerEnabled": true })
    );
    assert!(!dir.0.join(CONFIG_TEMP).exists());

    let ipc: DeviceConfig =
        serde_json::from_str(r#"{"printer":null,"drawerEnabled":false}"#).unwrap();
    assert_eq!(ipc, DeviceConfig::default());
    assert!(serde_json::from_str::<DeviceConfig>(
        r#"{"printer":null,"drawerEnabled":false,"pulse":9}"#
    )
    .is_err());
}

#[test]
fn config_rejects_invalid_values_and_keeps_previous() {
    let dir = TempDir::new("invalid");
    store_config(&dir.0, &configured(false)).unwrap();
    for bad in [
        DeviceConfig {
            printer: None,
            drawer_enabled: true,
        },
        DeviceConfig {
            printer: Some("   ".into()),
            drawer_enabled: false,
        },
        DeviceConfig {
            printer: Some("Drucker\u{1b}p".into()),
            drawer_enabled: false,
        },
        DeviceConfig {
            printer: Some("x".repeat(MAX_PRINTER_NAME + 1)),
            drawer_enabled: false,
        },
    ] {
        assert!(store_config(&dir.0, &bad).is_err(), "{bad:?}");
    }
    assert_eq!(load_config(&dir.0).unwrap(), configured(false));
}

#[test]
fn damaged_config_falls_back_to_safe_default() {
    let dir = TempDir::new("damaged");
    fs::create_dir_all(&dir.0).unwrap();
    fs::write(dir.0.join(CONFIG_FILE), b"{\"printer\": \"A\", \"drawerEn").unwrap();
    assert_eq!(load_config(&dir.0).unwrap(), DeviceConfig::default());
    fs::write(
        dir.0.join(CONFIG_FILE),
        br#"{"printer":null,"drawerEnabled":true}"#,
    )
    .unwrap();
    assert_eq!(load_config(&dir.0).unwrap(), DeviceConfig::default());
}

#[test]
fn config_lives_only_in_its_own_file() {
    let dir = TempDir::new("separate");
    store_config(&dir.0, &configured(true)).unwrap();
    let names: Vec<_> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, vec![CONFIG_FILE.to_string()]);
}

#[test]
fn printers_are_sorted_and_unique() {
    let mut spooler = FakeSpooler::ready();
    spooler.printers = Ok(vec!["b".into(), "A".into(), "b".into(), " ".into()]);
    assert_eq!(
        printers(&spooler).unwrap(),
        vec!["A".to_string(), "b".to_string()]
    );
}

#[test]
fn unsupported_platform_reports_german_error() {
    let lock = AtomicBool::new(false);
    let message = printers(&Unsupported).unwrap_err();
    assert!(message.contains("nur unter Windows"), "{message}");
    let station = Station {
        transport: &Unsupported,
        patience: QUICK,
        lock: &lock,
    };
    assert!(station
        .print_test(&configured(false), "t")
        .unwrap_err()
        .contains("nur unter Windows"));
}

#[test]
fn test_print_sends_exactly_one_marked_ticket() {
    let spooler = FakeSpooler::ready();
    let lock = AtomicBool::new(false);
    station(&spooler, &lock)
        .print_test(&configured(true), "20.12.2026 10:00:00")
        .unwrap();
    let submitted = spooler.submitted.borrow();
    assert_eq!(submitted.len(), 1);
    let (printer, document, data) = &submitted[0];
    assert_eq!(printer, PRINTER);
    assert_eq!(document, "Imbuss Gerätetest");
    assert!(contains(data, &escpos::text("GERÄTETEST")));
    assert!(contains(data, b"KEIN BELEG"));
    assert!(contains(data, &escpos::text("UNVERKÄUFLICH")));
    assert!(contains(data, b"Kein Verkauf, keine Zahlung, kein Umsatz"));
    let mut store = vec![0x1D, 0x28, 0x6B];
    store.extend_from_slice(&((escpos::QR_CONTENT.len() + 3) as u16).to_le_bytes());
    store.extend_from_slice(&[0x31, 0x50, 0x30]);
    store.extend_from_slice(escpos::QR_CONTENT);
    assert!(contains(data, &store));
    assert!(contains(
        data,
        &[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x51, 0x30]
    ));
    assert!(data.ends_with(&[0x1D, 0x56, 0x42, 0x00]));
    // Kein Ladenimpuls im Testbon, auch nicht bei aktivierter Lade.
    assert!(!contains(data, &[0x1B, 0x70]));
    assert!(!contains(data, &[0x10, 0x14]));
    assert!(spooler.cancelled.borrow().is_empty());
    assert!(!lock.load(Ordering::Acquire));
}

#[test]
fn ticket_text_is_sanitized_and_fits_paper() {
    let data = escpos::test_ticket("Böser\u{1b}p\u{0}\u{19}Name€", "t");
    assert!(!contains(&data, &[0x1B, 0x70]));
    assert!(contains(
        &data,
        &[b'B', 0xF6, b's', b'e', b'r', b'p', b'N', b'a', b'm', b'e', 0x80]
    ));
    let long = escpos::test_ticket(&"W".repeat(200), "t");
    assert!(!contains(&long, &[b'W'; escpos::COLUMNS]));
    assert_eq!(
        escpos::text("ÄÖÜäöüß"),
        vec![0xC4, 0xD6, 0xDC, 0xE4, 0xF6, 0xFC, 0xDF]
    );
    assert_eq!(escpos::text("✓"), b"?".to_vec());
}

#[test]
fn drawer_needs_explicit_activation() {
    let spooler = FakeSpooler::ready();
    let lock = AtomicBool::new(false);
    let station = station(&spooler, &lock);
    let message = station.kick_drawer(&configured(false)).unwrap_err();
    assert!(message.contains("nicht eingerichtet"), "{message}");
    assert!(station.kick_drawer(&DeviceConfig::default()).is_err());
    assert_eq!(spooler.sent(), 0);
}

#[test]
fn drawer_sends_only_the_fixed_pulse_once() {
    let spooler = FakeSpooler::ready();
    let lock = AtomicBool::new(false);
    station(&spooler, &lock)
        .kick_drawer(&configured(true))
        .unwrap();
    let submitted = spooler.submitted.borrow();
    assert_eq!(submitted.len(), 1);
    assert_eq!(submitted[0].1, "Imbuss Kassenlade");
    assert_eq!(submitted[0].2, vec![0x1B, 0x70, 0x00, 0x19, 0xFA]);
}

#[test]
fn missing_printer_and_device_states_stop_before_sending() {
    let lock = AtomicBool::new(false);
    let mut missing = FakeSpooler::ready();
    missing.printers = Ok(vec!["Microsoft Print to PDF".into()]);
    let message = station(&missing, &lock)
        .print_test(&configured(false), "t")
        .unwrap_err();
    assert!(message.contains("nicht eingerichtet"), "{message}");
    assert_eq!(missing.sent(), 0);

    for (state, expected) in [
        (PrinterState::Offline, "nicht erreichbar"),
        (PrinterState::PaperOut, "Papiermangel"),
        (PrinterState::Fault, "Störung"),
        (PrinterState::Paused, "angehalten"),
        (PrinterState::Queued(2), "warten noch Aufträge"),
    ] {
        let mut spooler = FakeSpooler::ready();
        spooler.state = state;
        let station = station(&spooler, &lock);
        let message = station.print_test(&configured(true), "t").unwrap_err();
        assert!(message.contains(expected), "{state:?}: {message}");
        let message = station.kick_drawer(&configured(true)).unwrap_err();
        assert!(message.contains(expected), "{state:?}: {message}");
        assert_eq!(spooler.sent(), 0, "{state:?}");
    }
}

#[test]
fn no_printer_selected_is_reported() {
    let spooler = FakeSpooler::ready();
    let lock = AtomicBool::new(false);
    let message = station(&spooler, &lock)
        .print_test(&DeviceConfig::default(), "t")
        .unwrap_err();
    assert!(message.contains("Kein Bondrucker gewählt"), "{message}");
}

#[test]
fn rejected_job_is_not_retried() {
    let mut spooler = FakeSpooler::ready();
    spooler.accept = false;
    let lock = AtomicBool::new(false);
    let message = station(&spooler, &lock)
        .print_test(&configured(false), "t")
        .unwrap_err();
    assert!(message.contains("nicht angenommen"), "{message}");
    assert_eq!(spooler.sent(), 0);
}

#[test]
fn failed_job_is_discarded_and_never_resent() {
    for (failure, expected) in [
        (Failure::PaperOut, "Papiermangel"),
        (Failure::Offline, "nicht erreichbar"),
        (Failure::Fault, "Störung"),
    ] {
        let spooler = FakeSpooler::ready().answers(&[JobState::Pending, JobState::Failed(failure)]);
        let lock = AtomicBool::new(false);
        let message = station(&spooler, &lock)
            .kick_drawer(&configured(true))
            .unwrap_err();
        assert!(message.contains(expected), "{message}");
        assert!(
            message.contains("verworfen. Gerät und Warteschlange"),
            "{message}"
        );
        assert_eq!(spooler.sent(), 1);
        assert_eq!(*spooler.cancelled.borrow(), vec![1]);
    }
}

#[test]
fn job_that_never_leaves_the_queue_is_deleted() {
    let spooler = FakeSpooler::ready().answers(&[]);
    let lock = AtomicBool::new(false);
    let message = station(&spooler, &lock)
        .kick_drawer(&configured(true))
        .unwrap_err();
    assert!(message.contains("nicht rechtzeitig"), "{message}");
    assert_eq!(spooler.sent(), 1);
    assert_eq!(*spooler.cancelled.borrow(), vec![1]);
}

#[test]
fn job_that_cannot_be_deleted_is_reported_as_stuck() {
    let mut spooler = FakeSpooler::ready().answers(&[JobState::Failed(Failure::Offline)]);
    spooler.cancel_ok = false;
    let lock = AtomicBool::new(false);
    let message = station(&spooler, &lock)
        .print_test(&configured(false), "t")
        .unwrap_err();
    assert!(message.contains("hängt noch"), "{message}");
    assert_eq!(spooler.sent(), 1);
}

#[test]
fn explicit_retry_after_paper_out_prints_exactly_once_more() {
    let spooler = FakeSpooler::ready().answers(&[JobState::Failed(Failure::PaperOut)]);
    let lock = AtomicBool::new(false);
    let station = station(&spooler, &lock);
    assert!(station.print_test(&configured(false), "t").is_err());
    assert_eq!(spooler.sent(), 1);
    // Papier eingelegt, Personal löst bewusst erneut aus.
    *spooler.jobs.borrow_mut() = VecDeque::from([JobState::Delivered]);
    station.print_test(&configured(false), "t").unwrap();
    assert_eq!(spooler.sent(), 2);
    assert_eq!(*spooler.cancelled.borrow(), vec![1]);
}

#[test]
fn concurrent_request_is_refused_instead_of_queued() {
    let spooler = FakeSpooler::ready();
    let lock = AtomicBool::new(false);
    let station = station(&spooler, &lock);
    let held = Exclusive::acquire(&lock).unwrap();
    let message = station.kick_drawer(&configured(true)).unwrap_err();
    assert!(message.contains("vorherigen Geräteauftrag"), "{message}");
    assert_eq!(spooler.sent(), 0);
    drop(held);
    station.kick_drawer(&configured(true)).unwrap();
    assert_eq!(spooler.sent(), 1);
}

#[test]
fn lock_is_released_after_failure() {
    let spooler = FakeSpooler::ready().answers(&[JobState::Failed(Failure::Offline)]);
    let lock = AtomicBool::new(false);
    assert!(station(&spooler, &lock)
        .print_test(&configured(false), "t")
        .is_err());
    assert!(!lock.load(Ordering::Acquire));
}

#[test]
fn known_failure_never_turns_into_success_when_job_vanishes() {
    // Fehler gemeldet, Löschen scheitert, Auftrag ist danach verschwunden.
    for failure in [Failure::PaperOut, Failure::Offline, Failure::Fault] {
        for drawer in [true, false] {
            let mut spooler = FakeSpooler::ready().answers(&[JobState::Failed(failure)]);
            spooler.cancel_ok = false;
            spooler.after_cancel = Some(Ok(JobState::Delivered));
            let lock = AtomicBool::new(false);
            let station = station(&spooler, &lock);
            let message = if drawer {
                station.kick_drawer(&configured(true))
            } else {
                station.print_test(&configured(true), "t")
            }
            .unwrap_err();
            assert!(message.contains("verworfen"), "{failure:?}: {message}");
            assert!(!message.starts_with(QUEUE_UNCLEAR), "{message}");
            assert_eq!(spooler.sent(), 1);
            assert_eq!(*spooler.cancelled.borrow(), vec![1]);
        }
    }
}

#[test]
fn timeout_then_vanished_job_counts_as_delivered() {
    let mut spooler = FakeSpooler::ready().answers(&[]);
    spooler.cancel_ok = false;
    spooler.after_cancel = Some(Ok(JobState::Delivered));
    let lock = AtomicBool::new(false);
    station(&spooler, &lock)
        .kick_drawer(&configured(true))
        .unwrap();
    assert_eq!(spooler.sent(), 1);
}

#[test]
fn stuck_and_unclear_jobs_carry_the_queue_prefix() {
    for (after, failed, expected) in [
        (Ok(JobState::Pending), true, "hängt noch"),
        (Ok(JobState::Failed(Failure::Fault)), true, "hängt noch"),
        (Ok(JobState::Pending), false, "hängt noch"),
        (Err(DeviceError::System("x".into())), true, "unklar"),
        (Err(DeviceError::System("x".into())), false, "unklar"),
    ] {
        let answers: &[JobState] = if failed {
            &[JobState::Failed(Failure::PaperOut)]
        } else {
            &[]
        };
        let mut spooler = FakeSpooler::ready().answers(answers);
        spooler.cancel_ok = false;
        spooler.after_cancel = Some(after.clone());
        let lock = AtomicBool::new(false);
        let message = station(&spooler, &lock)
            .print_test(&configured(false), "t")
            .unwrap_err();
        assert!(message.starts_with(QUEUE_UNCLEAR), "{after:?}: {message}");
        assert!(message.contains(expected), "{after:?}: {message}");
        assert_eq!(spooler.sent(), 1);
        assert!(!lock.load(Ordering::Acquire));
    }
}

#[test]
fn discarded_and_rejected_jobs_have_no_queue_prefix() {
    let spooler = FakeSpooler::ready().answers(&[JobState::Failed(Failure::PaperOut)]);
    let lock = AtomicBool::new(false);
    let message = station(&spooler, &lock)
        .print_test(&configured(false), "t")
        .unwrap_err();
    assert!(!message.contains(QUEUE_UNCLEAR.trim()), "{message}");
    assert!(!DeviceError::Rejected(PRINTER.into())
        .to_string()
        .contains(QUEUE_UNCLEAR.trim()));
}

#[test]
fn settle_after_failed_cancel_never_reports_success_for_known_failure() {
    for state in [
        Ok(JobState::Delivered),
        Ok(JobState::Pending),
        Ok(JobState::Failed(Failure::Offline)),
        Err(DeviceError::System("x".into())),
    ] {
        assert!(
            settle_after_failed_cancel(state.clone(), Some(Failure::Fault), PRINTER.into())
                .is_err(),
            "{state:?}"
        );
    }
}

#[test]
fn orphaned_temp_file_does_not_block_saving() {
    let dir = TempDir::new("orphan");
    store_config(&dir.0, &configured(false)).unwrap();
    // Absturz zwischen Schreiben und Umbenennen.
    fs::write(dir.0.join(CONFIG_TEMP), br#"{"printer":"Alt","drawerEn"#).unwrap();
    // Verwaister Zwischenstand allein ändert die geltende Auswahl nicht.
    assert_eq!(load_config(&dir.0).unwrap(), configured(false));
    store_config(&dir.0, &configured(true)).unwrap();
    assert_eq!(load_config(&dir.0).unwrap(), configured(true));
    assert!(!dir.0.join(CONFIG_TEMP).exists());
}

#[cfg(unix)]
#[test]
fn orphaned_temp_link_is_removed_without_touching_its_target() {
    let dir = TempDir::new("orphan-link");
    fs::create_dir_all(&dir.0).unwrap();
    let foreign = dir.0.join("fremd.txt");
    fs::write(&foreign, b"fremd").unwrap();
    std::os::unix::fs::symlink(&foreign, dir.0.join(CONFIG_TEMP)).unwrap();
    store_config(&dir.0, &configured(true)).unwrap();
    assert_eq!(fs::read(&foreign).unwrap(), b"fremd");
    assert_eq!(load_config(&dir.0).unwrap(), configured(true));
    assert!(fs::symlink_metadata(dir.0.join(CONFIG_TEMP)).is_err());
}

#[test]
fn temp_path_that_is_a_directory_keeps_previous_config() {
    let dir = TempDir::new("orphan-dir");
    store_config(&dir.0, &configured(false)).unwrap();
    fs::create_dir(dir.0.join(CONFIG_TEMP)).unwrap();
    assert!(store_config(&dir.0, &configured(true)).is_err());
    assert_eq!(load_config(&dir.0).unwrap(), configured(false));
    assert!(dir.0.join(CONFIG_TEMP).is_dir());
}

#[test]
fn device_test_defaults_to_not_tested() {
    let dir = TempDir::new("tested-default");
    assert!(!load_tested(&dir.0).unwrap());
    store_config(&dir.0, &configured(true)).unwrap();
    assert!(!load_tested(&dir.0).unwrap());
}

#[test]
fn device_test_survives_restart() {
    let dir = TempDir::new("tested-restart");
    store_config(&dir.0, &configured(true)).unwrap();
    store_tested(&dir.0, &configured(true), true).unwrap();
    // Neustart: nur Dateien zählen, kein Zustand im Speicher.
    assert!(load_tested(&dir.0).unwrap());
    assert!(load_tested(&dir.0).unwrap());
    // Erneutes Speichern derselben Auswahl behält die Bestätigung.
    store_config(&dir.0, &configured(true)).unwrap();
    assert!(load_tested(&dir.0).unwrap());
    assert!(!dir.0.join(TESTED_TEMP).exists());
}

#[test]
fn device_test_can_be_reset() {
    let dir = TempDir::new("tested-reset");
    store_config(&dir.0, &configured(true)).unwrap();
    store_tested(&dir.0, &configured(true), true).unwrap();
    store_tested(&dir.0, &configured(true), false).unwrap();
    assert!(!load_tested(&dir.0).unwrap());
    assert!(!dir.0.join(TESTED_FILE).exists());
    // Zurücksetzen ohne vorhandene Bestätigung ist kein Fehler.
    store_tested(&dir.0, &configured(true), false).unwrap();
}

#[test]
fn changed_config_invalidates_device_test() {
    let dir = TempDir::new("tested-change");
    store_config(&dir.0, &configured(true)).unwrap();
    store_tested(&dir.0, &configured(true), true).unwrap();
    // Lade ausgeschaltet: Bestätigung gilt nicht mehr ...
    store_config(&dir.0, &configured(false)).unwrap();
    assert!(!load_tested(&dir.0).unwrap());
    // ... und lebt auch beim Zurückschalten nicht wieder auf.
    store_config(&dir.0, &configured(true)).unwrap();
    assert!(!load_tested(&dir.0).unwrap());

    store_tested(&dir.0, &configured(true), true).unwrap();
    let other = DeviceConfig {
        printer: Some("Anderer Drucker".into()),
        drawer_enabled: true,
    };
    store_config(&dir.0, &other).unwrap();
    assert!(!load_tested(&dir.0).unwrap());
}

#[test]
fn stale_confirmation_cannot_unlock_another_config() {
    let dir = TempDir::new("tested-stale");
    store_config(&dir.0, &configured(false)).unwrap();
    // Bestätigung für eine nicht gespeicherte Auswahl wird abgelehnt.
    let message = store_tested(&dir.0, &configured(true), true).unwrap_err();
    assert!(message.contains("inzwischen geändert"), "{message}");
    assert!(!load_tested(&dir.0).unwrap());
    // Vorhandene Bestätigungsdatei für eine andere Auswahl gibt nichts frei.
    let record =
        serde_json::json!({ "testedConfig": { "printer": PRINTER, "drawerEnabled": true } });
    fs::write(dir.0.join(TESTED_FILE), record.to_string()).unwrap();
    assert!(!load_tested(&dir.0).unwrap());
    // Ohne gespeicherte Auswahl und ohne Drucker gibt es keine Bestätigung.
    let empty = TempDir::new("tested-empty");
    assert!(store_tested(&empty.0, &configured(true), true).is_err());
    assert!(store_tested(&empty.0, &DeviceConfig::default(), true).is_err());
    assert!(!empty.0.join(TESTED_FILE).exists());
}

#[test]
fn invalid_confirmation_data_means_not_tested() {
    let dir = TempDir::new("tested-invalid");
    store_config(&dir.0, &configured(true)).unwrap();
    for raw in [
        &b"{\"testedConfig\": {\"printer\""[..],
        br#"{"testedConfig":{"printer":null,"drawerEnabled":true}}"#,
        br#"{"testedConfig":{"printer":"EPSON TM-T20III Receipt","drawerEnabled":true},"x":1}"#,
        br#"true"#,
    ] {
        fs::write(dir.0.join(TESTED_FILE), raw).unwrap();
        assert!(!load_tested(&dir.0).unwrap());
    }
    // Ein verwaister Zwischenstand der Bestätigung blockiert das Speichern nicht.
    fs::write(dir.0.join(TESTED_TEMP), b"{").unwrap();
    store_tested(&dir.0, &configured(true), true).unwrap();
    assert!(load_tested(&dir.0).unwrap());
}

#[test]
fn parallel_saves_and_confirmations_stay_consistent() {
    let dir = TempDir::new("tested-parallel");
    store_config(&dir.0, &configured(true)).unwrap();
    std::thread::scope(|scope| {
        for i in 0..8 {
            let path = dir.0.clone();
            scope.spawn(move || {
                for _ in 0..20 {
                    let config = configured(i % 2 == 0);
                    let _ = store_config(&path, &config);
                    let _ = store_tested(&path, &config, true);
                }
            });
        }
    });
    assert!(!dir.0.join(CONFIG_TEMP).exists());
    assert!(!dir.0.join(TESTED_TEMP).exists());
    let current = load_config(&dir.0).unwrap();
    // Eine vorhandene Bestätigung gehört immer zur aktuellen Auswahl.
    if load_tested(&dir.0).unwrap() {
        assert_eq!(read_tested(&dir.0), Some(current));
    }
}

#[test]
fn document_is_one_safe_job_with_a_stored_qr() {
    let spooler = FakeSpooler::ready();
    let lock = AtomicBool::new(false);
    let rows = vec![
        escpos::Row::Text {
            text: "Öl\u{1b}p".into(),
            center: true,
            bold: true,
            double: true,
        },
        escpos::Row::Rule,
        escpos::Row::Pair {
            left: "Betrag".into(),
            right: "5 €".into(),
        },
        escpos::Row::Feed,
    ];
    station(&spooler, &lock)
        .print_document(&configured(true), &rows, Some("QR-TEST"))
        .unwrap();
    let jobs = spooler.submitted.borrow();
    assert_eq!(jobs.len(), 1);
    let bytes = &jobs[0].2;
    assert!(!contains(bytes, &[0x1b, 0x70]));
    assert!(contains(
        bytes,
        &escpos::text(&format!("Betrag{}5 €", " ".repeat(39)))
    ));
    assert!(contains(bytes, b"QR-TEST"));
    assert!(bytes.ends_with(&[0x1d, 0x56, 0x42, 0]));
    assert!(escpos::document(&rows, Some("a\nb")).is_err());
    assert!(escpos::document(
        &[escpos::Row::Pair {
            left: "a".repeat(48),
            right: "b".into()
        }],
        None
    )
    .is_err());
}
