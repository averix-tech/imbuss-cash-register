//! # rksv-core
//!
//! Reine RKSV-Beleglogik (Algorithmensuite R1) für die Imbuss-Bude-Kasse:
//! Belegaufbereitung, JWS-Signatureingabe, QR-Nutzdaten, Verkettung,
//! AES-256-ICM-Umsatzzähler, AES-Prüfwert und DEP-Export samt Prüfung.
//!
//! Die Bibliothek greift weder auf Datenbank noch Geräte zu. Die Signatur
//! liefert der Aufrufer (Signaturkarte, HSM oder Cloud-Dienst) als ES256-
//! Rohsignatur; ein Ausfall wird ausdrücklich gemeldet und nie durch eine
//! Ersatzsignatur verdeckt. Siehe `README.md` für Ablauf und Beispiele.

pub mod amounts;
pub mod crypto;
pub mod dep;
pub mod error;
pub mod receipt;
pub mod time;

pub use amounts::{
    bucket_for_permille, format_amount, parse_amount, RateGross, TaxBucket, TaxSums,
};
pub use crypto::{
    aes_key_check_value, chain_value_of, decrypt_turnover, encrypt_turnover, start_chain_value,
    verify_es256, verifying_key_from_base64, verifying_key_from_der, AesKey,
};
pub use dep::{
    build_dep, export_dep_json, validate_dep, DepCheckOptions, DepEntry, DepExport, DepGroup,
    DepIssue, DepReport,
};
pub use error::{Result, RksvError};
pub use p256::ecdsa::VerifyingKey;
pub use receipt::{
    prepare_receipt, qr_from_jws, ChainState, OutageState, ParsedReceipt, PreparedReceipt,
    ReceiptInput, ReceiptKind, RegisterIdentity, SignatureOutcome, SignedReceipt, SigningDevice,
    TurnoverField, JWS_HEADER_B64, OUTAGE_SIGNATURE, STORNO_MARKER, SUITE, TRAINING_MARKER,
};
pub use time::{vienna_local_time, vienna_unix_millis};
