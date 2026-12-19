use std::fmt;

/// Warum die Signaturerstellungseinheit gerade nicht erreichbar ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnavailableReason {
    /// Kein (oder nicht der konfigurierte) Kartenleser angeschlossen.
    NoReader,
    /// Leser vorhanden, aber keine Karte gesteckt.
    NoCard,
    /// Verbindung während des Vorgangs verloren (Karte gezogen, zurückgesetzt).
    ConnectionLost,
    /// PC/SC-Dienst oder Treiber nicht verfügbar.
    Service(String),
    /// Karte antwortet mit unerwartetem Statuswort.
    CardStatus(u16),
}

/// Typisierte Fehler der Kartensignatur. Es gibt bewusst keinen Fehler-Pfad,
/// der eine Software- oder Demosignatur liefert: die Kasse muss bei jedem
/// Fehler selbst entscheiden (z. B. „Sicherheitseinrichtung ausgefallen“).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignerError {
    /// PIN fehlt oder hat ein unzulässiges Format, Leser nicht konfiguriert.
    NotConfigured(String),
    /// Unbekannte Karte, fehlende Signaturanwendung, fremder Aussteller oder
    /// andere Zertifikatsseriennummer als bei der Inbetriebnahme hinterlegt.
    WrongCard(String),
    /// Einheit nicht verfügbar (Leser, Karte, Verbindung, Kartenfehler).
    Unavailable(UnavailableReason),
    /// Karte lieferte eine Signatur, die nicht zum Kartenzertifikat passt.
    InvalidSignature,
    /// PIN abgelehnt. Weitere Versuche werden bis zur PIN-Änderung gesperrt,
    /// damit die Karte nicht durch automatische Wiederholungen blockiert.
    WrongPin { retries_left: Option<u8> },
    /// PIN auf der Karte gesperrt.
    PinBlocked,
    /// Zertifikat abgelaufen oder noch nicht gültig.
    CertificateNotValid(String),
    /// Signatureingabe ist keine JWS-Signatureingabe (`Header.Payload`).
    InvalidInput(String),
}

impl fmt::Display for UnavailableReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnavailableReason::NoReader => write!(f, "kein Kartenleser gefunden"),
            UnavailableReason::NoCard => write!(f, "keine Karte im Leser"),
            UnavailableReason::ConnectionLost => write!(f, "Verbindung zur Karte unterbrochen"),
            UnavailableReason::Service(m) => write!(f, "Kartendienst nicht verfügbar: {m}"),
            UnavailableReason::CardStatus(sw) => write!(f, "Karte meldet Status {sw:04X}"),
        }
    }
}

impl fmt::Display for SignerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignerError::NotConfigured(m) => write!(f, "Signatureinheit nicht konfiguriert: {m}"),
            SignerError::WrongCard(m) => write!(f, "Falsche Karte: {m}"),
            SignerError::Unavailable(r) => write!(f, "Signatureinheit nicht verfügbar: {r}"),
            SignerError::InvalidSignature => {
                write!(f, "Karte lieferte eine ungültige Signatur")
            }
            SignerError::WrongPin {
                retries_left: Some(n),
            } => write!(
                f,
                "PIN falsch, noch {n} Versuche – bitte PIN in der Einrichtung prüfen"
            ),
            SignerError::WrongPin { retries_left: None } => {
                write!(f, "PIN falsch – bitte PIN in der Einrichtung prüfen")
            }
            SignerError::PinBlocked => write!(f, "PIN der Signaturkarte ist gesperrt"),
            SignerError::CertificateNotValid(m) => write!(f, "Zertifikat nicht gültig: {m}"),
            SignerError::InvalidInput(m) => write!(f, "Ungültige Signatureingabe: {m}"),
        }
    }
}

impl std::error::Error for SignerError {}

pub type Result<T> = std::result::Result<T, SignerError>;
