//! Kryptographische Bausteine der Suite R1 (SHA-256, AES-256-ICM, ES256).

use std::fmt;

use aes::cipher::{KeyIvInit, StreamCipher};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::error::{Result, RksvError};

type Aes256Icm = ctr::Ctr128BE<aes::Aes256>;

/// Anzahl der Bytes des Verkettungswerts (R1: N = 8).
pub const CHAIN_VALUE_BYTES: usize = 8;
/// Anzahl der Bytes des AES-Prüfwerts für FinanzOnline (N = 3).
pub const AES_CHECK_VALUE_BYTES: usize = 3;
/// Länge einer ES256-Rohsignatur (r || s).
pub const ES256_SIGNATURE_BYTES: usize = 64;

/// AES-256-Schlüssel des Umsatzzählers. Wird beim Verwerfen überschrieben und
/// nie im Klartext über `Debug` ausgegeben.
#[derive(Clone)]
pub struct AesKey(Zeroizing<[u8; 32]>);

impl AesKey {
    pub fn from_bytes(bytes: &[u8]) -> Result<AesKey> {
        let array: [u8; 32] = bytes.try_into().map_err(|_| RksvError::InvalidAesKey)?;
        Ok(AesKey(Zeroizing::new(array)))
    }

    /// Liest den Base64-kodierten Schlüssel (Standardalphabet, wie in FinanzOnline).
    pub fn from_base64(text: &str) -> Result<AesKey> {
        let bytes = Zeroizing::new(
            STANDARD
                .decode(text.trim())
                .map_err(|_| RksvError::InvalidAesKey)?,
        );
        AesKey::from_bytes(&bytes)
    }

    /// Erzeugt einen neuen Schlüssel aus der Zufallsquelle des Betriebssystems.
    pub fn generate() -> Result<AesKey> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|_| RksvError::Randomness)?;
        Ok(AesKey(bytes))
    }

    /// Base64-Darstellung für die Registrierung in FinanzOnline.
    pub fn to_base64(&self) -> String {
        STANDARD.encode(self.0.as_ref())
    }

    /// Prüfwert laut BMF „Prüfwertberechnung AES-Schlüssel“: erste 3 Bytes von
    /// SHA-256 über den Base64-Text des Schlüssels, Base64 ohne „=“.
    pub fn check_value(&self) -> String {
        aes_key_check_value(&self.to_base64())
    }

    pub(crate) fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for AesKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AesKey(Prüfwert {})", self.check_value())
    }
}

/// Prüfwert direkt aus dem Base64-Text, wie er in FinanzOnline eingegeben wird.
pub fn aes_key_check_value(base64_key: &str) -> String {
    let hash = Sha256::digest(base64_key.as_bytes());
    STANDARD
        .encode(&hash[..AES_CHECK_VALUE_BYTES])
        .replace('=', "")
}

fn truncated_hash_b64(data: &[u8]) -> String {
    let hash = Sha256::digest(data);
    STANDARD.encode(&hash[..CHAIN_VALUE_BYTES])
}

/// Verkettungswert des Startbelegs: SHA-256 der Kassen-ID, erste 8 Bytes, Base64.
pub fn start_chain_value(cash_register_id: &str) -> String {
    truncated_hash_b64(cash_register_id.as_bytes())
}

/// Verkettungswert aus der JWS-Kompaktdarstellung des vorigen Belegs.
pub fn chain_value_of(previous_jws: &str) -> String {
    truncated_hash_b64(previous_jws.as_bytes())
}

fn turnover_iv(cash_register_id: &str, receipt_number: &str) -> [u8; 16] {
    let mut hasher = Sha256::new();
    hasher.update(cash_register_id.as_bytes());
    hasher.update(receipt_number.as_bytes());
    let hash = hasher.finalize();
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&hash[..16]);
    iv
}

fn apply_icm(key: &AesKey, cash_register_id: &str, receipt_number: &str, data: &mut [u8]) {
    let iv = turnover_iv(cash_register_id, receipt_number);
    let mut cipher = Aes256Icm::new(key.bytes().into(), &iv.into());
    cipher.apply_keystream(data);
}

/// Verschlüsselt den Umsatzzähler (Zweierkomplement, Big Endian, `length` Bytes)
/// mit AES-256-ICM. IV = erste 16 Bytes von SHA-256(Kassen-ID ‖ Belegnummer).
pub fn encrypt_turnover(
    key: &AesKey,
    cash_register_id: &str,
    receipt_number: &str,
    turnover_cents: i64,
    length: u8,
) -> Result<String> {
    let length = usize::from(length);
    if !(5..=8).contains(&length) {
        return Err(RksvError::InvalidIdentity(
            "Umsatzzähler-Länge muss 5 bis 8 Bytes betragen".into(),
        ));
    }
    if !turnover_fits(turnover_cents, length as u8) {
        return Err(RksvError::TurnoverOverflow);
    }
    let full = turnover_cents.to_be_bytes();
    let mut data = full[8 - length..].to_vec();
    apply_icm(key, cash_register_id, receipt_number, &mut data);
    Ok(STANDARD.encode(data))
}

/// Entschlüsselt einen Umsatzzähler (5 bis 16 Bytes) zur Prüfung.
pub fn decrypt_turnover(
    key: &AesKey,
    cash_register_id: &str,
    receipt_number: &str,
    encrypted_b64: &str,
) -> Result<i64> {
    let mut data = STANDARD
        .decode(encrypted_b64)
        .map_err(|_| RksvError::MalformedReceipt("Umsatzzähler nicht Base64".into()))?;
    if !(5..=16).contains(&data.len()) {
        return Err(RksvError::MalformedReceipt(
            "Umsatzzähler muss 5 bis 16 Bytes lang sein".into(),
        ));
    }
    apply_icm(key, cash_register_id, receipt_number, &mut data);
    let negative = data[0] & 0x80 != 0;
    let fill = if negative { 0xFF } else { 0x00 };
    let (head, tail) = data.split_at(data.len().saturating_sub(8));
    if head.iter().any(|b| *b != fill) {
        return Err(RksvError::TurnoverOverflow);
    }
    let mut buf = [fill; 8];
    buf[8 - tail.len()..].copy_from_slice(tail);
    let value = i64::from_be_bytes(buf);
    if (value < 0) != negative {
        return Err(RksvError::TurnoverOverflow);
    }
    Ok(value)
}

/// Prüft, ob ein Zählerstand in `length` Bytes Zweierkomplement passt.
pub fn turnover_fits(turnover_cents: i64, length: u8) -> bool {
    if length >= 8 {
        return true;
    }
    let bits = u32::from(length) * 8 - 1;
    let limit = 1i64 << bits;
    (-limit..limit).contains(&turnover_cents)
}

const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

/// Liest einen öffentlichen P-256-Schlüssel aus SEC1-Punkt, SubjectPublicKeyInfo
/// oder einem X.509-Zertifikat (DER).
pub fn verifying_key_from_der(der: &[u8]) -> Result<VerifyingKey> {
    if der.first() == Some(&0x04) && der.len() == 65 {
        return VerifyingKey::from_sec1_bytes(der).map_err(|_| RksvError::InvalidPublicKey);
    }
    let start = der
        .windows(P256_SPKI_PREFIX.len())
        .position(|w| w == P256_SPKI_PREFIX)
        .ok_or(RksvError::InvalidPublicKey)?
        + P256_SPKI_PREFIX.len();
    let point = der
        .get(start..start + 65)
        .ok_or(RksvError::InvalidPublicKey)?;
    VerifyingKey::from_sec1_bytes(point).map_err(|_| RksvError::InvalidPublicKey)
}

/// Wie [`verifying_key_from_der`], aber Base64-kodiert (wie im DEP und bei A-Trust).
pub fn verifying_key_from_base64(text: &str) -> Result<VerifyingKey> {
    let der = STANDARD
        .decode(text.trim())
        .map_err(|_| RksvError::InvalidPublicKey)?;
    verifying_key_from_der(&der)
}

/// Prüft eine ES256-Rohsignatur (r ‖ s) über die JWS-Signatureingabe.
pub fn verify_es256(key: &VerifyingKey, signing_input: &[u8], raw_signature: &[u8]) -> bool {
    if raw_signature.len() != ES256_SIGNATURE_BYTES {
        return false;
    }
    match Signature::from_slice(raw_signature) {
        Ok(signature) => key.verify(signing_input, &signature).is_ok(),
        Err(_) => false,
    }
}

pub(crate) fn b64url(data: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

pub(crate) fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

pub(crate) fn b64std(data: &[u8]) -> String {
    STANDARD.encode(data)
}

pub(crate) fn b64std_decode(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text).ok()
}
