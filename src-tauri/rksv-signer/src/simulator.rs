//! Simulierte a.sign RK CHIP für Tests und Vorführungen ohne Hardware.
//!
//! Der Simulator beantwortet genau die APDUs des A-Trust-Handbuchs (SELECT,
//! MSE, VERIFY, PUT HASH, COMPUTE DIGITAL SIGNATURE, READ BINARY) für alle drei
//! Kartengenerationen. Schlüssel und Zertifikat entstehen bei jedem Start neu
//! im Speicher; im Projekt liegen keine privaten Schlüssel. Ein Simulator ist
//! über [`crate::CardTransport::is_simulated`] und [`crate::DeviceInfo::simulated`]
//! immer erkennbar und darf nie produktiv aktiviert werden.

use std::str::FromStr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use der::Encode;
use p256::ecdsa::signature::hazmat::PrehashSigner;
use p256::ecdsa::{DerSignature, Signature, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};
use x509_cert::builder::{Builder, CertificateBuilder, Profile};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::SubjectPublicKeyInfoOwned;
use x509_cert::time::{Time, Validity};

use crate::card::{CardProfile, ACOS_MSE_TLV, MASTER_FILE};
use crate::signer::IssuerMapping;
use crate::transport::{CardTransport, TransportError};

/// Aussteller der Simulator-Zertifikate.
pub const SIMULATOR_ISSUER: &str = "CN=Imbuss RKSV-Simulator CA,O=Imbuss Simulator,C=AT";
/// ZDA-Kennung, unter der Simulator-Belege laufen (Testkennung des BMF-Mustercodes).
pub const SIMULATOR_ZDA_ID: &str = "AT100";
/// Dokumentierte Standard-PIN aktivierter A-Trust-Karten; im Simulator voreingestellt.
pub const SIMULATOR_DEFAULT_PIN: &str = "123456";

/// Ausstellerzuordnung für den Simulator (nur in Test- bzw. Demo-Einrichtungen).
pub fn simulator_issuer_mapping() -> IssuerMapping {
    IssuerMapping {
        issuer_contains: "Imbuss Simulator".into(),
        zda_id: SIMULATOR_ZDA_ID.into(),
    }
}

/// Gezielt einstellbares Fehlverhalten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimFault {
    /// Normales Kartenverhalten.
    None,
    /// Ein Bit der Signatur wird verfälscht.
    CorruptSignature,
    /// Karte hasht den übergebenen Hash ein zweites Mal (Fehlerbild doppelte Hashbildung).
    DoubleHash,
    /// Signatur mit einem anderen Schlüssel als dem des Zertifikats.
    ForeignKey,
    /// Signatur im DER-Format statt R ‖ S (gültig, muss umgewandelt werden).
    DerEncodedSignature,
    /// COMPUTE DIGITAL SIGNATURE scheitert mit 6982.
    SignCommandFails,
}

/// Startwerte des Simulators.
#[derive(Clone)]
pub struct SimulatorOptions {
    pub profile: CardProfile,
    pub pin: String,
    pub pin_retries: u8,
    pub serial: u64,
    /// Gültigkeit in Unix-Sekunden.
    pub valid_from: i64,
    pub valid_until: i64,
    pub issuer: String,
}

impl SimulatorOptions {
    /// Gültig ab gestern für ein Jahr, PIN 123456, drei Versuche.
    pub fn new(profile: CardProfile) -> SimulatorOptions {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        SimulatorOptions {
            profile,
            pin: SIMULATOR_DEFAULT_PIN.into(),
            pin_retries: 3,
            serial: 0x7684_d8f2,
            valid_from: now - 86_400,
            valid_until: now + 365 * 86_400,
            issuer: SIMULATOR_ISSUER.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selected {
    None,
    Master,
    DfSig,
    DfDec,
    EfCertificate,
}

struct Card {
    profile: CardProfile,
    key: SigningKey,
    certificate: Vec<u8>,
    pin: String,
    max_retries: u8,
    retries: u8,
}

struct State {
    reader_present: bool,
    card: Option<Card>,
    /// Gezogene Karte, die wieder gesteckt werden kann.
    parked: Option<Card>,
    /// Statt der RK-Karte steckt eine fremde Karte.
    foreign_card: bool,
    connected: bool,
    reset_pending: bool,
    fail_transmits: u32,
    fault: SimFault,
    selected: Selected,
    mse_set: bool,
    pin_verified: bool,
    hash: Option<[u8; 32]>,
    log: Vec<Vec<u8>>,
    signatures: u64,
    connects: u64,
}

/// Transport-Seite des Simulators (an den Signierer übergeben).
pub struct SimulatedCard {
    state: Arc<Mutex<State>>,
}

/// Steuerung des Simulators aus Tests oder einer Demo-Oberfläche.
#[derive(Clone)]
pub struct SimulatorHandle {
    state: Arc<Mutex<State>>,
}

/// Fehler beim Erzeugen des Simulator-Zertifikats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulatorError(pub String);

impl std::fmt::Display for SimulatorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Simulator: {}", self.0)
    }
}

impl std::error::Error for SimulatorError {}

fn random_key() -> Result<SigningKey, SimulatorError> {
    for _ in 0..16 {
        let mut bytes = zeroize::Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|e| SimulatorError(e.to_string()))?;
        if let Ok(key) = SigningKey::from_slice(bytes.as_ref()) {
            return Ok(key);
        }
    }
    Err(SimulatorError("kein gültiger Schlüssel erzeugt".into()))
}

fn time(unix: i64) -> Result<Time, SimulatorError> {
    let secs = u64::try_from(unix).map_err(|_| SimulatorError("Zeit vor 1970".into()))?;
    Time::try_from(UNIX_EPOCH + Duration::from_secs(secs))
        .map_err(|e| SimulatorError(e.to_string()))
}

fn build_card(options: &SimulatorOptions) -> Result<Card, SimulatorError> {
    crate::card::validate_pin(&options.pin).map_err(|e| SimulatorError(e.to_string()))?;
    let key = random_key()?;
    let err = |e: &dyn std::fmt::Display| SimulatorError(e.to_string());
    let issuer = Name::from_str(&options.issuer).map_err(|e| err(&e))?;
    let subject = Name::from_str(&format!(
        "CN=Simulator {:x},O=Imbuss Simulator,C=AT",
        options.serial
    ))
    .map_err(|e| err(&e))?;
    let mut serial = options.serial.to_be_bytes().to_vec();
    while serial.len() > 1 && serial[0] == 0 {
        serial.remove(0);
    }
    if serial[0] & 0x80 != 0 {
        serial.insert(0, 0);
    }
    let serial = SerialNumber::new(&serial).map_err(|e| err(&e))?;
    let validity = Validity {
        not_before: time(options.valid_from)?,
        not_after: time(options.valid_until)?,
    };
    let spki = SubjectPublicKeyInfoOwned::from_key(*key.verifying_key()).map_err(|e| err(&e))?;
    let builder = CertificateBuilder::new(
        Profile::Leaf {
            issuer,
            enable_key_agreement: false,
            enable_key_encipherment: false,
        },
        serial,
        validity,
        subject,
        spki,
        &key,
    )
    .map_err(|e| err(&e))?;
    let certificate = builder
        .build::<DerSignature>()
        .map_err(|e| err(&e))?
        .to_der()
        .map_err(|e| err(&e))?;
    Ok(Card {
        profile: options.profile,
        key,
        certificate,
        pin: options.pin.clone(),
        max_retries: options.pin_retries,
        retries: options.pin_retries,
    })
}

const ACOS_ATR: &str = "3BBF11008131FE45455041000000000000000000";
const CARDOS_ATR: &str = "3BDF18008131FE588031B05202046405C903AC73B7B1D42200";
const ACOSID_ATR: &str = "3BDF97008131FE4680319052410464050401AC73D622C0F9";
/// ATR einer fremden Karte (z. B. Bankomatkarte) für den Fehlerfall „falsche Karte“.
pub const FOREIGN_ATR: &str = "3B6800000073C84013009000";

fn atr_for(profile: CardProfile) -> Vec<u8> {
    let hex = match profile {
        CardProfile::Acos => ACOS_ATR,
        CardProfile::CardOs53 => CARDOS_ATR,
        CardProfile::AcosId => ACOSID_ATR,
    };
    decode_hex(hex)
}

fn decode_hex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect()
}

/// Erzeugt einen Simulator mit gesteckter Karte und angeschlossenem Leser.
pub fn simulator(
    options: &SimulatorOptions,
) -> Result<(SimulatedCard, SimulatorHandle), SimulatorError> {
    let card = build_card(options)?;
    let state = Arc::new(Mutex::new(State {
        reader_present: true,
        card: Some(card),
        parked: None,
        foreign_card: false,
        connected: false,
        reset_pending: false,
        fail_transmits: 0,
        fault: SimFault::None,
        selected: Selected::None,
        mse_set: false,
        pin_verified: false,
        hash: None,
        log: Vec::new(),
        signatures: 0,
        connects: 0,
    }));
    Ok((
        SimulatedCard {
            state: state.clone(),
        },
        SimulatorHandle { state },
    ))
}

fn lock(state: &Arc<Mutex<State>>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|p| p.into_inner())
}

impl SimulatorHandle {
    /// Karte ziehen: laufende Verbindung bricht ab.
    pub fn remove_card(&self) {
        let mut s = lock(&self.state);
        if let Some(card) = s.card.take() {
            s.parked = Some(card);
        }
        s.foreign_card = false;
        s.connected = false;
    }

    /// Zuvor gezogene Karte wieder stecken.
    pub fn insert_card(&self) {
        let mut s = lock(&self.state);
        if s.card.is_none() {
            s.card = s.parked.take();
        }
        s.foreign_card = false;
    }

    /// Andere Karte (neuer Schlüssel, andere Seriennummer) stecken.
    pub fn insert_other_card(&self, options: &SimulatorOptions) -> Result<(), SimulatorError> {
        let card = build_card(options)?;
        let mut s = lock(&self.state);
        s.card = Some(card);
        s.foreign_card = false;
        s.connected = false;
        Ok(())
    }

    /// Fremde Karte (keine a.sign RK CHIP) stecken; die RK-Karte wird geparkt.
    pub fn insert_foreign_card(&self) {
        let mut s = lock(&self.state);
        if let Some(card) = s.card.take() {
            s.parked = Some(card);
        }
        s.foreign_card = true;
        s.connected = false;
    }

    /// Leser abstecken bzw. wieder anstecken.
    pub fn set_reader_present(&self, present: bool) {
        let mut s = lock(&self.state);
        s.reader_present = present;
        if !present {
            s.connected = false;
        }
    }

    /// Karte zurücksetzen (z. B. Stromunterbrechung am Leser).
    pub fn reset_card(&self) {
        lock(&self.state).reset_pending = true;
    }

    /// Die nächsten `n` APDUs scheitern mit Kommunikationsfehler.
    pub fn fail_next_transmits(&self, n: u32) {
        lock(&self.state).fail_transmits = n;
    }

    pub fn set_fault(&self, fault: SimFault) {
        lock(&self.state).fault = fault;
    }

    /// Gesendete Kommandos. Bei VERIFY wird nur der Kopf aufgezeichnet.
    pub fn apdu_log(&self) -> Vec<Vec<u8>> {
        lock(&self.state).log.clone()
    }

    pub fn clear_log(&self) {
        lock(&self.state).log.clear();
    }

    /// Anzahl tatsächlich auf der Karte erzeugter Signaturen.
    pub fn signature_count(&self) -> u64 {
        lock(&self.state).signatures
    }

    /// Anzahl der Verbindungsaufbauten.
    pub fn connect_count(&self) -> u64 {
        lock(&self.state).connects
    }

    pub fn pin_retries_left(&self) -> Option<u8> {
        lock(&self.state).card.as_ref().map(|c| c.retries)
    }

    pub fn verifying_key(&self) -> Option<VerifyingKey> {
        lock(&self.state)
            .card
            .as_ref()
            .map(|c| *c.key.verifying_key())
    }

    pub fn certificate_der(&self) -> Option<Vec<u8>> {
        lock(&self.state)
            .card
            .as_ref()
            .map(|c| c.certificate.clone())
    }
}

fn log_entry(command: &[u8]) -> Vec<u8> {
    if command.get(1) == Some(&0x20) {
        command[..command.len().min(5)].to_vec()
    } else {
        command.to_vec()
    }
}

impl CardTransport for SimulatedCard {
    fn connect(&mut self) -> Result<Vec<u8>, TransportError> {
        let mut s = lock(&self.state);
        if !s.reader_present {
            return Err(TransportError::NoReader);
        }
        if s.foreign_card {
            s.connected = true;
            s.connects += 1;
            return Ok(decode_hex(FOREIGN_ATR));
        }
        let profile = s.card.as_ref().ok_or(TransportError::NoCard)?.profile;
        s.connected = true;
        s.reset_pending = false;
        s.selected = Selected::Master;
        s.mse_set = false;
        s.pin_verified = false;
        s.hash = None;
        s.connects += 1;
        Ok(atr_for(profile))
    }

    fn transmit(&mut self, command: &[u8]) -> Result<Vec<u8>, TransportError> {
        let mut s = lock(&self.state);
        if !s.reader_present {
            return Err(TransportError::NoReader);
        }
        if !s.connected {
            return Err(TransportError::Communication("nicht verbunden".into()));
        }
        if s.foreign_card {
            s.log.push(log_entry(command));
            return Ok(sw(0x6A82));
        }
        if s.card.is_none() {
            s.connected = false;
            return Err(TransportError::CardRemoved);
        }
        if !s.connected {
            return Err(TransportError::Communication("nicht verbunden".into()));
        }
        if s.reset_pending {
            s.connected = false;
            return Err(TransportError::CardReset);
        }
        if s.fail_transmits > 0 {
            s.fail_transmits -= 1;
            return Err(TransportError::Communication(
                "Übertragungsfehler (simuliert)".into(),
            ));
        }
        s.log.push(log_entry(command));
        Ok(process(&mut s, command))
    }

    fn disconnect(&mut self) {
        lock(&self.state).connected = false;
    }

    fn check_presence(&mut self) -> Result<(), TransportError> {
        let s = lock(&self.state);
        if !s.reader_present {
            Err(TransportError::NoReader)
        } else if s.card.is_none() && !s.foreign_card {
            Err(TransportError::CardRemoved)
        } else if !s.connected || s.reset_pending {
            Err(TransportError::CardReset)
        } else {
            Ok(())
        }
    }

    fn is_simulated(&self) -> bool {
        true
    }

    fn description(&self) -> String {
        "Simulator (keine echte Signaturkarte)".into()
    }
}

fn sw(code: u16) -> Vec<u8> {
    code.to_be_bytes().to_vec()
}

fn with_sw(mut data: Vec<u8>, code: u16) -> Vec<u8> {
    data.extend_from_slice(&code.to_be_bytes());
    data
}

fn process(s: &mut State, apdu: &[u8]) -> Vec<u8> {
    if apdu.len() < 4 || apdu[0] != 0x00 {
        return sw(0x6E00);
    }
    let (ins, p1, p2) = (apdu[1], apdu[2], apdu[3]);
    let body = &apdu[4..];
    let data = |body: &[u8]| -> Option<Vec<u8>> {
        let lc = usize::from(*body.first()?);
        body.get(1..1 + lc).map(<[u8]>::to_vec)
    };
    let profile = s.card.as_ref().map(|c| c.profile).expect("Karte vorhanden");
    match ins {
        0xA4 => {
            let Some(id) = data(body) else {
                return sw(0x6700);
            };
            match p1 {
                0x04 => {
                    let found = profile
                        .required_aids()
                        .iter()
                        .position(|a| *a == id.as_slice());
                    match (profile, found) {
                        (CardProfile::Acos, Some(0)) => s.selected = Selected::DfDec,
                        (_, Some(_)) => s.selected = Selected::DfSig,
                        (_, None) => return sw(0x6A82),
                    }
                }
                0x00 => {
                    let id: [u8; 2] = match id.as_slice().try_into() {
                        Ok(id) => id,
                        Err(_) => return sw(0x6700),
                    };
                    s.selected = if id == MASTER_FILE {
                        Selected::Master
                    } else if id == profile.df_sig() && s.selected == Selected::Master {
                        Selected::DfSig
                    } else if id == profile.ef_certificate() && s.selected == Selected::DfSig {
                        Selected::EfCertificate
                    } else {
                        return sw(0x6A82);
                    };
                }
                _ => return sw(0x6A81),
            }
            s.mse_set = false;
            sw(0x9000)
        }
        0xB0 => {
            if s.selected != Selected::EfCertificate {
                return sw(0x6986);
            }
            let offset = usize::from(u16::from_be_bytes([p1, p2]));
            let le = match body.first() {
                Some(0) | None => 256,
                Some(n) => usize::from(*n),
            };
            let cert = &s.card.as_ref().expect("Karte").certificate;
            if offset >= cert.len() {
                return sw(0x6A86);
            }
            let end = (offset + le).min(cert.len());
            let chunk = cert[offset..end].to_vec();
            if end - offset < le {
                with_sw(chunk, 0x6282)
            } else {
                with_sw(chunk, 0x9000)
            }
        }
        0x22 => {
            if profile != CardProfile::Acos {
                return sw(0x6D00);
            }
            if s.selected != Selected::DfSig {
                return sw(0x6F05);
            }
            if (p1, p2) != (0x41, 0xB6) || data(body).as_deref() != Some(&ACOS_MSE_TLV[..]) {
                return sw(0x6A80);
            }
            s.mse_set = true;
            sw(0x9000)
        }
        0x20 => {
            if p2 != profile.pin_reference() {
                return sw(0x6A00);
            }
            let Some(block) = data(body) else {
                return sw(0x6700);
            };
            let card = s.card.as_mut().expect("Karte");
            if card.retries == 0 {
                return sw(0x6983);
            }
            let expected = profile.pin_block(&card.pin).expect("PIN gültig");
            if block.as_slice() == expected.as_ref() {
                card.retries = card.max_retries;
                s.pin_verified = true;
                sw(0x9000)
            } else {
                card.retries -= 1;
                s.pin_verified = false;
                if card.retries == 0 {
                    sw(0x6983)
                } else {
                    sw(0x63C0 | u16::from(card.retries))
                }
            }
        }
        0x2A if (p1, p2) == (0x90, 0x81) => {
            if profile != CardProfile::Acos {
                return sw(0x6A00);
            }
            if !s.mse_set {
                return sw(0x6F05);
            }
            match data(body).and_then(|d| <[u8; 32]>::try_from(d.as_slice()).ok()) {
                Some(hash) => {
                    s.hash = Some(hash);
                    sw(0x9000)
                }
                None => sw(0x6A80),
            }
        }
        0x2A if (p1, p2) == (0x9E, 0x9A) => {
            let hash = if profile == CardProfile::Acos {
                if !s.mse_set {
                    return sw(0x6F05);
                }
                match s.hash.take() {
                    Some(h) => h,
                    None => return sw(0x6F03),
                }
            } else {
                if s.selected != Selected::DfSig {
                    return sw(0x6F05);
                }
                match data(body).and_then(|d| <[u8; 32]>::try_from(d.as_slice()).ok()) {
                    Some(h) => h,
                    None => return sw(0x6A80),
                }
            };
            if !s.pin_verified {
                return sw(0x6982);
            }
            s.pin_verified = false;
            if s.fault == SimFault::SignCommandFails {
                return sw(0x6982);
            }
            let card = s.card.as_ref().expect("Karte");
            let foreign;
            let key = if s.fault == SimFault::ForeignKey {
                foreign = match random_key() {
                    Ok(k) => k,
                    Err(_) => return sw(0x6F00),
                };
                &foreign
            } else {
                &card.key
            };
            let prehash: [u8; 32] = if s.fault == SimFault::DoubleHash {
                Sha256::digest(hash).into()
            } else {
                hash
            };
            let signature: Signature = match key.sign_prehash(&prehash) {
                Ok(sig) => sig,
                Err(_) => return sw(0x6F00),
            };
            s.signatures += 1;
            let mut bytes = match s.fault {
                SimFault::DerEncodedSignature => signature.to_der().as_bytes().to_vec(),
                _ => signature.to_bytes().to_vec(),
            };
            if s.fault == SimFault::CorruptSignature {
                bytes[10] ^= 0x01;
            }
            with_sw(bytes, 0x9000)
        }
        _ => sw(0x6D00),
    }
}
