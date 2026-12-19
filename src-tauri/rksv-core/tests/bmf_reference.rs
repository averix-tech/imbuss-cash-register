//! Abgleich mit den veröffentlichten Referenzausgaben des BMF-Mustercodes
//! (github.com/BMF-RKSV-Technik/at-registrierkassen-mustercode, Release 1.0.0,
//! „example-output“). Die Szenarien werden mit unserer API nachgespielt; die
//! Signaturwerte stammen aus der Referenz (private Schlüssel sind nicht
//! veröffentlicht) und werden gegen die veröffentlichten öffentlichen
//! Schlüssel geprüft.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use rksv_core::{
    aes_key_check_value, export_dep_json, prepare_receipt, validate_dep, verifying_key_from_base64,
    vienna_unix_millis, AesKey, ChainState, DepCheckOptions, DepEntry, DepExport, ParsedReceipt,
    ReceiptInput, ReceiptKind, RegisterIdentity, SignatureOutcome, SigningDevice, TaxSums,
    TurnoverField, VerifyingKey,
};
use serde_json::Value;

fn fixture(dir: &str, file: &str) -> String {
    let path: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        "bmf",
        dir,
        file,
    ]
    .iter()
    .collect();
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

struct Reference {
    scenario: Value,
    qr_codes: Vec<String>,
    dep_json: String,
    receipts: Vec<String>,
    aes_key_b64: String,
    keys: HashMap<String, VerifyingKey>,
}

fn load(dir: &str) -> Reference {
    let scenario: Value = serde_json::from_str(&fixture(dir, "scenario.json")).unwrap();
    let qr_codes: Vec<String> = serde_json::from_str(&fixture(dir, "qr-code-rep.json")).unwrap();
    let dep_json = fixture(dir, "dep-export.json");
    let dep: DepExport = serde_json::from_str(&dep_json).unwrap();
    let receipts = dep.groups.into_iter().flat_map(|g| g.receipts).collect();
    let material: Value =
        serde_json::from_str(&fixture(dir, "cryptographicMaterialContainer.json")).unwrap();
    let aes_key_b64 = material["base64AESKey"].as_str().unwrap().to_string();
    let keys = material["certificateOrPublicKeyMap"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, entry)| {
            let der = entry["signatureCertificateOrPublicKey"].as_str().unwrap();
            (id.clone(), verifying_key_from_base64(der).unwrap())
        })
        .collect();
    Reference {
        scenario,
        qr_codes,
        dep_json,
        receipts,
        aes_key_b64,
        keys,
    }
}

fn cents(value: &Value) -> i64 {
    (value.as_f64().unwrap() * 100.0).round() as i64
}

fn replay(dir: &str, expected_zda: &str) {
    let reference = load(dir);
    let instructions = reference.scenario["cashBoxInstructionList"]
        .as_array()
        .unwrap();
    assert_eq!(instructions.len(), reference.receipts.len());
    assert_eq!(instructions.len(), reference.qr_codes.len());

    let aes = AesKey::from_base64(&reference.aes_key_b64).unwrap();
    // Unabhängig (Python hashlib) berechneter Prüfwert des BMF-Testschlüssels.
    assert_eq!(aes.check_value(), "omRR");
    assert_eq!(aes_key_check_value(&reference.aes_key_b64), "omRR");

    let first = ParsedReceipt::from_jws(&reference.receipts[0]).unwrap();
    let TurnoverField::Encrypted(enc) = &first.turnover else {
        panic!("Startbeleg ohne Zähler")
    };
    let counter_len = base64_len(enc);
    let register = RegisterIdentity::new(
        reference.scenario["cashBoxId"].as_str().unwrap(),
        aes.clone(),
        counter_len,
    )
    .unwrap();

    let mut state = ChainState::new();
    let mut kinds = HashMap::<ReceiptKind, usize>::new();
    for (i, instruction) in instructions.iter().enumerate() {
        let expected = ParsedReceipt::from_jws(&reference.receipts[i]).unwrap();
        assert_eq!(expected.zda_id, expected_zda);
        let key = reference.keys[&expected.certificate_serial];
        let device =
            SigningDevice::new(&expected.zda_id, &expected.certificate_serial, key).unwrap();
        let kind = match instruction["typeOfReceipt"].as_str().unwrap() {
            "START_BELEG" => ReceiptKind::Start,
            "STANDARD_BELEG" => ReceiptKind::Sale,
            "STORNO_BELEG" => ReceiptKind::Cancellation,
            "TRAINING_BELEG" => ReceiptKind::Training,
            "NULL_BELEG" if state.requires_collective_receipt() => ReceiptKind::Collective,
            "NULL_BELEG" => ReceiptKind::Zero,
            other => panic!("unbekannte Belegart {other}"),
        };
        *kinds.entry(kind).or_default() += 1;
        let r = &instruction["simplifiedReceipt"];
        let amounts = TaxSums {
            normal_cents: cents(&r["taxSetNormal"]),
            reduced1_cents: cents(&r["taxSetErmaessigt1"]),
            reduced2_cents: cents(&r["taxSetErmaessigt2"]),
            zero_cents: cents(&r["taxSetNull"]),
            special_cents: cents(&r["taxSetBesonders"]),
        };
        let input = ReceiptInput {
            receipt_number: instruction["receiptIdentifier"].as_str().unwrap(),
            unix_millis: vienna_unix_millis(instruction["dateToUse"].as_str().unwrap()).unwrap(),
            kind,
            amounts,
        };
        let prepared = prepare_receipt(&register, &device, &state, &input).unwrap();
        assert_eq!(prepared.payload(), expected.payload, "Beleg {i}");
        assert_eq!(
            prepared.signing_input(),
            expected.signing_input,
            "Beleg {i}"
        );

        let outcome = if instruction["signatureDeviceDamaged"].as_bool().unwrap() {
            SignatureOutcome::DeviceFailure
        } else {
            SignatureOutcome::Signed(expected.signature.clone())
        };
        let signed = prepared.complete(&outcome).unwrap();
        assert_eq!(signed.jws, reference.receipts[i], "JWS {i}");
        assert_eq!(signed.qr_code, reference.qr_codes[i], "QR {i}");
        assert_eq!(
            ParsedReceipt::from_qr(&signed.qr_code).unwrap().jws(),
            signed.jws
        );
        state = signed.next_state;
    }
    // Das Szenario deckt alle Grundbelegarten inklusive Ausfall und Sammelbeleg ab.
    for kind in [
        ReceiptKind::Start,
        ReceiptKind::Sale,
        ReceiptKind::Cancellation,
        ReceiptKind::Training,
        ReceiptKind::Zero,
        ReceiptKind::Collective,
    ] {
        assert!(kinds.get(&kind).copied().unwrap_or(0) > 0, "{kind:?} fehlt");
    }

    let options = DepCheckOptions {
        aes_key: Some(aes),
        verifying_keys: reference.keys.clone(),
        expect_start_receipt: true,
    };
    let report = validate_dep(&reference.dep_json, &options);
    assert!(report.is_valid(), "{:#?}", report.issues);
    assert_eq!(report.receipt_count, instructions.len());
    assert!(report.outage_count > 0 && report.signed_count > 0);
    assert_eq!(report.final_turnover_cents, Some(state.turnover_cents));

    // Eigener Export ist strukturgleich mit dem Referenz-DEP.
    let entries: Vec<DepEntry> = reference
        .receipts
        .iter()
        .map(|jws| DepEntry {
            jws: jws.clone(),
            certificate: String::new(),
            ca_certificates: Vec::new(),
        })
        .collect();
    let ours: DepExport = serde_json::from_str(&export_dep_json(&entries).unwrap()).unwrap();
    let theirs: DepExport = serde_json::from_str(&reference.dep_json).unwrap();
    assert_eq!(ours, theirs);
}

fn base64_len(text: &str) -> u8 {
    let padding = text.bytes().rev().take_while(|b| *b == b'=').count();
    (text.len() / 4 * 3 - padding) as u8
}

#[test]
fn bmf_open_system_scenario_1() {
    replay("open-1", "AT100");
}

#[test]
fn bmf_open_system_scenario_4() {
    replay("open-4", "AT100");
}

#[test]
fn bmf_closed_system_scenario_1() {
    replay("closed-1", "AT0");
}

#[test]
fn bmf_closed_system_scenario_4() {
    replay("closed-4", "AT0");
}

#[test]
fn bmf_dep_tampering_is_detected() {
    let reference = load("open-1");
    let mut dep: DepExport = serde_json::from_str(&reference.dep_json).unwrap();
    // Einen Beleg entfernen bricht die Kette.
    dep.groups[0].receipts.remove(5);
    let options = DepCheckOptions {
        aes_key: Some(AesKey::from_base64(&reference.aes_key_b64).unwrap()),
        verifying_keys: reference.keys.clone(),
        expect_start_receipt: true,
    };
    let report = validate_dep(&serde_json::to_string(&dep).unwrap(), &options);
    assert!(report
        .issues
        .iter()
        .any(|i| i.message.contains("Verkettungswert")));
}
