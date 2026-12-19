//! Austauschbarer Gerätetransport (PC/SC im Betrieb, Simulator in Tests).

use std::fmt;

/// Fehler auf Transportebene; der Signierer übersetzt sie in [`crate::SignerError`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// Konfigurierter Leser existiert nicht bzw. kein Leser angeschlossen.
    NoReader,
    /// Keine Karte im Leser.
    NoCard,
    /// Karte wurde während der Sitzung entfernt.
    CardRemoved,
    /// Karte wurde zurückgesetzt (z. B. durch anderen Prozess oder Stromausfall).
    CardReset,
    /// Sonstiger Kommunikations- oder Dienstfehler.
    Communication(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransportError::NoReader => write!(f, "kein Kartenleser"),
            TransportError::NoCard => write!(f, "keine Karte"),
            TransportError::CardRemoved => write!(f, "Karte entfernt"),
            TransportError::CardReset => write!(f, "Karte zurückgesetzt"),
            TransportError::Communication(m) => write!(f, "Kommunikationsfehler: {m}"),
        }
    }
}

/// Verbindung zu einer Chipkarte. Implementierungen kapseln nur den APDU-
/// Austausch; Kartenlogik, PIN und Prüfungen liegen im Signierer.
pub trait CardTransport: Send {
    /// Baut die Verbindung (neu) auf und liefert die ATR der Karte.
    fn connect(&mut self) -> Result<Vec<u8>, TransportError>;
    /// Sendet eine Kommando-APDU und liefert die Antwort inklusive Statuswort.
    fn transmit(&mut self, command: &[u8]) -> Result<Vec<u8>, TransportError>;
    /// Trennt die Verbindung (idempotent).
    fn disconnect(&mut self);
    /// Prüft ohne Kartenkommando, ob die verbundene Karte noch steckt.
    fn check_presence(&mut self) -> Result<(), TransportError>;
    /// `true` für Simulatoren – solche Einheiten dürfen nie produktiv aktiviert werden.
    fn is_simulated(&self) -> bool {
        false
    }
    /// Kurzbeschreibung für Statusanzeige und Protokoll (z. B. Lesername).
    fn description(&self) -> String;
}
