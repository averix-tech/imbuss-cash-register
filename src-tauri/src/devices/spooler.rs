//! Anbindung an die Windows-Druckwarteschlange (winspool) als RAW-Auftrag.
//!
//! Der Spooler reicht RAW-Daten unverändert an den Druckeranschluss weiter.
//! Der Druckertreiber muss das zulassen (Epson APD: Datentyp RAW, siehe
//! `docs/geraeteabnahme.md`).

use super::{settle_after_failed_cancel, DeviceError, Failure, JobState, PrinterState, Transport};
use std::{ffi::c_void, ptr};
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_INVALID_PRINTER_NAME,
};
use windows_sys::Win32::Graphics::Printing::{
    AbortPrinter, ClosePrinter, EndDocPrinter, EndPagePrinter, EnumPrintersW, GetJobW, GetPrinterW,
    OpenPrinterW, SetJobW, StartDocPrinterW, StartPagePrinter, WritePrinter, DOC_INFO_1W,
    JOB_CONTROL_DELETE, JOB_INFO_1W, JOB_STATUS_BLOCKED_DEVQ, JOB_STATUS_COMPLETE,
    JOB_STATUS_DELETED, JOB_STATUS_DELETING, JOB_STATUS_ERROR, JOB_STATUS_OFFLINE,
    JOB_STATUS_PAPEROUT, JOB_STATUS_PRINTED, JOB_STATUS_USER_INTERVENTION,
    PRINTER_ATTRIBUTE_WORK_OFFLINE, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_HANDLE,
    PRINTER_INFO_2W, PRINTER_INFO_4W, PRINTER_STATUS_DOOR_OPEN, PRINTER_STATUS_ERROR,
    PRINTER_STATUS_NOT_AVAILABLE, PRINTER_STATUS_OFFLINE, PRINTER_STATUS_PAPER_JAM,
    PRINTER_STATUS_PAPER_OUT, PRINTER_STATUS_PAPER_PROBLEM, PRINTER_STATUS_PAUSED,
    PRINTER_STATUS_SERVER_OFFLINE, PRINTER_STATUS_USER_INTERVENTION,
};

pub struct Spooler;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// # Safety
/// `value` ist null oder zeigt auf eine nullterminierte UTF-16-Zeichenkette.
unsafe fn from_wide(value: *const u16) -> String {
    if value.is_null() {
        return String::new();
    }
    let mut len = 0;
    while *value.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(value, len))
}

fn system() -> DeviceError {
    // SAFETY: liest nur den Fehlercode des aktuellen Threads.
    let code = unsafe { GetLastError() };
    DeviceError::System(format!("winspool {code}"))
}

/// Puffer mit 8-Byte-Ausrichtung für die Strukturen der Druck-API.
fn buffer(bytes: u32) -> Vec<u64> {
    vec![0u64; (bytes as usize).div_ceil(8).max(1)]
}

/// Geöffneter Drucker, wird beim Verlassen geschlossen.
struct Handle(PRINTER_HANDLE, String);

impl Handle {
    fn open(printer: &str) -> Result<Self, DeviceError> {
        let name = wide(printer);
        let mut handle = PRINTER_HANDLE::default();
        // SAFETY: Name ist nullterminiert, Handle-Zeiger gültig, Standardrechte (Benutzen).
        if unsafe { OpenPrinterW(name.as_ptr(), &mut handle, ptr::null()) } == 0 {
            // SAFETY: wie oben.
            return Err(match unsafe { GetLastError() } {
                ERROR_INVALID_PRINTER_NAME => DeviceError::NotFound(printer.into()),
                _ => DeviceError::Unreachable(printer.into()),
            });
        }
        Ok(Self(handle, printer.into()))
    }

    /// Liest eine Information der Ebene `level` (2 = Drucker) in einen Puffer.
    fn printer_info(&self, level: u32) -> Result<Vec<u64>, DeviceError> {
        let mut needed = 0u32;
        // SAFETY: Größenabfrage ohne Puffer.
        unsafe { GetPrinterW(self.0, level, ptr::null_mut(), 0, &mut needed) };
        if needed == 0 {
            return Err(system());
        }
        let mut data = buffer(needed);
        // SAFETY: Puffer hat mindestens `needed` Bytes.
        if unsafe { GetPrinterW(self.0, level, data.as_mut_ptr().cast(), needed, &mut needed) } == 0
        {
            return Err(system());
        }
        Ok(data)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Handle stammt aus OpenPrinterW und wird genau einmal geschlossen.
        unsafe { ClosePrinter(self.0) };
    }
}

// Nur eine verschwundene Auftragsnummer gilt als aus der Warteschlange
// entfernt. Zugriffs- und Dienstfehler dürfen keinen Erfolg vortäuschen.
fn missing_job() -> Result<JobState, DeviceError> {
    // SAFETY: Direkt nach GetJobW den Fehler des aktuellen Threads lesen.
    if unsafe { GetLastError() } == ERROR_INVALID_PARAMETER {
        Ok(JobState::Delivered)
    } else {
        Err(system())
    }
}

impl Transport for Spooler {
    fn printers(&self) -> Result<Vec<String>, DeviceError> {
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let (mut needed, mut count) = (0u32, 0u32);
        // SAFETY: Größenabfrage ohne Puffer.
        let ok = unsafe {
            EnumPrintersW(
                flags,
                ptr::null(),
                4,
                ptr::null_mut(),
                0,
                &mut needed,
                &mut count,
            )
        };
        if ok == 0 {
            // SAFETY: liest nur den Fehlercode.
            if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
                return Err(system());
            }
        }
        if needed == 0 {
            return Ok(Vec::new());
        }
        let mut data = buffer(needed);
        // SAFETY: Puffer hat mindestens `needed` Bytes.
        let ok = unsafe {
            EnumPrintersW(
                flags,
                ptr::null(),
                4,
                data.as_mut_ptr().cast(),
                needed,
                &mut needed,
                &mut count,
            )
        };
        if ok == 0 {
            return Err(system());
        }
        let infos = data.as_ptr().cast::<PRINTER_INFO_4W>();
        // SAFETY: Windows hat `count` Einträge am Pufferanfang abgelegt.
        Ok((0..count as usize)
            .map(|i| unsafe { from_wide((*infos.add(i)).pPrinterName) })
            .collect())
    }

    fn state(&self, printer: &str) -> Result<PrinterState, DeviceError> {
        let handle = Handle::open(printer)?;
        let data = handle.printer_info(2)?;
        // SAFETY: Ebene 2 liefert PRINTER_INFO_2W am Pufferanfang.
        let info = unsafe { &*data.as_ptr().cast::<PRINTER_INFO_2W>() };
        let status = info.Status;
        let has = |bits: u32| status & bits != 0;
        Ok(
            if info.Attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0
                || has(PRINTER_STATUS_OFFLINE
                    | PRINTER_STATUS_NOT_AVAILABLE
                    | PRINTER_STATUS_SERVER_OFFLINE)
            {
                PrinterState::Offline
            } else if has(PRINTER_STATUS_PAPER_OUT | PRINTER_STATUS_PAPER_PROBLEM) {
                PrinterState::PaperOut
            } else if has(PRINTER_STATUS_ERROR
                | PRINTER_STATUS_PAPER_JAM
                | PRINTER_STATUS_DOOR_OPEN
                | PRINTER_STATUS_USER_INTERVENTION)
            {
                PrinterState::Fault
            } else if has(PRINTER_STATUS_PAUSED) {
                PrinterState::Paused
            } else if info.cJobs > 0 {
                PrinterState::Queued(info.cJobs)
            } else {
                PrinterState::Ready
            },
        )
    }

    fn submit(&self, printer: &str, document: &str, data: &[u8]) -> Result<u32, DeviceError> {
        let handle = Handle::open(printer)?;
        let mut name = wide(document);
        let mut datatype = wide("RAW");
        let info = DOC_INFO_1W {
            pDocName: name.as_mut_ptr(),
            pOutputFile: ptr::null_mut(),
            pDatatype: datatype.as_mut_ptr(),
        };
        // SAFETY: Zeichenketten leben bis zum Ende der Funktion.
        let job = unsafe { StartDocPrinterW(handle.0, 1, &info) };
        if job == 0 {
            return Err(DeviceError::Rejected(handle.1.clone()));
        }
        let mut written = 0u32;
        // SAFETY: Handle offen, Daten gültig für `data.len()` Bytes (nur kleine feste Aufträge).
        let complete = unsafe {
            StartPagePrinter(handle.0) != 0
                && WritePrinter(
                    handle.0,
                    data.as_ptr().cast::<c_void>(),
                    data.len() as u32,
                    &mut written,
                ) != 0
                && written as usize == data.len()
                && EndPagePrinter(handle.0) != 0
        };
        // SAFETY: Nur einen vollständig geschriebenen Auftrag abschließen.
        if !complete || unsafe { EndDocPrinter(handle.0) } == 0 {
            // SAFETY: Der Auftrag gehört zu diesem offenen Drucker.
            if unsafe { AbortPrinter(handle.0) } != 0 || self.cancel(printer, job).is_ok() {
                return Err(DeviceError::Discarded(handle.1.clone(), Failure::Fault));
            }
            // Unvollständige Übergabe, die sich nicht löschen ließ: nie als Erfolg
            // werten, sondern als hängend oder unklar melden.
            return match settle_after_failed_cancel(
                self.job(printer, job),
                Some(Failure::Fault),
                handle.1.clone(),
            ) {
                Err(error) => Err(error),
                Ok(()) => Err(DeviceError::Unclear(handle.1.clone())),
            };
        }
        Ok(job)
    }

    fn job(&self, printer: &str, job: u32) -> Result<JobState, DeviceError> {
        let handle = Handle::open(printer)?;
        let mut needed = 0u32;
        // SAFETY: Größenabfrage ohne Puffer.
        unsafe { GetJobW(handle.0, job, 1, ptr::null_mut(), 0, &mut needed) };
        if needed == 0 {
            return missing_job();
        }
        let mut data = buffer(needed);
        // SAFETY: Puffer hat mindestens `needed` Bytes.
        if unsafe {
            GetJobW(
                handle.0,
                job,
                1,
                data.as_mut_ptr().cast(),
                needed,
                &mut needed,
            )
        } == 0
        {
            return missing_job();
        }
        // SAFETY: Ebene 1 liefert JOB_INFO_1W am Pufferanfang.
        let status = unsafe { (*data.as_ptr().cast::<JOB_INFO_1W>()).Status };
        let has = |bits: u32| status & bits != 0;
        Ok(if has(JOB_STATUS_PAPEROUT) {
            JobState::Failed(Failure::PaperOut)
        } else if has(JOB_STATUS_OFFLINE) {
            JobState::Failed(Failure::Offline)
        } else if has(JOB_STATUS_ERROR
            | JOB_STATUS_BLOCKED_DEVQ
            | JOB_STATUS_USER_INTERVENTION
            | JOB_STATUS_DELETING
            | JOB_STATUS_DELETED)
        {
            JobState::Failed(Failure::Fault)
        } else if has(JOB_STATUS_PRINTED | JOB_STATUS_COMPLETE) {
            JobState::Delivered
        } else {
            JobState::Pending
        })
    }

    fn cancel(&self, printer: &str, job: u32) -> Result<(), DeviceError> {
        let handle = Handle::open(printer)?;
        // SAFETY: Löschbefehl ohne Strukturdaten.
        if unsafe { SetJobW(handle.0, job, 0, ptr::null(), JOB_CONTROL_DELETE) } == 0 {
            return Err(system());
        }
        Ok(())
    }
}
