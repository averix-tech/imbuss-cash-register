//! Auswertung des Signaturzertifikats der Karte.

use der::{Decode, Encode};
use p256::ecdsa::VerifyingKey;
use x509_cert::Certificate;

use crate::error::{Result, SignerError};

/// OID id-ecPublicKey
const EC_PUBLIC_KEY: &str = "1.2.840.10045.2.1";
/// OID prime256v1 / secp256r1
const P256_CURVE: &str = "1.2.840.10045.3.1.7";

/// Gelesenes und geprüftes Signaturzertifikat.
#[derive(Debug, Clone)]
pub struct CardCertificate {
    der: Vec<u8>,
    serial: Vec<u8>,
    issuer: String,
    subject: String,
    not_before_unix: i64,
    not_after_unix: i64,
    verifying_key: VerifyingKey,
}

impl CardCertificate {
    /// Liest ein DER-Zertifikat; überzählige Füllbytes der Kartendatei werden
    /// anhand der DER-Länge abgeschnitten.
    pub fn from_der(raw: &[u8]) -> Result<CardCertificate> {
        let len = der_total_len(raw).ok_or_else(|| {
            SignerError::WrongCard("Zertifikatsdatei enthält kein DER-Zertifikat".into())
        })?;
        let der = raw[..len].to_vec();
        let cert = Certificate::from_der(&der)
            .map_err(|_| SignerError::WrongCard("Zertifikat nicht lesbar".into()))?;
        let tbs = &cert.tbs_certificate;
        let spki = &tbs.subject_public_key_info;
        let curve = spki
            .algorithm
            .parameters
            .as_ref()
            .and_then(|p| p.decode_as::<der::asn1::ObjectIdentifier>().ok())
            .map(|oid| oid.to_string());
        if spki.algorithm.oid.to_string() != EC_PUBLIC_KEY || curve.as_deref() != Some(P256_CURVE) {
            return Err(SignerError::WrongCard(
                "Zertifikat enthält keinen P-256-Schlüssel (ES256)".into(),
            ));
        }
        let verifying_key = VerifyingKey::from_sec1_bytes(spki.subject_public_key.raw_bytes())
            .map_err(|_| SignerError::WrongCard("Öffentlicher Schlüssel ungültig".into()))?;
        let mut serial = tbs.serial_number.as_bytes().to_vec();
        while serial.len() > 1 && serial[0] == 0 {
            serial.remove(0);
        }
        Ok(CardCertificate {
            serial,
            issuer: tbs.issuer.to_string(),
            subject: tbs.subject.to_string(),
            not_before_unix: tbs.validity.not_before.to_unix_duration().as_secs() as i64,
            not_after_unix: tbs.validity.not_after.to_unix_duration().as_secs() as i64,
            verifying_key,
            der: cert
                .to_der()
                .map_err(|_| SignerError::WrongCard("Zertifikat nicht kodierbar".into()))?,
        })
    }

    pub fn der(&self) -> &[u8] {
        &self.der
    }

    /// Seriennummer hexadezimal ohne „0x“ und ohne führende Nullen – so wie
    /// sie laut BMF-Detailfragen im Feld „Zertifikat-Seriennummer“ steht.
    pub fn serial_hex(&self) -> String {
        let hex: String = self.serial.iter().map(|b| format!("{b:02x}")).collect();
        let trimmed = hex.trim_start_matches('0');
        if trimmed.is_empty() {
            "0".into()
        } else {
            trimmed.into()
        }
    }

    /// Seriennummer dezimal (Anzeige der A-Trust-Aktivierungssoftware).
    pub fn serial_decimal(&self) -> String {
        let mut digits: Vec<u8> = vec![0];
        for byte in &self.serial {
            let mut carry = u32::from(*byte);
            for d in digits.iter_mut() {
                let value = u32::from(*d) * 256 + carry;
                *d = (value % 10) as u8;
                carry = value / 10;
            }
            while carry > 0 {
                digits.push((carry % 10) as u8);
                carry /= 10;
            }
        }
        while digits.len() > 1 && digits.last() == Some(&0) {
            digits.pop();
        }
        digits.iter().rev().map(|d| char::from(b'0' + d)).collect()
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn not_before_unix(&self) -> i64 {
        self.not_before_unix
    }

    pub fn not_after_unix(&self) -> i64 {
        self.not_after_unix
    }

    pub fn verifying_key(&self) -> &VerifyingKey {
        &self.verifying_key
    }
}

/// Gesamtlänge eines DER-Elements (Tag + Länge + Inhalt) am Pufferanfang.
fn der_total_len(raw: &[u8]) -> Option<usize> {
    if raw.first() != Some(&0x30) {
        return None;
    }
    let first = *raw.get(1)?;
    let (header, content) = if first < 0x80 {
        (2usize, usize::from(first))
    } else {
        let count = usize::from(first & 0x7F);
        if count == 0 || count > 4 {
            return None;
        }
        let bytes = raw.get(2..2 + count)?;
        let len = bytes
            .iter()
            .fold(0usize, |acc, b| (acc << 8) | usize::from(*b));
        (2 + count, len)
    };
    let total = header.checked_add(content)?;
    (total <= raw.len()).then_some(total)
}
