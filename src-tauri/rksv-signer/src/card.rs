//! Kartenprofile und APDUs laut A-Trust „Cash register smart card – Developer
//! Manual“ V0.3 (github.com/A-Trust/RKSV, `a.sign RK CHIP/APDU Examples`).

use zeroize::Zeroizing;

use crate::error::{Result, SignerError};

/// Unterstützte Generationen der a.sign RK CHIP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardProfile {
    /// Erste Generation (ACOS): MSE + PUT HASH + COMPUTE DIGITAL SIGNATURE.
    Acos,
    /// Zweite Generation (CardOS 5.3).
    CardOs53,
    /// Aktuelle Generation (ACOS ID).
    AcosId,
}

/// ATR-Präfixe aus `CashRegisterSmartCardFactory.cs` von A-Trust.
const ATR_PREFIXES: &[(&str, CardProfile)] = &[
    ("3BBF11008131FE45455041", CardProfile::Acos),
    ("3BBF11008131FE454D4341", CardProfile::Acos),
    (
        "3BDF18008131FE588031B05202046405C903AC73B7B1D422",
        CardProfile::CardOs53,
    ),
    ("3BDF18008131FE58803190", CardProfile::CardOs53),
    (
        "3BDF96FF910131FE4680319052410264050200AC73D622C017",
        CardProfile::AcosId,
    ),
    (
        "3BDF18FF910131FE4680319052410264050200AC73D622C099",
        CardProfile::AcosId,
    ),
    (
        "3BDF97008131FE4680319052410364050201AC73D622C0F8",
        CardProfile::AcosId,
    ),
    (
        "3BDF97008131FE4680319052410464050401AC73D622C0F9",
        CardProfile::AcosId,
    ),
];

pub(crate) const MASTER_FILE: [u8; 2] = [0x3F, 0x00];
/// MANAGE SECURITY ENVIRONMENT-Daten der ACOS-Karte.
pub(crate) const ACOS_MSE_TLV: [u8; 6] = [0x84, 0x01, 0x88, 0x80, 0x01, 0x44];

impl CardProfile {
    /// Erkennt das Kartenprofil anhand der ATR.
    pub fn from_atr(atr: &[u8]) -> Option<CardProfile> {
        let hex = hex_upper(atr);
        ATR_PREFIXES
            .iter()
            .find(|(prefix, _)| hex.starts_with(prefix))
            .map(|(_, profile)| *profile)
    }

    pub fn label(self) -> &'static str {
        match self {
            CardProfile::Acos => "a.sign RK CHIP (ACOS)",
            CardProfile::CardOs53 => "a.sign RK CHIP (CardOS 5.3)",
            CardProfile::AcosId => "a.sign RK CHIP (ACOS ID)",
        }
    }

    /// AIDs, die vorhanden sein müssen (Signatur- und ggf. Entschlüsselungsanwendung).
    pub(crate) fn required_aids(self) -> &'static [&'static [u8]] {
        match self {
            CardProfile::Acos => &[
                &[0xA0, 0x00, 0x00, 0x01, 0x18, 0x45, 0x4E],
                &[0xA0, 0x00, 0x00, 0x01, 0x18, 0x45, 0x43],
            ],
            CardProfile::CardOs53 | CardProfile::AcosId => {
                &[&[0xD0, 0x40, 0x00, 0x00, 0x22, 0x00, 0x01]]
            }
        }
    }

    pub(crate) fn df_sig(self) -> [u8; 2] {
        match self {
            CardProfile::Acos => [0xDF, 0x70],
            CardProfile::CardOs53 | CardProfile::AcosId => [0xDF, 0x01],
        }
    }

    pub(crate) fn ef_certificate(self) -> [u8; 2] {
        match self {
            CardProfile::Acos => [0xC0, 0x02],
            CardProfile::CardOs53 | CardProfile::AcosId => [0xC0, 0x00],
        }
    }

    /// Schlüsselreferenz (P2) des VERIFY-Kommandos.
    pub(crate) fn pin_reference(self) -> u8 {
        match self {
            CardProfile::Acos | CardProfile::CardOs53 => 0x81,
            CardProfile::AcosId => 0x8A,
        }
    }

    /// Benötigt die Karte MSE + PUT HASH (ACOS) statt eines einzelnen Signaturkommandos?
    pub(crate) fn uses_put_hash(self) -> bool {
        self == CardProfile::Acos
    }

    /// PIN-Block: ACOS ASCII mit 0x00 aufgefüllt, sonst ISO-9564 Format 2.
    pub(crate) fn pin_block(self, pin: &str) -> Result<Zeroizing<[u8; 8]>> {
        validate_pin(pin)?;
        let digits = pin.as_bytes();
        let mut block = Zeroizing::new([0u8; 8]);
        match self {
            CardProfile::Acos => block[..digits.len()].copy_from_slice(digits),
            CardProfile::CardOs53 | CardProfile::AcosId => {
                block.fill(0xFF);
                block[0] = 0x20 | digits.len() as u8;
                for (i, d) in digits.iter().enumerate() {
                    let nibble = d - b'0';
                    let byte = &mut block[1 + i / 2];
                    *byte = if i % 2 == 0 {
                        (nibble << 4) | 0x0F
                    } else {
                        (*byte & 0xF0) | nibble
                    };
                }
            }
        }
        Ok(block)
    }
}

/// A-Trust-Karten verwenden 4- oder 6-stellige numerische PINs.
pub fn validate_pin(pin: &str) -> Result<()> {
    if (pin.len() == 4 || pin.len() == 6) && pin.bytes().all(|b| b.is_ascii_digit()) {
        Ok(())
    } else {
        Err(SignerError::NotConfigured(
            "PIN muss aus 4 oder 6 Ziffern bestehen".into(),
        ))
    }
}

pub(crate) fn hex_upper(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// Kurzform (ISO 7816-4) für Kommandos ohne Daten mit erwarteter Antwortlänge.
pub(crate) fn case2(ins: u8, p1: u8, p2: u8, le: u8) -> Vec<u8> {
    vec![0x00, ins, p1, p2, le]
}

/// Kommando mit Daten, ohne erwartete Antwort.
pub(crate) fn case3(ins: u8, p1: u8, p2: u8, data: &[u8]) -> Vec<u8> {
    let mut apdu = vec![0x00, ins, p1, p2, data.len() as u8];
    apdu.extend_from_slice(data);
    apdu
}

/// Kommando mit Daten und erwarteter Antwortlänge.
pub(crate) fn case4(ins: u8, p1: u8, p2: u8, data: &[u8], le: u8) -> Vec<u8> {
    let mut apdu = case3(ins, p1, p2, data);
    apdu.push(le);
    apdu
}

/// Antwort-APDU, zerlegt in Daten und Statuswort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Response {
    pub data: Vec<u8>,
    pub sw: u16,
}

impl Response {
    pub fn parse(raw: &[u8]) -> Option<Response> {
        if raw.len() < 2 {
            return None;
        }
        let (data, sw) = raw.split_at(raw.len() - 2);
        Some(Response {
            data: data.to_vec(),
            sw: u16::from_be_bytes([sw[0], sw[1]]),
        })
    }

    pub fn ok(&self) -> bool {
        self.sw == 0x9000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Die Kodierung direkt prüfen, damit das Simulatorprotokoll nie PIN-Daten erfasst.
    #[test]
    fn documented_pin_blocks() {
        for (profile, four, six) in [
            (CardProfile::Acos, "3132333400000000", "3132333435360000"),
            (
                CardProfile::CardOs53,
                "241234FFFFFFFFFF",
                "26123456FFFFFFFF",
            ),
            (CardProfile::AcosId, "241234FFFFFFFFFF", "26123456FFFFFFFF"),
        ] {
            for (pin, expected) in [("1234", four), ("123456", six)] {
                assert_eq!(
                    hex_upper(profile.pin_block(pin).unwrap().as_ref()),
                    expected
                );
            }
        }
    }
}
