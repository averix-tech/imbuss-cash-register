//! R1-Belegaufbereitung, JWS-Signatureingabe, QR-Nutzdaten und Verkettung.

use p256::ecdsa::VerifyingKey;
use serde::{Deserialize, Serialize};

use crate::amounts::{format_amount, parse_amount, TaxSums};
use crate::crypto::{
    b64std, b64std_decode, b64url, b64url_decode, chain_value_of, encrypt_turnover,
    start_chain_value, verify_es256, AesKey, ES256_SIGNATURE_BYTES,
};
use crate::error::{Result, RksvError};
use crate::time::{is_receipt_time, vienna_local_time};

/// Kennung der Algorithmensuite.
pub const SUITE: &str = "R1";
/// Base64url von `{"alg":"ES256"}` – der einzige zulässige JWS-Header für R1.
pub const JWS_HEADER_B64: &str = "eyJhbGciOiJFUzI1NiJ9";
/// Signaturwert bei ausgefallener Sicherheitseinrichtung (vor Base64-Kodierung).
pub const OUTAGE_SIGNATURE: &[u8] = b"Sicherheitseinrichtung ausgefallen";
/// Umsatzzählerfeld eines Stornobelegs: Base64 von „STO“.
pub const STORNO_MARKER: &str = "U1RP";
/// Umsatzzählerfeld eines Trainingsbelegs: Base64 von „TRA“.
pub const TRAINING_MARKER: &str = "VFJB";
/// Ab dieser Ausfalldauer ist eine Meldung über FinanzOnline nötig (48 Stunden).
pub const OUTAGE_NOTICE_MILLIS: i64 = 48 * 60 * 60 * 1000;

const MAX_ID_LEN: usize = 64;

/// Belegart. Monats-, Jahres-, Sammel- und Schlussbeleg sind RKSV-Nullbelege mit
/// eigener fachlicher Bedeutung; sie werden im Code wie ein Nullbeleg aufbereitet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReceiptKind {
    /// Startbeleg (Inbetriebnahme, Betrag 0, Verkettung mit Kassen-ID)
    Start,
    /// Barumsatz / Verkaufsbeleg (auch mit negativen Beträgen für Retouren)
    Sale,
    /// Stornobeleg (Zähler wird fortgeschrieben, Feld „STO“)
    Cancellation,
    /// Trainingsbeleg (Zähler bleibt unverändert, Feld „TRA“)
    Training,
    /// Nullbeleg (z. B. Kontrollbeleg)
    Zero,
    /// Monatsbeleg (Nullbeleg mit Zählerstand am Monatsende)
    Monthly,
    /// Jahresbeleg (Monatsbeleg Dezember, ausdrucken, aufbewahren und prüfen)
    Annual,
    /// Sammelbeleg nach Wiederinbetriebnahme der Sicherheitseinrichtung
    Collective,
    /// Schlussbeleg (Außerbetriebnahme)
    Closing,
}

impl ReceiptKind {
    pub fn label(self) -> &'static str {
        match self {
            ReceiptKind::Start => "Startbeleg",
            ReceiptKind::Sale => "Verkaufsbeleg",
            ReceiptKind::Cancellation => "Stornobeleg",
            ReceiptKind::Training => "Trainingsbeleg",
            ReceiptKind::Zero => "Nullbeleg",
            ReceiptKind::Monthly => "Monatsbeleg",
            ReceiptKind::Annual => "Jahresbeleg",
            ReceiptKind::Collective => "Sammelbeleg",
            ReceiptKind::Closing => "Schlussbeleg",
        }
    }

    /// Belege mit Betrag 0, die immer signiert sein müssen.
    pub fn is_zero_receipt(self) -> bool {
        matches!(
            self,
            ReceiptKind::Start
                | ReceiptKind::Zero
                | ReceiptKind::Monthly
                | ReceiptKind::Annual
                | ReceiptKind::Collective
                | ReceiptKind::Closing
        )
    }

    /// Darf diese Belegart bei Ausfall der Sicherheitseinrichtung erstellt werden?
    pub fn allows_outage(self) -> bool {
        !self.is_zero_receipt()
    }

    /// Wird der Umsatzzähler um die Beträge fortgeschrieben?
    pub fn updates_turnover(self) -> bool {
        matches!(self, ReceiptKind::Sale | ReceiptKind::Cancellation)
    }
}

/// Kassenidentität: Kassen-ID, AES-Schlüssel und Länge des Umsatzzählers.
#[derive(Debug, Clone)]
pub struct RegisterIdentity {
    cash_register_id: String,
    aes_key: AesKey,
    turnover_counter_bytes: u8,
}

impl RegisterIdentity {
    /// `turnover_counter_bytes`: 5 bis 8 (empfohlen 8).
    pub fn new(
        cash_register_id: &str,
        aes_key: AesKey,
        turnover_counter_bytes: u8,
    ) -> Result<RegisterIdentity> {
        validate_token(cash_register_id, "Kassen-ID")?;
        if !(5..=8).contains(&turnover_counter_bytes) {
            return Err(RksvError::InvalidIdentity(
                "Umsatzzähler-Länge muss 5 bis 8 Bytes betragen".into(),
            ));
        }
        Ok(RegisterIdentity {
            cash_register_id: cash_register_id.to_string(),
            aes_key,
            turnover_counter_bytes,
        })
    }

    pub fn cash_register_id(&self) -> &str {
        &self.cash_register_id
    }

    pub fn aes_key(&self) -> &AesKey {
        &self.aes_key
    }

    pub fn turnover_counter_bytes(&self) -> u8 {
        self.turnover_counter_bytes
    }
}

/// Signaturerstellungseinheit, wie sie im Beleg ausgewiesen wird.
#[derive(Debug, Clone)]
pub struct SigningDevice {
    zda_id: String,
    certificate_serial: String,
    verifying_key: VerifyingKey,
}

impl SigningDevice {
    /// `zda_id`: „AT0“ (geschlossenes System), „AT1“ … (Vertrauensdiensteanbieter)
    /// bzw. „AT100“ (Testbetrieb). `certificate_serial`: Seriennummer des
    /// Signaturzertifikats bzw. im geschlossenen System „UID-Schlüssel-ID“.
    pub fn new(
        zda_id: &str,
        certificate_serial: &str,
        verifying_key: VerifyingKey,
    ) -> Result<SigningDevice> {
        if !is_zda_id(zda_id) {
            return Err(RksvError::InvalidIdentity(
                "ZDA-Kennung muss „AT“ gefolgt von 1–3 Ziffern sein".into(),
            ));
        }
        validate_token(certificate_serial, "Zertifikat-Seriennummer")?;
        Ok(SigningDevice {
            zda_id: zda_id.to_string(),
            certificate_serial: certificate_serial.to_string(),
            verifying_key,
        })
    }

    pub fn zda_id(&self) -> &str {
        &self.zda_id
    }

    pub fn certificate_serial(&self) -> &str {
        &self.certificate_serial
    }

    pub fn verifying_key(&self) -> &VerifyingKey {
        &self.verifying_key
    }
}

/// Offener Ausfall der Sicherheitseinrichtung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutageState {
    pub since_unix_millis: i64,
    pub first_receipt_number: String,
    pub receipt_count: u64,
}

/// Fortlaufender Zustand der Signaturkette, nach jedem Beleg dauerhaft zu speichern.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainState {
    /// Verkettungswert für den nächsten Beleg (`None` vor dem Startbeleg).
    pub chain_value: Option<String>,
    /// Umsatzzähler in Cent (ohne Trainingsbelege).
    pub turnover_cents: i64,
    pub last_receipt_number: Option<String>,
    pub last_receipt_unix_millis: Option<i64>,
    pub receipt_count: u64,
    pub outage: Option<OutageState>,
    /// Nach dem Schlussbeleg gesetzt.
    pub closed: bool,
}

impl ChainState {
    /// Zustand einer noch nicht in Betrieb genommenen Kasse.
    pub fn new() -> ChainState {
        ChainState::default()
    }

    pub fn is_started(&self) -> bool {
        self.chain_value.is_some()
    }

    /// Muss als Nächstes ein signierter Sammelbeleg erstellt werden?
    pub fn requires_collective_receipt(&self) -> bool {
        self.outage.is_some()
    }

    /// Dauert der Ausfall länger als 48 Stunden (Meldung über FinanzOnline)?
    pub fn outage_requires_notice(&self, now_unix_millis: i64) -> bool {
        self.outage.as_ref().is_some_and(|o| {
            now_unix_millis.saturating_sub(o.since_unix_millis) > OUTAGE_NOTICE_MILLIS
        })
    }
}

/// Eingabe für die Belegaufbereitung.
#[derive(Debug, Clone, Copy)]
pub struct ReceiptInput<'a> {
    pub receipt_number: &'a str,
    pub unix_millis: i64,
    pub kind: ReceiptKind,
    pub amounts: TaxSums,
}

/// Ergebnis der Signaturerstellungseinheit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureOutcome {
    /// ES256-Rohsignatur (r ‖ s, 64 Bytes) über [`PreparedReceipt::signing_input`].
    Signed(Vec<u8>),
    /// Sicherheitseinrichtung ausgefallen (nur für Verkauf, Storno, Training).
    DeviceFailure,
}

/// Aufbereiteter, noch nicht signierter Beleg.
#[derive(Debug, Clone)]
pub struct PreparedReceipt {
    kind: ReceiptKind,
    receipt_number: String,
    unix_millis: i64,
    local_time: String,
    amounts: TaxSums,
    turnover_field: String,
    turnover_after_cents: i64,
    payload: String,
    signing_input: String,
    verifying_key: VerifyingKey,
    previous: ChainState,
}

impl PreparedReceipt {
    pub fn kind(&self) -> ReceiptKind {
        self.kind
    }

    pub fn receipt_number(&self) -> &str {
        &self.receipt_number
    }

    /// Belegzeit in Wiener Ortszeit.
    pub fn local_time(&self) -> &str {
        &self.local_time
    }

    pub fn amounts(&self) -> TaxSums {
        self.amounts
    }

    /// Maschinenlesbarer Code ohne Signatur (JWS-Nutzdaten).
    pub fn payload(&self) -> &str {
        &self.payload
    }

    /// JWS-Signatureingabe `Header.Payload` (ASCII), über die ES256 zu bilden ist.
    pub fn signing_input(&self) -> &str {
        &self.signing_input
    }

    /// Umsatzzähler nach diesem Beleg.
    pub fn turnover_after_cents(&self) -> i64 {
        self.turnover_after_cents
    }

    /// Verschlüsselter Zähler bzw. „STO“/„TRA“-Kennzeichen.
    pub fn turnover_field(&self) -> &str {
        &self.turnover_field
    }

    /// Schließt den Beleg mit einer Signatur oder dem Ausfallwert ab. Eine
    /// Signatur wird gegen den Schlüssel der Signatureinheit geprüft; ungültige
    /// Werte werden abgewiesen und nie durch einen Ersatzwert ersetzt.
    pub fn complete(&self, outcome: &SignatureOutcome) -> Result<SignedReceipt> {
        let mut next = self.previous.clone();
        let (signature, signed) = match outcome {
            SignatureOutcome::Signed(raw) => {
                if raw.len() != ES256_SIGNATURE_BYTES
                    || !verify_es256(&self.verifying_key, self.signing_input.as_bytes(), raw)
                {
                    return Err(RksvError::InvalidSignature);
                }
                if self.previous.outage.is_some() && self.kind != ReceiptKind::Collective {
                    return Err(RksvError::CollectiveReceiptRequired);
                }
                next.outage = None;
                (raw.clone(), true)
            }
            SignatureOutcome::DeviceFailure => {
                if !self.kind.allows_outage() {
                    return Err(RksvError::SignatureRequired(self.kind.label()));
                }
                let outage = next.outage.get_or_insert_with(|| OutageState {
                    since_unix_millis: self.unix_millis,
                    first_receipt_number: self.receipt_number.clone(),
                    receipt_count: 0,
                });
                outage.receipt_count += 1;
                (OUTAGE_SIGNATURE.to_vec(), false)
            }
        };
        let jws = format!("{}.{}", self.signing_input, b64url(&signature));
        let qr_code = format!("{}_{}", self.payload, b64std(&signature));
        next.chain_value = Some(chain_value_of(&jws));
        next.turnover_cents = self.turnover_after_cents;
        next.last_receipt_number = Some(self.receipt_number.clone());
        next.last_receipt_unix_millis = Some(self.unix_millis);
        next.receipt_count += 1;
        if self.kind == ReceiptKind::Closing {
            next.closed = true;
        }
        Ok(SignedReceipt {
            kind: self.kind,
            receipt_number: self.receipt_number.clone(),
            local_time: self.local_time.clone(),
            amounts: self.amounts,
            signed,
            jws,
            qr_code,
            turnover_after_cents: self.turnover_after_cents,
            next_state: next,
        })
    }
}

/// Vollständiger Beleg samt Folgezustand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedReceipt {
    pub kind: ReceiptKind,
    pub receipt_number: String,
    pub local_time: String,
    pub amounts: TaxSums,
    /// `false`, wenn „Sicherheitseinrichtung ausgefallen“ eingetragen wurde.
    pub signed: bool,
    /// JWS-Kompaktdarstellung für das DEP.
    pub jws: String,
    /// Inhalt des QR-Codes auf dem Beleg.
    pub qr_code: String,
    pub turnover_after_cents: i64,
    pub next_state: ChainState,
}

/// Bereitet einen Beleg auf und liefert die Signatureingabe. Rein funktional:
/// keine Ein-/Ausgabe, der Zustand wird erst durch [`PreparedReceipt::complete`]
/// fortgeschrieben.
pub fn prepare_receipt(
    register: &RegisterIdentity,
    device: &SigningDevice,
    state: &ChainState,
    input: &ReceiptInput<'_>,
) -> Result<PreparedReceipt> {
    if state.closed {
        return Err(RksvError::RegisterClosed);
    }
    match (input.kind, state.is_started()) {
        (ReceiptKind::Start, true) => return Err(RksvError::AlreadyStarted),
        (ReceiptKind::Start, false) => {}
        (_, false) => return Err(RksvError::NotStarted),
        _ => {}
    }
    validate_token(input.receipt_number, "Belegnummer").map_err(|e| match e {
        RksvError::InvalidIdentity(m) => RksvError::InvalidReceiptNumber(m),
        other => other,
    })?;
    if state.last_receipt_number.as_deref() == Some(input.receipt_number) {
        return Err(RksvError::InvalidReceiptNumber(
            "entspricht dem vorigen Beleg".into(),
        ));
    }
    if state
        .last_receipt_unix_millis
        .is_some_and(|last| input.unix_millis < last)
    {
        return Err(RksvError::TimestampBeforePrevious);
    }
    if input.kind.is_zero_receipt() && !input.amounts.is_zero() {
        return Err(RksvError::AmountsMustBeZero(input.kind.label()));
    }
    let local_time = vienna_local_time(input.unix_millis)?;
    let total = input.amounts.total()?;
    let turnover_after = if input.kind.updates_turnover() {
        state
            .turnover_cents
            .checked_add(total)
            .ok_or(RksvError::TurnoverOverflow)?
    } else {
        state.turnover_cents
    };
    let turnover_field = match input.kind {
        ReceiptKind::Cancellation => {
            // Zähler muss trotzdem darstellbar bleiben.
            if !crate::crypto::turnover_fits(turnover_after, register.turnover_counter_bytes) {
                return Err(RksvError::TurnoverOverflow);
            }
            STORNO_MARKER.to_string()
        }
        ReceiptKind::Training => TRAINING_MARKER.to_string(),
        _ => encrypt_turnover(
            &register.aes_key,
            &register.cash_register_id,
            input.receipt_number,
            turnover_after,
            register.turnover_counter_bytes,
        )?,
    };
    let chain = match input.kind {
        ReceiptKind::Start => start_chain_value(&register.cash_register_id),
        _ => state.chain_value.clone().ok_or(RksvError::NotStarted)?,
    };
    let amounts = input.amounts.as_array().map(format_amount).join("_");
    let payload = format!(
        "_{SUITE}-{}_{}_{}_{}_{}_{}_{}_{}",
        device.zda_id,
        register.cash_register_id,
        input.receipt_number,
        local_time,
        amounts,
        turnover_field,
        device.certificate_serial,
        chain
    );
    let signing_input = format!("{JWS_HEADER_B64}.{}", b64url(payload.as_bytes()));
    Ok(PreparedReceipt {
        kind: input.kind,
        receipt_number: input.receipt_number.to_string(),
        unix_millis: input.unix_millis,
        local_time,
        amounts: input.amounts,
        turnover_field,
        turnover_after_cents: turnover_after,
        payload,
        signing_input,
        verifying_key: *device.verifying_key(),
        previous: state.clone(),
    })
}

/// Inhalt des Umsatzzählerfelds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type", content = "value")]
pub enum TurnoverField {
    Encrypted(String),
    Storno,
    Training,
}

/// Zerlegter Beleg (aus JWS oder QR-Code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedReceipt {
    pub zda_id: String,
    pub cash_register_id: String,
    pub receipt_number: String,
    pub local_time: String,
    pub amounts: TaxSums,
    pub turnover: TurnoverField,
    pub certificate_serial: String,
    pub chain_value: String,
    /// Rohwert der Signatur (bei Ausfall der Text „Sicherheitseinrichtung ausgefallen“).
    pub signature: Vec<u8>,
    /// Maschinenlesbarer Code ohne Signatur.
    pub payload: String,
    /// JWS-Signatureingabe, sofern aus JWS gelesen bzw. rekonstruiert.
    pub signing_input: String,
}

impl ParsedReceipt {
    pub fn is_outage(&self) -> bool {
        self.signature == OUTAGE_SIGNATURE
    }

    /// Verifiziert die Signatur gegen den gegebenen Schlüssel.
    pub fn verify(&self, key: &VerifyingKey) -> bool {
        !self.is_outage() && verify_es256(key, self.signing_input.as_bytes(), &self.signature)
    }

    /// QR-Code-Darstellung (Nutzdaten + Base64-Signatur).
    pub fn qr_code(&self) -> String {
        format!("{}_{}", self.payload, b64std(&self.signature))
    }

    /// JWS-Kompaktdarstellung.
    pub fn jws(&self) -> String {
        format!("{}.{}", self.signing_input, b64url(&self.signature))
    }

    /// Liest eine JWS-Kompaktdarstellung (DEP-Eintrag).
    pub fn from_jws(jws: &str) -> Result<ParsedReceipt> {
        let mut parts = jws.split('.');
        let (Some(header), Some(body), Some(sig), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(RksvError::MalformedReceipt(
                "JWS muss aus drei Teilen bestehen".into(),
            ));
        };
        if header != JWS_HEADER_B64 {
            return Err(RksvError::MalformedReceipt(
                "JWS-Header ist nicht ES256".into(),
            ));
        }
        let payload_bytes = b64url_decode(body)
            .ok_or_else(|| RksvError::MalformedReceipt("JWS-Nutzdaten nicht Base64url".into()))?;
        let payload = String::from_utf8(payload_bytes)
            .map_err(|_| RksvError::MalformedReceipt("JWS-Nutzdaten nicht UTF-8".into()))?;
        let signature = b64url_decode(sig)
            .ok_or_else(|| RksvError::MalformedReceipt("JWS-Signatur nicht Base64url".into()))?;
        let mut parsed = parse_payload(&payload, signature)?;
        if b64url(payload.as_bytes()) != body {
            return Err(RksvError::MalformedReceipt(
                "JWS-Nutzdaten nicht kanonisch kodiert".into(),
            ));
        }
        parsed.signing_input = format!("{header}.{body}");
        Ok(parsed)
    }

    /// Liest den Inhalt eines Beleg-QR-Codes.
    pub fn from_qr(qr: &str) -> Result<ParsedReceipt> {
        let (payload, sig) = qr
            .rsplit_once('_')
            .ok_or_else(|| RksvError::MalformedReceipt("Signatur fehlt".into()))?;
        let signature = b64std_decode(sig)
            .ok_or_else(|| RksvError::MalformedReceipt("QR-Signatur nicht Base64".into()))?;
        let mut parsed = parse_payload(payload, signature)?;
        parsed.signing_input = format!("{JWS_HEADER_B64}.{}", b64url(payload.as_bytes()));
        Ok(parsed)
    }
}

/// Wandelt eine JWS-Kompaktdarstellung in den QR-Code-Inhalt um.
pub fn qr_from_jws(jws: &str) -> Result<String> {
    Ok(ParsedReceipt::from_jws(jws)?.qr_code())
}

fn parse_payload(payload: &str, signature: Vec<u8>) -> Result<ParsedReceipt> {
    let rest = payload
        .strip_prefix('_')
        .ok_or_else(|| RksvError::MalformedReceipt("Code muss mit „_“ beginnen".into()))?;
    let fields: Vec<&str> = rest.split('_').collect();
    if fields.len() != 12 {
        return Err(RksvError::MalformedReceipt(format!(
            "12 Felder erwartet, {} gefunden",
            fields.len()
        )));
    }
    let zda_id = fields[0]
        .strip_prefix("R1-")
        .filter(|z| is_zda_id(z))
        .ok_or_else(|| RksvError::MalformedReceipt("Suite ist nicht R1-ATx".into()))?;
    if !is_receipt_time(fields[3]) {
        return Err(RksvError::MalformedReceipt("Belegzeit ungültig".into()));
    }
    let mut amounts = [0i64; 5];
    for (slot, text) in amounts.iter_mut().zip(&fields[4..9]) {
        *slot = parse_amount(text)?;
    }
    let turnover = match fields[9] {
        STORNO_MARKER => TurnoverField::Storno,
        TRAINING_MARKER => TurnoverField::Training,
        other => {
            if b64std_decode(other).is_none() {
                return Err(RksvError::MalformedReceipt(
                    "Umsatzzähler nicht Base64".into(),
                ));
            }
            TurnoverField::Encrypted(other.to_string())
        }
    };
    if fields[1].is_empty() || fields[2].is_empty() || fields[10].is_empty() {
        return Err(RksvError::MalformedReceipt("Pflichtfeld leer".into()));
    }
    if b64std_decode(fields[11]).is_none_or(|v| v.len() != crate::crypto::CHAIN_VALUE_BYTES) {
        return Err(RksvError::MalformedReceipt(
            "Verkettungswert ungültig".into(),
        ));
    }
    Ok(ParsedReceipt {
        zda_id: zda_id.to_string(),
        cash_register_id: fields[1].to_string(),
        receipt_number: fields[2].to_string(),
        local_time: fields[3].to_string(),
        amounts: TaxSums::from_array(amounts),
        turnover,
        certificate_serial: fields[10].to_string(),
        chain_value: fields[11].to_string(),
        signature,
        payload: payload.to_string(),
        signing_input: String::new(),
    })
}

fn is_zda_id(text: &str) -> bool {
    text.strip_prefix("AT")
        .is_some_and(|d| (1..=3).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
}

/// Kassen-ID, Belegnummer, Seriennummer: druckbares ASCII ohne „_“ und Leerzeichen.
fn validate_token(value: &str, what: &str) -> Result<()> {
    if value.is_empty() || value.len() > MAX_ID_LEN {
        return Err(RksvError::InvalidIdentity(format!(
            "{what} muss 1 bis {MAX_ID_LEN} Zeichen lang sein"
        )));
    }
    if !value.bytes().all(|b| b.is_ascii_graphic() && b != b'_') {
        return Err(RksvError::InvalidIdentity(format!(
            "{what} darf nur druckbare ASCII-Zeichen ohne „_“ enthalten"
        )));
    }
    Ok(())
}
