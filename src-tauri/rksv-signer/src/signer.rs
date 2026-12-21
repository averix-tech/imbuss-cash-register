//! Signierer für die a.sign RK CHIP: Kartenerkennung, Zertifikat, ES256.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::card::{
    case2, case3, case4, validate_pin, CardProfile, Response, ACOS_MSE_TLV, MASTER_FILE,
};
use crate::certificate::CardCertificate;
use crate::error::{Result, SignerError, UnavailableReason};
use crate::transport::{CardTransport, TransportError};

/// Länge einer ES256-Rohsignatur (R ‖ S).
pub const ES256_SIGNATURE_LEN: usize = 64;
/// Höchstzahl der READ-BINARY-Blöcke (256 Byte) für das Zertifikat.
const MAX_CERT_BLOCKS: u16 = 32;

/// Zuordnung Zertifikatsaussteller → Vertrauensdiensteanbieter-Kennung (ZDA-ID).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuerMapping {
    /// Teilzeichenkette des Ausstellernamens (RFC 4514), z. B. „A-Trust“.
    pub issuer_contains: String,
    /// Kennung im Beleg, z. B. „AT1“ für A-Trust.
    pub zda_id: String,
}

impl IssuerMapping {
    /// A-Trust GmbH ist im BMF-Verzeichnis als „AT1“ geführt.
    pub fn a_trust() -> IssuerMapping {
        IssuerMapping {
            issuer_contains: "A-Trust".into(),
            zda_id: "AT1".into(),
        }
    }
}

/// Einrichtung der Signatureinheit (aus der Inbetriebnahme der Kasse).
#[derive(Clone)]
pub struct SignerConfig {
    /// Karten-PIN (A-Trust-Standard nach Aktivierung: 123456, bitte ändern).
    pub pin: Option<Zeroizing<String>>,
    /// Bei der Inbetriebnahme hinterlegte Zertifikatsseriennummer (hex). Ist sie
    /// gesetzt, wird jede andere Karte als falsche Karte abgewiesen.
    pub expected_serial_hex: Option<String>,
    /// Anerkannte Aussteller; Standard: nur A-Trust (AT1).
    pub issuers: Vec<IssuerMapping>,
}

impl Default for SignerConfig {
    fn default() -> SignerConfig {
        SignerConfig {
            pin: None,
            expected_serial_hex: None,
            issuers: vec![IssuerMapping::a_trust()],
        }
    }
}

impl fmt::Debug for SignerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignerConfig")
            .field("pin", &self.pin.as_ref().map(|_| "***"))
            .field("expected_serial_hex", &self.expected_serial_hex)
            .field("issuers", &self.issuers)
            .finish()
    }
}

/// Zusammengefasster Zustand für Statusanzeige und Inbetriebnahme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceState {
    Ready,
    NotConfigured,
    NoReader,
    NoCard,
    WrongCard,
    PinProblem,
    CertificateNotValid,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceStatus {
    pub state: DeviceState,
    pub message: String,
    pub card: Option<CardProfile>,
    pub certificate_serial_hex: Option<String>,
    pub zda_id: Option<String>,
    pub simulated: bool,
    pub transport: String,
}

/// Kartendaten für die Registrierung in FinanzOnline und den DEP-Export.
#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub card: CardProfile,
    pub zda_id: String,
    pub certificate_serial_hex: String,
    pub certificate_serial_decimal: String,
    pub certificate_der: Vec<u8>,
    pub issuer: String,
    pub subject: String,
    pub not_before_unix: i64,
    pub not_after_unix: i64,
    pub verifying_key: VerifyingKey,
    /// `true` beim Simulator – nie produktiv aktivieren.
    pub simulated: bool,
}

struct Session {
    profile: CardProfile,
    certificate: CardCertificate,
    zda_id: String,
    signing_selected: bool,
}

type Clock = Box<dyn Fn() -> i64 + Send>;

/// Signierer mit injizierbarem Transport. Nicht thread-sicher; in der Kasse
/// hinter einem `Mutex` halten, damit Signaturen nacheinander laufen.
pub struct RksvCardSigner<T: CardTransport> {
    transport: T,
    config: SignerConfig,
    session: Option<Session>,
    /// Seriennummer der ersten erkannten Karte dieser Einrichtung; ein
    /// Kartenwechsel ohne neue Einrichtung gilt als falsche Karte.
    known_serial: Option<String>,
    pin_error: Option<SignerError>,
    /// Seit dem letzten Erfolg abgelehnte Eingaben und aktuelle Restversuche.
    /// Dieselbe Eingabe wird nie erneut an die Karte gesendet.
    rejected: Option<RejectedPins>,
    clock: Clock,
}

struct RejectedPins {
    serial: String,
    entries: Vec<Zeroizing<String>>,
    error: SignerError,
}

fn same_serial(expected: &str, actual: &str) -> bool {
    let expected = expected
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches('0');
    let actual = actual.trim_start_matches('0');
    expected.eq_ignore_ascii_case(actual)
}

fn system_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn map_transport(error: TransportError) -> SignerError {
    SignerError::Unavailable(match error {
        TransportError::NoReader => UnavailableReason::NoReader,
        TransportError::NoCard => UnavailableReason::NoCard,
        TransportError::CardRemoved | TransportError::CardReset => {
            UnavailableReason::ConnectionLost
        }
        TransportError::Communication(m) => UnavailableReason::Service(m),
    })
}

fn card_status(sw: u16) -> SignerError {
    SignerError::Unavailable(UnavailableReason::CardStatus(sw))
}

/// Die Signatureingabe einer JWS (`Base64url(Header).Base64url(Payload)`).
fn validate_signing_input(input: &[u8]) -> Result<()> {
    let text =
        std::str::from_utf8(input).map_err(|_| SignerError::InvalidInput("nicht ASCII".into()))?;
    let mut parts = text.split('.');
    let (Some(header), Some(payload), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(SignerError::InvalidInput(
            "erwartet wird „Header.Payload“ der JWS, kein Hashwert".into(),
        ));
    };
    let b64url = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !b64url(header) || !b64url(payload) {
        return Err(SignerError::InvalidInput(
            "Header und Payload müssen Base64url-kodiert sein".into(),
        ));
    }
    Ok(())
}

/// Wandelt die Kartenantwort in R ‖ S (64 Byte). Die Karte liefert laut
/// A-Trust das Rohformat; DER wird nur zur Robustheit akzeptiert.
fn normalize_signature(raw: &[u8]) -> Result<Signature> {
    if raw.len() == ES256_SIGNATURE_LEN {
        return Signature::from_slice(raw).map_err(|_| SignerError::InvalidSignature);
    }
    if raw.first() == Some(&0x30) {
        return Signature::from_der(raw).map_err(|_| SignerError::InvalidSignature);
    }
    Err(SignerError::InvalidSignature)
}

impl<T: CardTransport> RksvCardSigner<T> {
    pub fn new(transport: T, config: SignerConfig) -> RksvCardSigner<T> {
        RksvCardSigner {
            transport,
            config,
            session: None,
            known_serial: None,
            pin_error: None,
            rejected: None,
            clock: Box::new(system_now),
        }
    }

    /// Ersetzt die Uhr (Unix-Sekunden) für die Gültigkeitsprüfung, z. B. in Tests.
    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    pub fn config(&self) -> &SignerConfig {
        &self.config
    }

    /// Neue Einrichtung (z. B. geänderte PIN); hebt eine PIN-Sperre der Sitzung auf.
    pub fn set_config(&mut self, config: SignerConfig) {
        self.config = config;
        self.pin_error = None;
        self.known_serial = None;
        self.drop_session();
    }

    /// Übernimmt eine (zuvor mit [`RksvCardSigner::verify_pin`] geprüfte) PIN
    /// für folgende Signaturen und hebt die PIN-Sperre der Sitzung auf. Die
    /// erkannte Karte bleibt erhalten; ein Kartenwechsel bleibt eine falsche Karte.
    pub fn set_pin(&mut self, pin: Zeroizing<String>) {
        self.config.pin = Some(pin);
        self.pin_error = None;
    }

    /// `true`, wenn eine formal gültige PIN eingerichtet ist (ohne Kartenkontakt).
    pub fn has_pin(&self) -> bool {
        self.pin_error.is_none()
            && self
                .config
                .pin
                .as_ref()
                .is_some_and(|p| validate_pin(p).is_ok())
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn is_simulated(&self) -> bool {
        self.transport.is_simulated()
    }

    fn drop_session(&mut self) {
        self.session = None;
        self.transport.disconnect();
    }

    /// Erzwingt einen Neuaufbau der Verbindung (Wiederverbindung nach Ausfall).
    pub fn reconnect(&mut self) -> Result<()> {
        self.drop_session();
        self.ensure_session().map(|_| ())
    }

    fn exchange(&mut self, command: &[u8]) -> Result<Response> {
        let raw = self.transport.transmit(command).map_err(map_transport)?;
        let mut response = Response::parse(&raw).ok_or(SignerError::Unavailable(
            UnavailableReason::Service("leere Kartenantwort".into()),
        ))?;
        // T=0-Leser: Restdaten abholen bzw. mit korrekter Länge wiederholen.
        let mut rounds = 0;
        while rounds < 16 {
            rounds += 1;
            let [sw1, sw2] = response.sw.to_be_bytes();
            if sw1 == 0x61 {
                let more = self
                    .transport
                    .transmit(&case2(0xC0, 0x00, 0x00, sw2))
                    .map_err(map_transport)?;
                let next = Response::parse(&more).ok_or(card_status(0))?;
                let mut data = std::mem::take(&mut response.data);
                data.extend_from_slice(&next.data);
                response = Response { data, sw: next.sw };
            } else if sw1 == 0x6C && command.len() >= 5 && command[1] != 0x20 {
                let mut again = command.to_vec();
                let last = again.len() - 1;
                again[last] = sw2;
                let raw = self.transport.transmit(&again).map_err(map_transport)?;
                response = Response::parse(&raw).ok_or(card_status(0))?;
            } else {
                break;
            }
        }
        Ok(response)
    }

    fn select_fid(&mut self, fid: [u8; 2]) -> Result<()> {
        let r = self.exchange(&case3(0xA4, 0x00, 0x0C, &fid))?;
        if r.ok() {
            Ok(())
        } else if r.sw == 0x6A82 {
            Err(SignerError::WrongCard(format!(
                "Datei {:02X}{:02X} fehlt auf der Karte",
                fid[0], fid[1]
            )))
        } else {
            Err(card_status(r.sw))
        }
    }

    fn read_certificate(&mut self, profile: CardProfile) -> Result<CardCertificate> {
        self.select_fid(MASTER_FILE)?;
        self.select_fid(profile.df_sig())?;
        self.select_fid(profile.ef_certificate())?;
        let mut data = Vec::new();
        for block in 0..MAX_CERT_BLOCKS {
            let offset = block * 256;
            let [high, low] = offset.to_be_bytes();
            let r = self.exchange(&case2(0xB0, high, low, 0x00))?;
            match r.sw {
                0x9000 => {
                    let full = r.data.len() == 256;
                    data.extend_from_slice(&r.data);
                    if !full {
                        break;
                    }
                }
                0x6282 => {
                    data.extend_from_slice(&r.data);
                    break;
                }
                _ if !data.is_empty() => break,
                sw => return Err(card_status(sw)),
            }
        }
        CardCertificate::from_der(&data)
    }

    fn identify(&mut self) -> Result<Session> {
        let atr = self.transport.connect().map_err(map_transport)?;
        let profile = CardProfile::from_atr(&atr).ok_or_else(|| {
            SignerError::WrongCard(format!(
                "keine a.sign RK CHIP (ATR {})",
                crate::card::hex_upper(&atr)
            ))
        })?;
        for aid in profile.required_aids() {
            let r = self.exchange(&case3(0xA4, 0x04, 0x0C, aid))?;
            if !r.ok() {
                return Err(SignerError::WrongCard(
                    "RKSV-Signaturanwendung nicht vorhanden".into(),
                ));
            }
        }
        let certificate = self.read_certificate(profile)?;
        let zda_id = self
            .config
            .issuers
            .iter()
            .find(|m| certificate.issuer().contains(&m.issuer_contains))
            .map(|m| m.zda_id.clone())
            .ok_or_else(|| {
                SignerError::WrongCard(format!(
                    "Aussteller „{}“ ist keinem Vertrauensdiensteanbieter zugeordnet",
                    certificate.issuer()
                ))
            })?;
        if let Some(expected) = &self.config.expected_serial_hex {
            let expected = expected
                .trim()
                .trim_start_matches("0x")
                .trim_start_matches('0');
            if !expected.eq_ignore_ascii_case(&certificate.serial_hex()) {
                return Err(SignerError::WrongCard(format!(
                    "Zertifikat {} statt der registrierten Seriennummer {expected}",
                    certificate.serial_hex()
                )));
            }
        }
        let serial = certificate.serial_hex();
        match &self.known_serial {
            Some(known) if *known != serial => {
                return Err(SignerError::WrongCard(format!(
                    "Karte gewechselt ({serial} statt {known}) – Signatureinheit neu einrichten"
                )));
            }
            Some(_) => {}
            None => self.known_serial = Some(serial),
        }
        Ok(Session {
            profile,
            certificate,
            zda_id,
            signing_selected: false,
        })
    }

    fn ensure_session(&mut self) -> Result<&mut Session> {
        if self.session.is_none() {
            match self.identify() {
                Ok(session) => self.session = Some(session),
                Err(e) => {
                    self.transport.disconnect();
                    return Err(e);
                }
            }
        }
        Ok(self.session.as_mut().expect("Sitzung gesetzt"))
    }

    fn check_validity(&self, certificate: &CardCertificate) -> Result<()> {
        let now = (self.clock)();
        if now < certificate.not_before_unix() {
            return Err(SignerError::CertificateNotValid("noch nicht gültig".into()));
        }
        if now > certificate.not_after_unix() {
            return Err(SignerError::CertificateNotValid("abgelaufen".into()));
        }
        Ok(())
    }

    /// Liest Kartendaten (Zertifikat, Seriennummer, ZDA-ID); stellt bei Bedarf
    /// die Verbindung her.
    pub fn device_info(&mut self) -> Result<DeviceInfo> {
        let simulated = self.transport.is_simulated();
        let session = self.ensure_session()?;
        let cert = &session.certificate;
        Ok(DeviceInfo {
            card: session.profile,
            zda_id: session.zda_id.clone(),
            certificate_serial_hex: cert.serial_hex(),
            certificate_serial_decimal: cert.serial_decimal(),
            certificate_der: cert.der().to_vec(),
            issuer: cert.issuer().to_string(),
            subject: cert.subject().to_string(),
            not_before_unix: cert.not_before_unix(),
            not_after_unix: cert.not_after_unix(),
            verifying_key: *cert.verifying_key(),
            simulated,
        })
    }

    pub fn certificate_der(&mut self) -> Result<Vec<u8>> {
        Ok(self.ensure_session()?.certificate.der().to_vec())
    }

    /// Zertifikatsseriennummer (hex) für das Belegfeld „Zertifikat-Seriennummer“.
    pub fn certificate_serial_hex(&mut self) -> Result<String> {
        Ok(self.ensure_session()?.certificate.serial_hex())
    }

    /// Vertrauensdiensteanbieter-Kennung (ZDA-ID), z. B. „AT1“.
    pub fn zda_id(&mut self) -> Result<String> {
        Ok(self.ensure_session()?.zda_id.clone())
    }

    /// Aktueller Gerätestatus, ohne zu signieren und ohne PIN-Versuch.
    pub fn status(&mut self) -> DeviceStatus {
        let simulated = self.transport.is_simulated();
        if self.session.is_some() && self.transport.check_presence().is_err() {
            self.drop_session();
        }
        let result = self.device_info();
        let transport = self.transport.description();
        let pin_missing = self
            .config
            .pin
            .as_ref()
            .is_none_or(|p| validate_pin(p).is_err());
        let (state, message) = match &result {
            Ok(info) => {
                let now = (self.clock)();
                if now < info.not_before_unix || now > info.not_after_unix {
                    (
                        DeviceState::CertificateNotValid,
                        "Zertifikat nicht gültig".into(),
                    )
                } else if let Some(err) = &self.pin_error {
                    (DeviceState::PinProblem, err.to_string())
                } else if pin_missing {
                    (DeviceState::NotConfigured, "PIN nicht eingerichtet".into())
                } else {
                    (DeviceState::Ready, "Signaturkarte bereit".into())
                }
            }
            Err(err) => (
                match err {
                    SignerError::NotConfigured(_) => DeviceState::NotConfigured,
                    SignerError::WrongCard(_) => DeviceState::WrongCard,
                    SignerError::Unavailable(UnavailableReason::NoReader) => DeviceState::NoReader,
                    SignerError::Unavailable(UnavailableReason::NoCard) => DeviceState::NoCard,
                    SignerError::WrongPin { .. } | SignerError::PinBlocked => {
                        DeviceState::PinProblem
                    }
                    SignerError::CertificateNotValid(_) => DeviceState::CertificateNotValid,
                    _ => DeviceState::Unavailable,
                },
                err.to_string(),
            ),
        };
        let info = result.ok();
        DeviceStatus {
            state,
            message,
            card: info.as_ref().map(|i| i.card),
            certificate_serial_hex: info.as_ref().map(|i| i.certificate_serial_hex.clone()),
            zda_id: info.map(|i| i.zda_id),
            simulated,
            transport,
        }
    }

    /// Prüft eine eingegebene PIN mit genau einem VERIFY auf der Karte, ohne
    /// zu signieren und ohne die eingerichtete PIN zu ändern. Ist
    /// `expected_serial_hex` gesetzt, wird die Zertifikatsseriennummer vor dem
    /// PIN-Versuch verglichen. Es gibt keine automatische Wiederholung: Eine
    /// abgelehnte Eingabe wird für dieselbe Karte nicht erneut gesendet, eine
    /// gesperrte PIN gar nicht mehr. Eine andere (korrigierte) Eingabe ist im
    /// Rahmen der Fehlversuche der Karte möglich.
    pub fn verify_pin(&mut self, pin: &str, expected_serial_hex: Option<&str>) -> Result<()> {
        validate_pin(pin)?;
        if self.session.is_some() && self.transport.check_presence().is_err() {
            self.drop_session();
        }
        let first_card = self.known_serial.is_none();
        let session = self.ensure_session()?;
        let profile = session.profile;
        let serial = session.certificate.serial_hex();
        if let Some(expected) = expected_serial_hex {
            if !same_serial(expected, &serial) {
                // Keine Bindung an eine beim ersten Versuch falsch gesteckte Karte.
                if first_card {
                    self.drop_session();
                    self.known_serial = None;
                }
                return Err(SignerError::WrongCard(format!(
                    "Zertifikat {serial} statt der registrierten Seriennummer {}",
                    expected.trim()
                )));
            }
        }
        if self.pin_error == Some(SignerError::PinBlocked) {
            return Err(SignerError::PinBlocked);
        }
        if let Some(r) = &self.rejected {
            if r.serial == serial
                && (r.error == SignerError::PinBlocked
                    || r.entries.iter().any(|entry| **entry == pin))
            {
                return Err(r.error.clone());
            }
        }
        if let Some(err) = &self.pin_error {
            if self.config.pin.as_deref().is_some_and(|p| p == pin) {
                return Err(err.clone());
            }
        }
        if let Some(s) = self.session.as_mut() {
            s.signing_selected = false;
        }
        self.select_fid(MASTER_FILE)
            .and_then(|_| self.select_fid(profile.df_sig()))
            .and_then(|_| self.verify_selected(profile, pin, serial))
            .inspect_err(|e| {
                if matches!(e, SignerError::Unavailable(_)) {
                    self.drop_session();
                }
            })
    }

    /// Gemeinsame Auswertung von VERIFY für Einrichtung und Signatur.
    fn verify_selected(&mut self, profile: CardProfile, pin: &str, serial: String) -> Result<()> {
        let block = profile.pin_block(pin)?;
        let verify = Zeroizing::new(case3(0x20, 0x00, profile.pin_reference(), block.as_ref()));
        let error = match self.exchange(&verify)?.sw {
            0x9000 => {
                self.rejected = None;
                return Ok(());
            }
            0x63C0 | 0x6983 => SignerError::PinBlocked,
            sw if sw & 0xFFF0 == 0x63C0 => SignerError::WrongPin {
                retries_left: Some((sw & 0x0F) as u8),
            },
            sw => return Err(card_status(sw)),
        };
        if self.pin_error.is_some()
            || error == SignerError::PinBlocked
            || self.config.pin.as_deref().is_some_and(|p| p == pin)
        {
            self.pin_error = Some(error.clone());
        }
        let mut entries = self
            .rejected
            .take()
            .filter(|r| r.serial == serial)
            .map(|r| r.entries)
            .unwrap_or_default();
        entries.push(Zeroizing::new(pin.to_owned()));
        self.rejected = Some(RejectedPins {
            serial,
            entries,
            error: error.clone(),
        });
        Err(error)
    }

    /// Signiert die JWS-Signatureingabe mit ES256 auf der Karte und liefert
    /// R ‖ S (64 Byte). SHA-256 wird genau einmal hier gebildet; die Karte
    /// signiert den übergebenen Hashwert ohne erneutes Hashen. Die Signatur wird
    /// vor der Rückgabe mit dem Kartenzertifikat geprüft. Bei Verbindungsverlust
    /// wird genau einmal neu verbunden; es gibt keinen Ersatz durch Software.
    pub fn sign_es256(&mut self, signing_input: &[u8]) -> Result<[u8; ES256_SIGNATURE_LEN]> {
        validate_signing_input(signing_input)?;
        if let Some(err) = &self.pin_error {
            return Err(err.clone());
        }
        let pin = self
            .config
            .pin
            .clone()
            .ok_or_else(|| SignerError::NotConfigured("PIN fehlt".into()))?;
        validate_pin(&pin)?;
        let digest: [u8; 32] = Sha256::digest(signing_input).into();

        let raw = match self.sign_digest(&pin, &digest) {
            Err(SignerError::Unavailable(UnavailableReason::ConnectionLost))
            | Err(SignerError::Unavailable(UnavailableReason::Service(_))) => {
                // Einmalige Wiederverbindung, z. B. nach Kartenreset.
                self.drop_session();
                self.sign_digest(&pin, &digest)
            }
            other => other,
        }
        .inspect_err(|e| {
            if matches!(e, SignerError::Unavailable(_)) {
                self.drop_session();
            }
        })?;

        let key = *self
            .session
            .as_ref()
            .ok_or(SignerError::Unavailable(UnavailableReason::ConnectionLost))?
            .certificate
            .verifying_key();
        let signature = normalize_signature(&raw)?;
        if key.verify(signing_input, &signature).is_err() {
            if let Some(session) = self.session.as_mut() {
                session.signing_selected = false;
            }
            return Err(SignerError::InvalidSignature);
        }
        let mut out = [0u8; ES256_SIGNATURE_LEN];
        out.copy_from_slice(&signature.to_bytes());
        Ok(out)
    }

    fn sign_digest(&mut self, pin: &str, digest: &[u8; 32]) -> Result<Vec<u8>> {
        let session = self.ensure_session()?;
        let profile = session.profile;
        let selected = session.signing_selected;
        let certificate = session.certificate.clone();
        self.check_validity(&certificate)?;
        if !selected {
            self.select_fid(MASTER_FILE)?;
            self.select_fid(profile.df_sig())?;
            if profile.uses_put_hash() {
                let r = self.exchange(&case3(0x22, 0x41, 0xB6, &ACOS_MSE_TLV))?;
                if !r.ok() {
                    return Err(card_status(r.sw));
                }
            }
            if let Some(s) = self.session.as_mut() {
                s.signing_selected = true;
            }
        }

        self.verify_selected(profile, pin, certificate.serial_hex())?;

        let r = if profile.uses_put_hash() {
            let put = self.exchange(&case3(0x2A, 0x90, 0x81, digest))?;
            if !put.ok() {
                return Err(card_status(put.sw));
            }
            self.exchange(&case2(0x2A, 0x9E, 0x9A, 0x00))?
        } else {
            self.exchange(&case4(0x2A, 0x9E, 0x9A, digest, 0x40))?
        };
        if !r.ok() {
            if let Some(s) = self.session.as_mut() {
                s.signing_selected = false;
            }
            return Err(card_status(r.sw));
        }
        Ok(r.data)
    }
}
