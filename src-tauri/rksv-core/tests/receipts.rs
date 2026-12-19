//! Belegarten, negative Beträge, Trainingszähler, Ausfallketten und DEP-Prüfung
//! mit zur Laufzeit erzeugten Schlüsseln (keine festen Testschlüssel).

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use rksv_core::{
    decrypt_turnover, export_dep_json, format_amount, parse_amount, prepare_receipt, validate_dep,
    vienna_local_time, vienna_unix_millis, AesKey, ChainState, DepCheckOptions, DepEntry,
    DepExport, ParsedReceipt, PreparedReceipt, RateGross, ReceiptInput, ReceiptKind,
    RegisterIdentity, RksvError, SignatureOutcome, SignedReceipt, SigningDevice, TaxSums,
    TurnoverField, OUTAGE_SIGNATURE, STORNO_MARKER, TRAINING_MARKER,
};

const KASSE: &str = "IMBUSS-1";
const T0: i64 = 1_783_332_000_000; // 2026-07-06T10:00:00Z

struct Fixture {
    register: RegisterIdentity,
    device: SigningDevice,
    signer: SigningKey,
    state: ChainState,
    receipts: Vec<SignedReceipt>,
    next_number: u32,
    clock: i64,
}

fn random_signer() -> SigningKey {
    loop {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).unwrap();
        if let Ok(key) = SigningKey::from_slice(&bytes) {
            return key;
        }
    }
}

impl Fixture {
    fn new() -> Fixture {
        let signer = random_signer();
        let device =
            SigningDevice::new("AT0", "U:ATU12345678-K1", *signer.verifying_key()).unwrap();
        let register = RegisterIdentity::new(KASSE, AesKey::generate().unwrap(), 8).unwrap();
        Fixture {
            register,
            device,
            signer,
            state: ChainState::new(),
            receipts: Vec::new(),
            next_number: 1,
            clock: T0,
        }
    }

    fn prepare(
        &mut self,
        kind: ReceiptKind,
        amounts: TaxSums,
    ) -> Result<PreparedReceipt, RksvError> {
        let number = self.next_number.to_string();
        let input = ReceiptInput {
            receipt_number: &number,
            unix_millis: self.clock,
            kind,
            amounts,
        };
        prepare_receipt(&self.register, &self.device, &self.state, &input)
    }

    fn sign(&self, prepared: &PreparedReceipt) -> SignatureOutcome {
        let signature: Signature = self.signer.sign(prepared.signing_input().as_bytes());
        SignatureOutcome::Signed(signature.to_bytes().to_vec())
    }

    fn accept(&mut self, receipt: SignedReceipt) -> SignedReceipt {
        self.state = receipt.next_state.clone();
        self.receipts.push(receipt.clone());
        self.next_number += 1;
        self.clock += 60_000;
        receipt
    }

    fn signed(&mut self, kind: ReceiptKind, amounts: TaxSums) -> SignedReceipt {
        let prepared = self.prepare(kind, amounts).unwrap();
        let receipt = prepared.complete(&self.sign(&prepared)).unwrap();
        self.accept(receipt)
    }

    fn failed(&mut self, kind: ReceiptKind, amounts: TaxSums) -> SignedReceipt {
        let prepared = self.prepare(kind, amounts).unwrap();
        let receipt = prepared.complete(&SignatureOutcome::DeviceFailure).unwrap();
        self.accept(receipt)
    }

    fn dep_json(&self) -> String {
        let entries: Vec<DepEntry> = self
            .receipts
            .iter()
            .map(|r| DepEntry {
                jws: r.jws.clone(),
                certificate: String::new(),
                ca_certificates: Vec::new(),
            })
            .collect();
        export_dep_json(&entries).unwrap()
    }

    fn options(&self) -> DepCheckOptions {
        DepCheckOptions {
            aes_key: Some(self.register.aes_key().clone()),
            verifying_keys: [(
                self.device.certificate_serial().to_string(),
                *self.device.verifying_key(),
            )]
            .into(),
            expect_start_receipt: true,
        }
    }

    fn counter_of(&self, receipt: &SignedReceipt) -> i64 {
        let parsed = ParsedReceipt::from_jws(&receipt.jws).unwrap();
        let TurnoverField::Encrypted(enc) = parsed.turnover else {
            panic!("kein verschlüsselter Zähler")
        };
        decrypt_turnover(self.register.aes_key(), KASSE, &parsed.receipt_number, &enc).unwrap()
    }
}

fn sale(normal: i64, reduced1: i64, special: i64) -> TaxSums {
    TaxSums {
        normal_cents: normal,
        reduced1_cents: reduced1,
        special_cents: special,
        ..TaxSums::ZERO
    }
}

#[test]
fn full_lifecycle_produces_valid_dep() {
    let mut f = Fixture::new();
    let start = f.signed(ReceiptKind::Start, TaxSums::ZERO);
    assert!(start.signed);
    assert_eq!(f.counter_of(&start), 0);

    let amounts = TaxSums::from_rates(&[
        RateGross {
            vat_permille: 200,
            gross_cents: 450,
        },
        RateGross {
            vat_permille: 100,
            gross_cents: 890,
        },
        RateGross {
            vat_permille: 130,
            gross_cents: 120,
        },
        RateGross {
            vat_permille: 0,
            gross_cents: 50,
        },
        RateGross {
            vat_permille: 49,
            gross_cents: 199,
        },
        RateGross {
            vat_permille: 190,
            gross_cents: 1,
        },
    ])
    .unwrap();
    let s = f.signed(ReceiptKind::Sale, amounts);
    assert!(
        s.qr_code.contains("_4,50_8,90_1,20_0,50_2,00_"),
        "{}",
        s.qr_code
    );
    assert_eq!(f.counter_of(&s), 1710);

    let training = f.signed(ReceiptKind::Training, sale(999, 0, 0));
    assert_eq!(training.turnover_after_cents, 1710);
    assert!(training.qr_code.contains(&format!("_{TRAINING_MARKER}_")));

    let storno = f.signed(ReceiptKind::Cancellation, sale(-450, 0, 0));
    assert!(storno
        .qr_code
        .contains(&format!("_-4,50_0,00_0,00_0,00_0,00_{STORNO_MARKER}_")));
    assert_eq!(storno.turnover_after_cents, 1260);

    let monthly = f.signed(ReceiptKind::Monthly, TaxSums::ZERO);
    assert_eq!(f.counter_of(&monthly), 1260);
    let annual = f.signed(ReceiptKind::Annual, TaxSums::ZERO);
    assert_eq!(f.counter_of(&annual), 1260);
    f.signed(ReceiptKind::Zero, TaxSums::ZERO);
    let closing = f.signed(ReceiptKind::Closing, TaxSums::ZERO);
    assert!(closing.next_state.closed);
    assert_eq!(
        f.prepare(ReceiptKind::Sale, sale(100, 0, 0)).unwrap_err(),
        RksvError::RegisterClosed
    );

    let report = validate_dep(&f.dep_json(), &f.options());
    assert!(report.is_valid(), "{:#?}", report.issues);
    assert_eq!(report.receipt_count, 8);
    assert_eq!(report.signed_count, 8);
    assert_eq!(report.training_count, 1);
    assert_eq!(report.storno_count, 1);
    assert_eq!(report.final_turnover_cents, Some(1260));
}

#[test]
fn receipt_layout_and_chaining() {
    let mut f = Fixture::new();
    let start = f.signed(ReceiptKind::Start, TaxSums::ZERO);
    let parsed = ParsedReceipt::from_qr(&start.qr_code).unwrap();
    assert_eq!(parsed.zda_id, "AT0");
    assert_eq!(parsed.cash_register_id, KASSE);
    assert_eq!(parsed.local_time, "2026-07-06T12:00:00");
    assert_eq!(parsed.chain_value, rksv_core::start_chain_value(KASSE));
    assert!(start
        .qr_code
        .starts_with("_R1-AT0_IMBUSS-1_1_2026-07-06T12:00:00_0,00_0,00_0,00_0,00_0,00_"));
    assert!(start.jws.starts_with("eyJhbGciOiJFUzI1NiJ9."));

    let next = f.signed(ReceiptKind::Sale, sale(350, 0, 0));
    let parsed_next = ParsedReceipt::from_jws(&next.jws).unwrap();
    assert_eq!(
        parsed_next.chain_value,
        rksv_core::chain_value_of(&start.jws)
    );
    assert!(parsed_next.verify(f.device.verifying_key()));
    assert_eq!(rksv_core::qr_from_jws(&next.jws).unwrap(), next.qr_code);
}

#[test]
fn negative_amounts_reduce_turnover_and_stay_encryptable() {
    let mut f = Fixture::new();
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    let refund = f.signed(ReceiptKind::Sale, sale(-1234, -5, 0));
    assert!(refund.qr_code.contains("_-12,34_-0,05_0,00_0,00_0,00_"));
    assert_eq!(refund.turnover_after_cents, -1239);
    assert_eq!(f.counter_of(&refund), -1239);
    let storno = f.signed(ReceiptKind::Cancellation, sale(-1, 0, 0));
    assert_eq!(storno.turnover_after_cents, -1240);
    let zero = f.signed(ReceiptKind::Zero, TaxSums::ZERO);
    assert_eq!(f.counter_of(&zero), -1240);
    assert!(validate_dep(&f.dep_json(), &f.options()).is_valid());
}

#[test]
fn training_never_changes_counter() {
    let mut f = Fixture::new();
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    f.signed(ReceiptKind::Sale, sale(1000, 0, 0));
    for amount in [500, -300, 0, 12_345] {
        let t = f.signed(ReceiptKind::Training, sale(amount, 0, 0));
        assert_eq!(t.turnover_after_cents, 1000);
        assert_eq!(t.next_state.turnover_cents, 1000);
    }
    let check = f.signed(ReceiptKind::Zero, TaxSums::ZERO);
    assert_eq!(f.counter_of(&check), 1000);
}

#[test]
fn outage_chain_requires_collective_receipt() {
    let mut f = Fixture::new();
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    let first = f.failed(ReceiptKind::Sale, sale(420, 0, 0));
    assert!(!first.signed);
    assert!(first
        .qr_code
        .ends_with("_U2ljaGVyaGVpdHNlaW5yaWNodHVuZyBhdXNnZWZhbGxlbg=="));
    assert!(first
        .jws
        .ends_with(".U2ljaGVyaGVpdHNlaW5yaWNodHVuZyBhdXNnZWZhbGxlbg"));
    let outage = first.next_state.outage.clone().unwrap();
    assert_eq!(outage.first_receipt_number, "2");
    assert_eq!(outage.since_unix_millis, T0 + 60_000);

    f.failed(ReceiptKind::Cancellation, sale(-420, 0, 0));
    f.failed(ReceiptKind::Training, sale(100, 0, 0));
    let last = f.failed(ReceiptKind::Sale, sale(990, 0, 0));
    assert_eq!(last.next_state.outage.as_ref().unwrap().receipt_count, 4);
    assert_eq!(last.turnover_after_cents, 990);
    assert!(f.state.requires_collective_receipt());

    // Nullbelege dürfen nicht ohne Signatur entstehen.
    for kind in [
        ReceiptKind::Zero,
        ReceiptKind::Monthly,
        ReceiptKind::Annual,
        ReceiptKind::Collective,
        ReceiptKind::Closing,
    ] {
        let prepared = f.prepare(kind, TaxSums::ZERO).unwrap();
        assert_eq!(
            prepared
                .complete(&SignatureOutcome::DeviceFailure)
                .unwrap_err(),
            RksvError::SignatureRequired(kind.label())
        );
    }
    // Signiert nur als Sammelbeleg; der aufbereitete Verkauf bleibt als Ausfallbeleg abschließbar.
    let prepared = f.prepare(ReceiptKind::Sale, sale(100, 0, 0)).unwrap();
    assert_eq!(
        prepared.complete(&f.sign(&prepared)).unwrap_err(),
        RksvError::CollectiveReceiptRequired
    );
    let collective = f.signed(ReceiptKind::Collective, TaxSums::ZERO);
    assert!(collective.signed);
    assert!(collective.next_state.outage.is_none());
    assert_eq!(f.counter_of(&collective), 990);
    f.signed(ReceiptKind::Sale, sale(10, 0, 0));

    let report = validate_dep(&f.dep_json(), &f.options());
    assert!(report.is_valid(), "{:#?}", report.issues);
    assert_eq!(report.outage_count, 4);
    assert_eq!(report.final_turnover_cents, Some(1000));
}

#[test]
fn dep_check_flags_missing_collective_receipt() {
    let mut f = Fixture::new();
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    f.failed(ReceiptKind::Sale, sale(100, 0, 0));
    // Fremde Kasse, die den Sammelbeleg auslässt: Zustand manuell zurücksetzen.
    f.state.outage = None;
    f.signed(ReceiptKind::Sale, sale(200, 0, 0));
    let report = validate_dep(&f.dep_json(), &f.options());
    assert!(report
        .issues
        .iter()
        .any(|i| i.message.contains("Sammelbeleg")));
}

#[test]
fn start_receipt_cannot_be_unsigned() {
    let mut f = Fixture::new();
    let prepared = f.prepare(ReceiptKind::Start, TaxSums::ZERO).unwrap();
    assert_eq!(
        prepared
            .complete(&SignatureOutcome::DeviceFailure)
            .unwrap_err(),
        RksvError::SignatureRequired("Startbeleg")
    );
    assert!(!f.state.is_started());
}

#[test]
fn invalid_signatures_are_rejected_not_replaced() {
    let mut f = Fixture::new();
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    let prepared = f.prepare(ReceiptKind::Sale, sale(500, 0, 0)).unwrap();

    let other: Signature = random_signer().sign(prepared.signing_input().as_bytes());
    let attempts = [
        SignatureOutcome::Signed(other.to_bytes().to_vec()),
        SignatureOutcome::Signed(vec![0u8; 64]),
        SignatureOutcome::Signed(vec![1u8; 63]),
        SignatureOutcome::Signed(OUTAGE_SIGNATURE.to_vec()),
    ];
    for attempt in &attempts {
        assert_eq!(
            prepared.complete(attempt).unwrap_err(),
            RksvError::InvalidSignature
        );
    }
    // Signatur über anderen Inhalt (anderer Betrag) passt nicht.
    let tampered = f.prepare(ReceiptKind::Sale, sale(501, 0, 0)).unwrap();
    assert_eq!(
        prepared.complete(&f.sign(&tampered)).unwrap_err(),
        RksvError::InvalidSignature
    );
    // Danach regulär signierbar.
    let ok = prepared.complete(&f.sign(&prepared)).unwrap();
    assert!(ok.signed);
}

#[test]
fn state_and_input_validation() {
    let mut f = Fixture::new();
    assert_eq!(
        f.prepare(ReceiptKind::Sale, sale(1, 0, 0)).unwrap_err(),
        RksvError::NotStarted
    );
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    assert_eq!(
        f.prepare(ReceiptKind::Start, TaxSums::ZERO).unwrap_err(),
        RksvError::AlreadyStarted
    );
    for kind in [ReceiptKind::Monthly, ReceiptKind::Annual, ReceiptKind::Zero] {
        assert_eq!(
            f.prepare(kind, sale(1, 0, 0)).unwrap_err(),
            RksvError::AmountsMustBeZero(kind.label())
        );
    }
    let input = |nr: &'static str, ms: i64| ReceiptInput {
        receipt_number: nr,
        unix_millis: ms,
        kind: ReceiptKind::Sale,
        amounts: sale(100, 0, 0),
    };
    let err =
        |nr, ms| prepare_receipt(&f.register, &f.device, &f.state, &input(nr, ms)).unwrap_err();
    assert!(matches!(
        err("1", T0 + 1),
        RksvError::InvalidReceiptNumber(_)
    ));
    assert!(matches!(
        err("A_1", T0 + 1),
        RksvError::InvalidReceiptNumber(_)
    ));
    assert!(matches!(
        err("", T0 + 1),
        RksvError::InvalidReceiptNumber(_)
    ));
    assert!(matches!(
        err("mit leer", T0 + 1),
        RksvError::InvalidReceiptNumber(_)
    ));
    assert_eq!(err("2", T0 - 1), RksvError::TimestampBeforePrevious);

    let key = *f.device.verifying_key();
    assert!(SigningDevice::new("ATX", "K1", key).is_err());
    assert!(SigningDevice::new("AT1", "K_1", key).is_err());
    assert!(RegisterIdentity::new("KASSE_1", AesKey::generate().unwrap(), 8).is_err());
    assert!(RegisterIdentity::new("KASSE", AesKey::generate().unwrap(), 4).is_err());
}

#[test]
fn small_counter_overflow_is_reported() {
    let signer = random_signer();
    let device = SigningDevice::new("AT0", "K1", *signer.verifying_key()).unwrap();
    let register = RegisterIdentity::new(KASSE, AesKey::generate().unwrap(), 5).unwrap();
    let state = ChainState {
        chain_value: Some(rksv_core::start_chain_value(KASSE)),
        turnover_cents: (1i64 << 39) - 10,
        ..ChainState::new()
    };
    let input = ReceiptInput {
        receipt_number: "9",
        unix_millis: T0,
        kind: ReceiptKind::Sale,
        amounts: sale(9, 0, 0),
    };
    assert!(prepare_receipt(&register, &device, &state, &input).is_ok());
    let input = ReceiptInput {
        amounts: sale(10, 0, 0),
        ..input
    };
    assert_eq!(
        prepare_receipt(&register, &device, &state, &input).unwrap_err(),
        RksvError::TurnoverOverflow
    );
}

#[test]
fn vat_rates_map_to_rksv_fields() {
    let sums = TaxSums::from_rates(&[
        RateGross {
            vat_permille: 49,
            gross_cents: 100,
        },
        RateGross {
            vat_permille: 190,
            gross_cents: 50,
        },
        RateGross {
            vat_permille: 130,
            gross_cents: 7,
        },
    ])
    .unwrap();
    assert_eq!(sums.special_cents, 150);
    assert_eq!(sums.reduced2_cents, 7);
    assert_eq!(sums.total().unwrap(), 157);
    assert_eq!(
        TaxSums::from_rates(&[RateGross {
            vat_permille: 50,
            gross_cents: 1
        }])
        .unwrap_err(),
        RksvError::UnsupportedVatRate(50)
    );
    assert_eq!(sums.negated().unwrap().special_cents, -150);
}

#[test]
fn amount_text_format() {
    assert_eq!(format_amount(0), "0,00");
    assert_eq!(format_amount(5), "0,05");
    assert_eq!(format_amount(-5), "-0,05");
    assert_eq!(format_amount(123_456), "1234,56");
    assert_eq!(format_amount(i64::MIN), "-92233720368547758,08");
    assert_eq!(parse_amount("-12,30").unwrap(), -1230);
    for bad in ["1,2", "1.20", "01,00", ",50", "1,200", "+1,00", "", "-"] {
        assert!(parse_amount(bad).is_err(), "{bad}");
    }
}

#[test]
fn vienna_receipt_time() {
    // Winterzeit (MEZ, +1 h)
    assert_eq!(
        vienna_local_time(1_768_474_800_000).unwrap(),
        "2026-01-15T12:00:00"
    );
    // Sommerzeit (MESZ, +2 h)
    assert_eq!(
        vienna_local_time(1_782_900_000_000).unwrap(),
        "2026-07-01T12:00:00"
    );
    // Umstellung 29. 3. 2026 01:00 UTC: 02:00 MEZ wird zu 03:00 MESZ
    assert_eq!(
        vienna_local_time(1_774_745_999_000).unwrap(),
        "2026-03-29T01:59:59"
    );
    assert_eq!(
        vienna_local_time(1_774_746_000_000).unwrap(),
        "2026-03-29T03:00:00"
    );
    // Sekundengenau abgeschnitten
    assert_eq!(
        vienna_local_time(1_782_900_000_999).unwrap(),
        "2026-07-01T12:00:00"
    );
    assert_eq!(
        vienna_unix_millis("2026-07-01T12:00:00").unwrap(),
        1_782_900_000_000
    );
    assert!(vienna_unix_millis("2026-07-01 12:00:00").is_err());
    assert!(vienna_unix_millis("2026-02-30T12:00:00").is_err());
}

#[test]
fn aes_key_handling() {
    let key = AesKey::generate().unwrap();
    let text = key.to_base64();
    let again = AesKey::from_base64(&text).unwrap();
    assert_eq!(again.check_value(), key.check_value());
    assert_eq!(key.check_value().len(), 4);
    assert!(!format!("{key:?}").contains(&text));
    assert!(AesKey::from_base64("AAAA").is_err());
}

#[test]
fn outage_notice_after_48_hours() {
    let mut f = Fixture::new();
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    let failed = f.failed(ReceiptKind::Sale, sale(100, 0, 0));
    let since = failed.next_state.outage.as_ref().unwrap().since_unix_millis;
    assert!(!f.state.outage_requires_notice(since + 48 * 3_600_000));
    assert!(f.state.outage_requires_notice(since + 48 * 3_600_000 + 1));
}

#[test]
fn dep_groups_follow_certificate_changes_and_detect_tampering() {
    let mut f = Fixture::new();
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    f.signed(ReceiptKind::Sale, sale(100, 0, 0));
    let first_key = *f.device.verifying_key();
    // Signatureinheit wird getauscht (neues Zertifikat), Kette läuft weiter.
    let second = random_signer();
    f.device = SigningDevice::new("AT0", "U:ATU12345678-K2", *second.verifying_key()).unwrap();
    f.signer = second;
    f.signed(ReceiptKind::Sale, sale(200, 0, 0));
    f.signed(ReceiptKind::Zero, TaxSums::ZERO);
    let second_key = *f.device.verifying_key();

    let entries: Vec<DepEntry> = f
        .receipts
        .iter()
        .enumerate()
        .map(|(i, r)| DepEntry {
            jws: r.jws.clone(),
            certificate: spki_b64(if i < 2 { &first_key } else { &second_key }),
            ca_certificates: Vec::new(),
        })
        .collect();
    let json = export_dep_json(&entries).unwrap();
    let export: DepExport = serde_json::from_str(&json).unwrap();
    assert_eq!(export.groups.len(), 2);
    assert_eq!(export.groups[0].receipts.len(), 2);
    assert_eq!(export.groups[1].receipts.len(), 2);
    // Schlüssel kommen ausschließlich aus den Gruppenzertifikaten.
    let options = DepCheckOptions {
        verifying_keys: Default::default(),
        ..f.options()
    };
    let report = validate_dep(&json, &options);
    assert!(report.is_valid(), "{:#?}", report.issues);

    // Manipulierter Betrag im zweiten Beleg: Signatur, Kette und Zähler fallen auf.
    let original = &f.receipts[1].jws;
    let parsed = ParsedReceipt::from_jws(original).unwrap();
    let forged_payload = parsed.payload.replace("_1,00_", "_0,10_");
    assert_ne!(forged_payload, parsed.payload);
    let forged = format!(
        "{}.{}.{}",
        rksv_core::JWS_HEADER_B64,
        URL_SAFE_NO_PAD.encode(forged_payload),
        original.rsplit('.').next().unwrap()
    );
    let mut tampered = export.clone();
    tampered.groups[0].receipts[1] = forged;
    let report = validate_dep(&serde_json::to_string(&tampered).unwrap(), &options);
    let messages: Vec<&str> = report.issues.iter().map(|i| i.message.as_str()).collect();
    assert!(
        messages.iter().any(|m| m.contains("Signatur ungültig")),
        "{messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("Verkettungswert")),
        "{messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("Umsatzzähler")),
        "{messages:?}"
    );

    // Strukturfehler
    assert!(!validate_dep("{\"Belege\":[]}", &options).is_valid());
    assert!(!validate_dep("{\"Belege-Gruppe\":[]}", &options).is_valid());
    assert!(!validate_dep("kein json", &options).is_valid());
}

/// SubjectPublicKeyInfo (DER, Base64) eines P-256-Schlüssels.
fn spki_b64(key: &VerifyingKey) -> String {
    let mut der = vec![
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08,
        0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ];
    der.extend_from_slice(key.to_encoded_point(false).as_bytes());
    STANDARD.encode(der)
}

#[test]
fn vienna_autumn_transition_keeps_dep_valid() {
    let mut f = Fixture::new();
    f.clock = vienna_unix_millis("2026-10-25T02:59:30").unwrap();
    f.signed(ReceiptKind::Start, TaxSums::ZERO);
    let next = f.signed(ReceiptKind::Zero, TaxSums::ZERO);
    assert_eq!(next.local_time, "2026-10-25T02:00:30");
    assert!(validate_dep(&f.dep_json(), &f.options()).is_valid());
}
