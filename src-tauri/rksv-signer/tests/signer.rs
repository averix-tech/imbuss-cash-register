//! Testdaten für Erfolg, Ausfall und Wiederverbindung (siehe TESTDATEN.md).
//! Alle Schlüssel entstehen zur Laufzeit im Simulator.

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::Signature;
use rksv_signer::simulator::{
    simulator, simulator_issuer_mapping, SimFault, SimulatedCard, SimulatorHandle,
    SimulatorOptions, SIMULATOR_DEFAULT_PIN,
};
use rksv_signer::{
    CardCertificate, CardProfile, DeviceState, RksvCardSigner, SignerConfig, SignerError,
    UnavailableReason,
};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// JWS-Signatureingabe eines Beispielbelegs (Header `{"alg":"ES256"}`).
const INPUT: &[u8] = b"eyJhbGciOiJFUzI1NiJ9.X1IxLUFUMTAwX0lNQlVTUy0xXzFfMjAyNi0wNy0wNlQxMjowMDowMF8wLDAwXzAsMDBfMCwwMF8wLDAwXzAsMDBfQUFBQUFBQUFfN2E4NF9BQUFBQUFBQUFBQT0";

const PROFILES: [CardProfile; 3] = [
    CardProfile::Acos,
    CardProfile::CardOs53,
    CardProfile::AcosId,
];

fn config(pin: Option<&str>) -> SignerConfig {
    SignerConfig {
        pin: pin.map(|p| Zeroizing::new(p.to_string())),
        expected_serial_hex: None,
        issuers: vec![simulator_issuer_mapping()],
    }
}

fn setup_with(
    options: &SimulatorOptions,
    config: SignerConfig,
) -> (RksvCardSigner<SimulatedCard>, SimulatorHandle) {
    let (card, handle) = simulator(options).unwrap();
    (RksvCardSigner::new(card, config), handle)
}

fn setup(profile: CardProfile) -> (RksvCardSigner<SimulatedCard>, SimulatorHandle) {
    setup_with(
        &SimulatorOptions::new(profile),
        config(Some(SIMULATOR_DEFAULT_PIN)),
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

fn verify(handle: &SimulatorHandle, signature: &[u8; 64]) {
    let key = handle.verifying_key().unwrap();
    key.verify(INPUT, &Signature::from_slice(signature).unwrap())
        .expect("Signatur gültig");
}

#[test]
fn success_status_and_identity_for_all_card_generations() {
    for profile in PROFILES {
        let (mut signer, handle) = setup(profile);
        let status = signer.status();
        assert_eq!(
            status.state,
            DeviceState::Ready,
            "{profile:?}: {}",
            status.message
        );
        assert!(status.simulated);
        assert_eq!(status.card, Some(profile));
        let info = signer.device_info().unwrap();
        assert_eq!(info.zda_id, "AT100");
        assert_eq!(info.certificate_serial_hex, "7684d8f2");
        assert_eq!(info.certificate_serial_decimal, "1988417778");
        assert_eq!(info.certificate_der, handle.certificate_der().unwrap());
        assert!(info.simulated);
        assert_eq!(signer.zda_id().unwrap(), "AT100");
        assert_eq!(signer.certificate_serial_hex().unwrap(), "7684d8f2");

        let signature = signer.sign_es256(INPUT).unwrap();
        verify(&handle, &signature);
        assert_eq!(handle.signature_count(), 1);
    }
}

/// Dokumentierte Kommandofolgen laut A-Trust-Handbuch; der übergebene Hash ist
/// genau SHA-256(Signatureingabe) – kein zweites Hashen.
#[test]
fn documented_apdu_sequences_and_single_hashing() {
    let hash = Sha256::digest(INPUT);
    let hash_hex = hex(&hash);

    let (mut signer, handle) = setup(CardProfile::CardOs53);
    signer.device_info().unwrap();
    handle.clear_log();
    signer.sign_es256(INPUT).unwrap();
    let log: Vec<String> = handle.apdu_log().iter().map(|a| hex(a)).collect();
    assert_eq!(
        log,
        vec![
            "00A4000C023F00".to_string(),
            "00A4000C02DF01".into(),
            "002000810826123456FFFFFFFF".into(),
            format!("002A9E9A20{hash_hex}40"),
        ]
    );

    let (mut signer, handle) = setup(CardProfile::Acos);
    signer.device_info().unwrap();
    handle.clear_log();
    signer.sign_es256(INPUT).unwrap();
    let log: Vec<String> = handle.apdu_log().iter().map(|a| hex(a)).collect();
    assert_eq!(
        log,
        vec![
            "00A4000C023F00".to_string(),
            "00A4000C02DF70".into(),
            "002241B606840188800144".into(),
            "00200081083132333435360000".into(),
            format!("002A908120{hash_hex}"),
            "002A9E9A00".into(),
        ]
    );

    let (mut signer, handle) = setup(CardProfile::AcosId);
    signer.device_info().unwrap();
    handle.clear_log();
    signer.sign_es256(INPUT).unwrap();
    let verify_apdu = hex(&handle.apdu_log()[2]);
    assert_eq!(verify_apdu, "0020008A0826123456FFFFFFFF");

    // Folgesignaturen ohne erneute Auswahl (schnellerer Ablauf laut Handbuch).
    handle.clear_log();
    signer.sign_es256(INPUT).unwrap();
    let log = handle.apdu_log();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0][1], 0x20);
    assert_eq!(log[1][1], 0x2A);
}

#[test]
fn four_digit_pin_blocks() {
    let mut options = SimulatorOptions::new(CardProfile::CardOs53);
    options.pin = "1234".into();
    let (mut signer, handle) = setup_with(&options, config(Some("1234")));
    signer.sign_es256(INPUT).unwrap();
    assert!(handle
        .apdu_log()
        .iter()
        .any(|a| hex(a) == "0020008108241234FFFFFFFFFF"));

    let mut options = SimulatorOptions::new(CardProfile::Acos);
    options.pin = "1234".into();
    let (mut signer, handle) = setup_with(&options, config(Some("1234")));
    signer.sign_es256(INPUT).unwrap();
    assert!(handle
        .apdu_log()
        .iter()
        .any(|a| hex(a) == "00200081083132333400000000"));
}

#[test]
fn invalid_signatures_are_detected_never_replaced() {
    for fault in [
        SimFault::DoubleHash,
        SimFault::CorruptSignature,
        SimFault::ForeignKey,
    ] {
        for profile in PROFILES {
            let (mut signer, handle) = setup(profile);
            handle.set_fault(fault);
            assert_eq!(
                signer.sign_es256(INPUT).unwrap_err(),
                SignerError::InvalidSignature,
                "{fault:?} {profile:?}"
            );
            // Nach Behebung signiert dieselbe Sitzung wieder korrekt.
            handle.set_fault(SimFault::None);
            let signature = signer.sign_es256(INPUT).unwrap();
            verify(&handle, &signature);
        }
    }
}

#[test]
fn der_encoded_card_answer_is_normalized_to_r_s() {
    let (mut signer, handle) = setup(CardProfile::CardOs53);
    handle.set_fault(SimFault::DerEncodedSignature);
    let signature = signer.sign_es256(INPUT).unwrap();
    assert_eq!(signature.len(), 64);
    verify(&handle, &signature);
}

#[test]
fn hash_or_arbitrary_bytes_are_rejected_as_input() {
    let (mut signer, handle) = setup(CardProfile::AcosId);
    let digest = Sha256::digest(INPUT);
    for bad in [&digest[..], b"", b"nur-ein-teil", b"a.b.c", b"ey J.abc"] {
        assert!(matches!(
            signer.sign_es256(bad).unwrap_err(),
            SignerError::InvalidInput(_)
        ));
    }
    assert!(handle.apdu_log().is_empty());
}

#[test]
fn missing_configuration_is_typed() {
    let (mut signer, handle) =
        setup_with(&SimulatorOptions::new(CardProfile::AcosId), config(None));
    let status = signer.status();
    assert_eq!(status.state, DeviceState::NotConfigured);
    // Kartendaten sind für die Registrierung trotzdem lesbar.
    assert_eq!(status.certificate_serial_hex.as_deref(), Some("7684d8f2"));
    assert!(matches!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::NotConfigured(_)
    ));
    signer.set_config(config(Some("12a4")));
    assert!(matches!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::NotConfigured(_)
    ));
    assert_eq!(handle.signature_count(), 0);
    assert_eq!(handle.pin_retries_left(), Some(3));
}

#[test]
fn wrong_cards_are_typed() {
    // Fremde Karte (unbekannte ATR)
    let (mut signer, handle) = setup(CardProfile::AcosId);
    handle.insert_foreign_card();
    assert!(matches!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::WrongCard(_)
    ));
    assert_eq!(signer.status().state, DeviceState::WrongCard);

    // Aussteller nicht als Vertrauensdiensteanbieter hinterlegt (Standard: nur A-Trust)
    let (card, _handle) = simulator(&SimulatorOptions::new(CardProfile::AcosId)).unwrap();
    let mut strict = RksvCardSigner::new(
        card,
        SignerConfig {
            pin: Some(Zeroizing::new(SIMULATOR_DEFAULT_PIN.into())),
            ..SignerConfig::default()
        },
    );
    assert!(matches!(
        strict.device_info().unwrap_err(),
        SignerError::WrongCard(_)
    ));

    // Andere Seriennummer als bei der Inbetriebnahme registriert
    let mut cfg = config(Some(SIMULATOR_DEFAULT_PIN));
    cfg.expected_serial_hex = Some("0xABCDEF".into());
    let (mut signer, handle) = setup_with(&SimulatorOptions::new(CardProfile::CardOs53), cfg);
    assert!(matches!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::WrongCard(_)
    ));
    assert_eq!(handle.signature_count(), 0);
    let mut cfg = config(Some(SIMULATOR_DEFAULT_PIN));
    cfg.expected_serial_hex = Some("7684D8F2".into());
    signer.set_config(cfg);
    signer.sign_es256(INPUT).unwrap();

    // Kartentausch während des Betriebs
    let (mut signer, handle) = setup(CardProfile::AcosId);
    signer.sign_es256(INPUT).unwrap();
    let mut other = SimulatorOptions::new(CardProfile::AcosId);
    other.serial = 0x1234;
    handle.insert_other_card(&other).unwrap();
    assert!(matches!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::WrongCard(_)
    ));
    // Nur die Signatur vor dem Tausch wurde erzeugt.
    assert_eq!(handle.signature_count(), 1);
}

#[test]
fn unavailable_unit_is_typed_and_produces_no_signature() {
    let (mut signer, handle) = setup(CardProfile::CardOs53);
    handle.set_reader_present(false);
    assert_eq!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::Unavailable(UnavailableReason::NoReader)
    );
    assert_eq!(signer.status().state, DeviceState::NoReader);
    handle.set_reader_present(true);

    signer.sign_es256(INPUT).unwrap();
    handle.remove_card();
    assert_eq!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::Unavailable(UnavailableReason::NoCard)
    );
    assert_eq!(signer.status().state, DeviceState::NoCard);

    handle.insert_card();
    handle.fail_next_transmits(100);
    assert!(matches!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::Unavailable(UnavailableReason::Service(_))
    ));
    handle.fail_next_transmits(0);
    handle.set_fault(SimFault::SignCommandFails);
    assert_eq!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::Unavailable(UnavailableReason::CardStatus(0x6982))
    );
    assert_eq!(handle.signature_count(), 1);
}

#[test]
fn reconnection_after_reset_removal_and_transient_errors() {
    let (mut signer, handle) = setup(CardProfile::AcosId);
    signer.sign_es256(INPUT).unwrap();
    let connects = handle.connect_count();

    // Kartenreset mitten im Betrieb: genau eine automatische Wiederverbindung.
    handle.reset_card();
    let signature = signer.sign_es256(INPUT).unwrap();
    verify(&handle, &signature);
    assert_eq!(handle.connect_count(), connects + 1);

    // Einzelner Übertragungsfehler wird durch die Wiederverbindung abgefangen.
    handle.fail_next_transmits(1);
    signer.sign_es256(INPUT).unwrap();

    // Karte gezogen und wieder gesteckt: Status wechselt, danach wieder bereit.
    handle.remove_card();
    assert_eq!(signer.status().state, DeviceState::NoCard);
    handle.insert_card();
    assert_eq!(signer.status().state, DeviceState::Ready);
    signer.sign_es256(INPUT).unwrap();

    // Ausdrückliche Wiederverbindung (z. B. vom Statusdialog)
    signer.reconnect().unwrap();
    signer.sign_es256(INPUT).unwrap();
    assert_eq!(handle.signature_count(), 5);
}

#[test]
fn wrong_pin_stops_further_attempts() {
    let mut options = SimulatorOptions::new(CardProfile::CardOs53);
    options.pin = "654321".into();
    let (mut signer, handle) = setup_with(&options, config(Some(SIMULATOR_DEFAULT_PIN)));
    assert_eq!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::WrongPin {
            retries_left: Some(2)
        }
    );
    // Keine automatische Wiederholung, die die Karte sperren würde.
    let sent = handle.apdu_log().len();
    assert_eq!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::WrongPin {
            retries_left: Some(2)
        }
    );
    assert_eq!(handle.apdu_log().len(), sent);
    assert_eq!(handle.pin_retries_left(), Some(2));
    assert_eq!(signer.status().state, DeviceState::PinProblem);

    signer.set_config(config(Some("654321")));
    signer.sign_es256(INPUT).unwrap();
    assert_eq!(handle.pin_retries_left(), Some(3));

    let mut options = SimulatorOptions::new(CardProfile::Acos);
    options.pin_retries = 1;
    let (mut signer, _handle) = setup_with(&options, config(Some("000000")));
    assert_eq!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::PinBlocked
    );
    signer.set_config(config(Some(SIMULATOR_DEFAULT_PIN)));
    assert_eq!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::PinBlocked
    );
}

#[test]
fn certificate_validity_is_enforced() {
    let mut options = SimulatorOptions::new(CardProfile::AcosId);
    options.valid_from = 1_600_000_000;
    options.valid_until = 1_700_000_000;
    let (mut signer, handle) = setup_with(&options, config(Some(SIMULATOR_DEFAULT_PIN)));
    assert!(matches!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::CertificateNotValid(_)
    ));
    assert_eq!(signer.status().state, DeviceState::CertificateNotValid);
    assert_eq!(handle.signature_count(), 0);

    let (signer, _h) = setup(CardProfile::AcosId);
    let mut signer = signer.with_clock(|| 0);
    assert!(matches!(
        signer.sign_es256(INPUT).unwrap_err(),
        SignerError::CertificateNotValid(_)
    ));
}

#[test]
fn certificate_file_padding_is_trimmed() {
    let (_card, handle) = simulator(&SimulatorOptions::new(CardProfile::Acos)).unwrap();
    let mut der = handle.certificate_der().unwrap();
    let len = der.len();
    der.extend_from_slice(&[0xFF; 300]);
    let cert = CardCertificate::from_der(&der).unwrap();
    assert_eq!(cert.der().len(), len);
    assert_eq!(cert.serial_hex(), "7684d8f2");
    assert!(CardCertificate::from_der(&[0x30, 0x05, 0x01]).is_err());
}

/// Ende-zu-Ende mit der RKSV-Beleglogik: Kartensignatur wird von rksv-core
/// akzeptiert, Ausfall bleibt ausdrücklich gekennzeichnet.
#[test]
fn end_to_end_with_rksv_core() {
    use rksv_core::{
        prepare_receipt, AesKey, ChainState, ReceiptInput, ReceiptKind, RegisterIdentity,
        SignatureOutcome, SigningDevice, TaxSums,
    };
    let (mut signer, handle) = setup(CardProfile::AcosId);
    let info = signer.device_info().unwrap();
    let register = RegisterIdentity::new("IMBUSS-1", AesKey::generate().unwrap(), 8).unwrap();
    let device = SigningDevice::new(
        &info.zda_id,
        &info.certificate_serial_hex,
        info.verifying_key,
    )
    .unwrap();
    let mut state = ChainState::new();
    let mut clock = 1_783_332_000_000i64;
    let mut issue = |signer: &mut RksvCardSigner<SimulatedCard>,
                     state: &mut ChainState,
                     nr: &str,
                     kind,
                     amounts| {
        let prepared = prepare_receipt(
            &register,
            &device,
            state,
            &ReceiptInput {
                receipt_number: nr,
                unix_millis: clock,
                kind,
                amounts,
            },
        )
        .unwrap();
        clock += 1000;
        let outcome = match signer.sign_es256(prepared.signing_input().as_bytes()) {
            Ok(sig) => SignatureOutcome::Signed(sig.to_vec()),
            Err(SignerError::Unavailable(_)) => SignatureOutcome::DeviceFailure,
            Err(other) => panic!("{other}"),
        };
        let receipt = prepared.complete(&outcome).unwrap();
        *state = receipt.next_state.clone();
        receipt
    };
    let sale = TaxSums {
        reduced1_cents: 890,
        ..TaxSums::ZERO
    };
    assert!(
        issue(
            &mut signer,
            &mut state,
            "1",
            ReceiptKind::Start,
            TaxSums::ZERO
        )
        .signed
    );
    assert!(issue(&mut signer, &mut state, "2", ReceiptKind::Sale, sale).signed);
    handle.remove_card();
    let failed = issue(&mut signer, &mut state, "3", ReceiptKind::Sale, sale);
    assert!(!failed.signed);
    assert!(state.requires_collective_receipt());
    handle.insert_card();
    assert!(
        issue(
            &mut signer,
            &mut state,
            "4",
            ReceiptKind::Collective,
            TaxSums::ZERO
        )
        .signed
    );
    assert_eq!(state.turnover_cents, 1780);
    assert_eq!(handle.signature_count(), 3);
}
