//! Belegzeit in Wiener Ortszeit (Europe/Vienna, Sommer-/Winterzeit).

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::error::{Result, RksvError};

const FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

fn vienna() -> Result<TimeZone> {
    // Die Zeitzonendaten sind eingebettet, damit die Kasse ohne System-tzdb
    // (Windows, minimale Linux-Images) korrekt arbeitet.
    TimeZone::get("Europe/Vienna").map_err(|_| RksvError::InvalidTimestamp)
}

/// Unix-Millisekunden → „JJJJ-MM-TTThh:mm:ss“ in Wiener Ortszeit (sekundengenau).
pub fn vienna_local_time(unix_millis: i64) -> Result<String> {
    let ts = Timestamp::from_millisecond(unix_millis).map_err(|_| RksvError::InvalidTimestamp)?;
    let zoned = ts.to_zoned(vienna()?);
    let year = zoned.year();
    if !(1000..=9999).contains(&year) {
        return Err(RksvError::InvalidTimestamp);
    }
    Ok(zoned.strftime(FORMAT).to_string())
}

/// Wiener Ortszeit „JJJJ-MM-TTThh:mm:ss“ → Unix-Millisekunden. Bei der doppelten
/// Stunde der Zeitumstellung wird der frühere Zeitpunkt gewählt.
pub fn vienna_unix_millis(local: &str) -> Result<i64> {
    if !is_receipt_time(local) {
        return Err(RksvError::InvalidTimestamp);
    }
    let civil: DateTime = local.parse().map_err(|_| RksvError::InvalidTimestamp)?;
    let zoned = civil
        .to_zoned(vienna()?)
        .map_err(|_| RksvError::InvalidTimestamp)?;
    Ok(zoned.timestamp().as_millisecond())
}

/// Prüft das exakte Belegzeit-Format und gültige Kalenderwerte.
pub fn is_receipt_time(text: &str) -> bool {
    let b = text.as_bytes();
    let shape_ok = b.len() == 19
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            13 | 16 => *c == b':',
            _ => c.is_ascii_digit(),
        });
    shape_ok && text.parse::<DateTime>().is_ok()
}
