//! # rksv-signer
//!
//! Offline-Signatur für die österreichische RKSV mit der A-Trust a.sign RK CHIP
//! (ACOS, CardOS 5.3, ACOS ID) über PC/SC. Umsetzung nach dem A-Trust
//! „Cash register smart card – Developer Manual“ (APDU-Schnittstelle) und der
//! BMF-Detailspezifikation (ES256, Zertifikat-Seriennummer hexadezimal).
//!
//! * [`RksvCardSigner::sign_es256`] hasht die JWS-Signatureingabe genau einmal
//!   (SHA-256), lässt den Hash auf der Karte signieren, prüft die Signatur mit
//!   dem Kartenzertifikat und liefert R ‖ S (64 Byte).
//! * Fehler sind typisiert ([`SignerError`]); es gibt keinen Ersatz durch
//!   Software- oder Demosignaturen.
//! * Der Transport ist injizierbar ([`CardTransport`]); [`simulator`] bildet die
//!   dokumentierten APDUs für Tests und Vorführungen nach und ist immer als
//!   simuliert gekennzeichnet.
//!
//! Einrichtung, Hardware und Gerätetest: siehe `README.md`.

mod card;
mod certificate;
mod error;
#[cfg(feature = "pcsc")]
mod pcsc_transport;
mod signer;
pub mod simulator;
mod transport;

pub use card::{validate_pin, CardProfile};
pub use certificate::CardCertificate;
pub use error::{Result, SignerError, UnavailableReason};
pub use p256::ecdsa::VerifyingKey;
#[cfg(feature = "pcsc")]
pub use pcsc_transport::PcscTransport;
pub use signer::{
    DeviceInfo, DeviceState, DeviceStatus, IssuerMapping, RksvCardSigner, SignerConfig,
    ES256_SIGNATURE_LEN,
};
pub use transport::{CardTransport, TransportError};
