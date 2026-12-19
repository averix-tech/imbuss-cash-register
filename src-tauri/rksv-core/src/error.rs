use std::fmt;

/// Fehler der RKSV-Beleglogik. Alle Meldungen sind für das Kassenpersonal bzw.
/// die Inbetriebnahme formuliert und enthalten keine Schlüsselmaterialien.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RksvError {
    /// Kassen-ID, ZDA-Kennung, Zertifikatsseriennummer oder Zählerlänge ungültig.
    InvalidIdentity(String),
    /// Belegnummer leer, zu lang, mit unzulässigen Zeichen oder wiederholt.
    InvalidReceiptNumber(String),
    /// Betrag außerhalb des darstellbaren Bereichs oder falsch formatiert.
    InvalidAmount(String),
    /// Steuersatz (Promille) ist keinem RKSV-Betragsfeld zugeordnet.
    UnsupportedVatRate(i64),
    /// AES-Schlüssel nicht 256 Bit lang oder nicht Base64-kodiert.
    InvalidAesKey,
    /// Öffentlicher Schlüssel bzw. Zertifikat enthält keinen P-256-Schlüssel.
    InvalidPublicKey,
    /// Gelieferte Signatur ist keine gültige ES256-Rohsignatur für diesen Beleg.
    InvalidSignature,
    /// Diese Belegart darf nicht mit „Sicherheitseinrichtung ausgefallen“ abgeschlossen werden.
    SignatureRequired(&'static str),
    /// Nach einem Ausfall muss zuerst ein signierter Sammelbeleg erstellt werden.
    CollectiveReceiptRequired,
    /// Nullbetragsbelege (Start, Null, Monat, Jahr, Sammel, Schluss) dürfen keine Beträge tragen.
    AmountsMustBeZero(&'static str),
    /// Vor dem Startbeleg ist kein anderer Beleg zulässig.
    NotStarted,
    /// Ein Startbeleg wurde bereits erstellt.
    AlreadyStarted,
    /// Nach dem Schlussbeleg ist kein weiterer Beleg zulässig.
    RegisterClosed,
    /// Belegzeitpunkt liegt vor dem vorigen Beleg (Systemuhr prüfen).
    TimestampBeforePrevious,
    /// Zeitpunkt nicht darstellbar bzw. nicht im Format JJJJ-MM-TTThh:mm:ss.
    InvalidTimestamp,
    /// Umsatzzähler passt nicht mehr in die konfigurierte Byte-Länge.
    TurnoverOverflow,
    /// Beleg (JWS oder QR-Code) ist nicht nach R1 aufgebaut.
    MalformedReceipt(String),
    /// Fehler beim Erzeugen oder Lesen des DEP.
    Dep(String),
    /// Zufallszahlen des Betriebssystems nicht verfügbar.
    Randomness,
}

impl fmt::Display for RksvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RksvError::InvalidIdentity(m) => write!(f, "Ungültige Kassenidentität: {m}"),
            RksvError::InvalidReceiptNumber(m) => write!(f, "Ungültige Belegnummer: {m}"),
            RksvError::InvalidAmount(m) => write!(f, "Ungültiger Betrag: {m}"),
            RksvError::UnsupportedVatRate(p) => {
                write!(f, "Steuersatz {p} ‰ ist keinem RKSV-Betragsfeld zugeordnet")
            }
            RksvError::InvalidAesKey => write!(f, "AES-Schlüssel muss 256 Bit (Base64) lang sein"),
            RksvError::InvalidPublicKey => {
                write!(f, "Kein gültiger öffentlicher P-256-Schlüssel gefunden")
            }
            RksvError::InvalidSignature => {
                write!(f, "Signatur der Sicherheitseinrichtung ist für diesen Beleg ungültig")
            }
            RksvError::SignatureRequired(kind) => write!(
                f,
                "{kind} muss signiert werden; bei ausgefallener Sicherheitseinrichtung nicht zulässig"
            ),
            RksvError::CollectiveReceiptRequired => write!(
                f,
                "Sicherheitseinrichtung wieder verfügbar: zuerst signierten Sammelbeleg erstellen"
            ),
            RksvError::AmountsMustBeZero(kind) => write!(f, "{kind} muss Betrag 0,00 haben"),
            RksvError::NotStarted => write!(f, "Kasse ist noch nicht in Betrieb (Startbeleg fehlt)"),
            RksvError::AlreadyStarted => write!(f, "Startbeleg wurde bereits erstellt"),
            RksvError::RegisterClosed => {
                write!(f, "Kasse wurde mit Schlussbeleg außer Betrieb genommen")
            }
            RksvError::TimestampBeforePrevious => {
                write!(f, "Belegzeitpunkt liegt vor dem vorigen Beleg – Systemuhr prüfen")
            }
            RksvError::InvalidTimestamp => write!(f, "Ungültiger Belegzeitpunkt"),
            RksvError::TurnoverOverflow => {
                write!(f, "Umsatzzähler überschreitet die konfigurierte Länge")
            }
            RksvError::MalformedReceipt(m) => write!(f, "Beleg nicht lesbar: {m}"),
            RksvError::Dep(m) => write!(f, "DEP-Fehler: {m}"),
            RksvError::Randomness => write!(f, "Zufallsquelle des Systems nicht verfügbar"),
        }
    }
}

impl std::error::Error for RksvError {}

pub type Result<T> = std::result::Result<T, RksvError>;
