//! Karten-PIN-Einrichtung mit Kartensimulator und austauschbarem Speicher.
use super::secure_store::memory::{FakeKeyring, MemoryStore};
use super::secure_store::StoreError;
use super::*;
use rksv_signer::CardProfile;

const INPUT: &[u8] = b"eyJhbGciOiJFUzI1NiJ9.X1IxLUFUMTAwX0lNQlVTUy0xXzFfMjAyNi0wNy0wNlQxMjowMDowMF8wLDAwXzAsMDBfMCwwMF8wLDAwXzAsMDBfQUFBQUFBQUFfN2E4NF9BQUFBQUFBQUFBQT0";
const PIN: &str = "482916";

fn options() -> SimulatorOptions {
    let mut options = SimulatorOptions::new(CardProfile::AcosId);
    options.pin = PIN.into();
    options
}

fn start(
    options: &SimulatorOptions,
    store: &MemoryStore,
    env: Option<&str>,
) -> (Channel<SimulatedCard>, SimulatorHandle) {
    start_with(options, Box::new(store.clone()), env)
}

fn start_with(
    options: &SimulatorOptions,
    store: Box<dyn PinStore>,
    env: Option<&str>,
) -> (Channel<SimulatedCard>, SimulatorHandle) {
    let (transport, handle) = simulator(options).unwrap();
    let config = SignerConfig {
        issuers: vec![simulator_issuer_mapping()],
        ..Default::default()
    };
    let env = env.map(|p| Zeroizing::new(p.to_string()));
    let channel = Channel::start(transport, config, store, env);
    (channel, handle)
}

fn pin(p: &str) -> Zeroizing<String> {
    Zeroizing::new(p.to_string())
}

fn verifies(handle: &SimulatorHandle) -> usize {
    handle
        .apdu_log()
        .iter()
        .filter(|a| a.get(1) == Some(&0x20))
        .count()
}

fn status(configured: bool, session_only: bool) -> CardPinStatus {
    CardPinStatus {
        configured,
        session_only,
    }
}

#[test]
fn verified_pin_signs_immediately_and_after_restart_without_environment() {
    let store = MemoryStore::default();
    let (mut c, handle) = start(&options(), &store, None);
    assert_eq!(c.pin_status(), status(false, false));
    assert_eq!(c.save_pin(pin(PIN), None).unwrap(), status(true, false));
    assert_eq!(store.stored().as_deref(), Some(PIN));
    assert_eq!(handle.signature_count(), 0, "Prüfung ohne Fiskalbeleg");
    c.signer.sign_es256(INPUT).unwrap();
    assert_eq!(handle.signature_count(), 1);
    drop(c);

    // Neustart: neue Sitzung, keine Umgebungsvariable, kein VERIFY beim Start.
    let (mut c, handle) = start(&options(), &store, None);
    assert_eq!(c.pin_status(), status(true, false));
    assert_eq!(verifies(&handle), 0);
    c.signer.sign_es256(INPUT).unwrap();
    assert_eq!(verifies(&handle), 1);
}

#[test]
fn secure_store_takes_precedence_over_environment() {
    let store = MemoryStore::default();
    store.put(PIN);
    let (mut c, handle) = start(&options(), &store, Some("000000"));
    c.signer.sign_es256(INPUT).unwrap();
    assert_eq!(handle.pin_retries_left(), Some(3));

    // Ohne gespeicherte PIN, bei ungültigem Eintrag oder fehlendem Speicher gilt
    // weiterhin RKSV_CARD_PIN.
    for store in [MemoryStore::default(), MemoryStore::unavailable(), {
        let s = MemoryStore::default();
        s.put("12a4");
        s
    }] {
        let (mut c, _) = start(&options(), &store, Some(PIN));
        assert_eq!(c.pin_status(), status(true, false));
        c.signer.sign_es256(INPUT).unwrap();
    }
}

#[test]
fn missing_or_failing_store_keeps_the_pin_for_the_session_only() {
    for failure in [StoreError::Unavailable, StoreError::Failed] {
        let store = MemoryStore::default();
        store.fail(Some(failure));
        let (mut c, _) = start(&options(), &store, None);
        assert_eq!(c.save_pin(pin(PIN), None).unwrap(), status(true, true));
        c.signer.sign_es256(INPUT).unwrap();
        assert_eq!(store.stored(), None);
        drop(c);
        let (c, _) = start(&options(), &store, None);
        assert_eq!(c.pin_status(), status(false, false));
    }
    // Sobald der Speicher wieder geht, ist die PIN dauerhaft.
    let store = MemoryStore::unavailable();
    let (mut c, _) = start(&options(), &store, None);
    c.save_pin(pin(PIN), None).unwrap();
    store.fail(None);
    assert_eq!(c.save_pin(pin(PIN), None).unwrap(), status(true, false));
    assert_eq!(store.stored().as_deref(), Some(PIN));
}

#[test]
fn wrong_pin_keeps_previous_setup_and_is_not_repeated() {
    let store = MemoryStore::default();
    store.put(PIN);
    let (mut c, handle) = start(&options(), &store, None);
    let wrong = c.save_pin(pin("111111"), None).unwrap_err();
    assert_eq!(
        wrong,
        "Die Karten-PIN ist falsch. Noch 2 Versuche, bevor die Karte gesperrt wird."
    );
    assert_eq!(store.stored().as_deref(), Some(PIN));
    assert_eq!(store.saves(), 0);
    // Identische Fehleingabe und Status senden kein weiteres VERIFY.
    assert_eq!(c.save_pin(pin("111111"), None).unwrap_err(), wrong);
    assert_eq!(c.pin_status(), status(true, false));
    assert_eq!(verifies(&handle), 1);
    assert_eq!(handle.pin_retries_left(), Some(2));
    // Die bisher gültige PIN signiert weiter.
    c.signer.sign_es256(INPUT).unwrap();
    // Bewusst korrigierte Eingabe ist möglich.
    assert_eq!(
        c.save_pin(pin("2222"), None).unwrap_err(),
        "Die Karten-PIN ist falsch. Noch 2 Versuche, bevor die Karte gesperrt wird."
    );
    assert_eq!(c.save_pin(pin(PIN), None).unwrap(), status(true, false));
    assert_eq!(handle.pin_retries_left(), Some(3));
}

#[test]
fn last_attempt_and_blocked_card_are_reported() {
    let mut options = options();
    options.pin_retries = 2;
    let store = MemoryStore::default();
    let (mut c, handle) = start(&options, &store, None);
    assert_eq!(
        c.save_pin(pin("111111"), None).unwrap_err(),
        "Die Karten-PIN ist falsch. Nur noch 1 Versuch, danach wird die Karte gesperrt."
    );
    let blocked = c.save_pin(pin("222222"), None).unwrap_err();
    assert!(
        blocked.starts_with("Die Karten-PIN ist gesperrt."),
        "{blocked}"
    );
    let sent = verifies(&handle);
    assert_eq!(c.save_pin(pin(PIN), None).unwrap_err(), blocked);
    assert_eq!(verifies(&handle), sent);
    assert_eq!(c.pin_status(), status(false, false));
    assert_eq!(store.stored(), None);
}

#[test]
fn missing_reader_card_and_changed_card_are_reported_before_verify() {
    let store = MemoryStore::default();
    let (mut c, handle) = start(&options(), &store, None);
    handle.remove_card();
    assert_eq!(
        c.save_pin(pin(PIN), None).unwrap_err(),
        "Keine Signaturkarte im Leser. Karte einstecken und erneut prüfen."
    );
    handle.set_reader_present(false);
    assert_eq!(
        c.save_pin(pin(PIN), None).unwrap_err(),
        "Kein Kartenleser gefunden. Kartenleser anschließen und erneut prüfen."
    );
    handle.set_reader_present(true);
    handle.insert_card();
    let serial = c.signer.certificate_serial_hex().unwrap();
    assert_eq!(
        c.save_pin(pin(PIN), Some(&serial)).unwrap(),
        status(true, false)
    );

    let mut other = options();
    other.serial = 0x0abc_def1;
    handle.insert_other_card(&other).unwrap();
    let sent = verifies(&handle);
    for expected in [Some(serial.as_str()), None] {
        let e = c.save_pin(pin(PIN), expected).unwrap_err();
        assert!(e.starts_with("Die gesteckte Karte ist nicht"), "{e}");
    }
    assert_eq!(verifies(&handle), sent);
    assert_eq!(handle.pin_retries_left(), Some(3));
    assert_eq!(store.saves(), 1);
}

#[test]
fn only_four_or_six_ascii_digits_are_accepted_without_card_contact() {
    let store = MemoryStore::default();
    let (mut c, handle) = start(&options(), &store, None);
    for bad in [
        "",
        "123",
        "12345",
        "1234567",
        "12 34",
        "+1234",
        "١٢٣٤",
        "１２３４",
    ] {
        assert_eq!(
            c.save_pin(pin(bad), None).unwrap_err(),
            "Die Karten-PIN muss aus genau 4 oder 6 Ziffern bestehen."
        );
    }
    assert!(handle.apdu_log().is_empty());
    let mut four = options();
    four.pin = "0815".into();
    let (mut c, _) = start(&four, &store, None);
    c.save_pin(pin("0815"), None).unwrap();
    assert_eq!(store.stored().as_deref(), Some("0815"));
}

#[test]
fn status_queries_never_verify_and_reveal_no_pin() {
    connected(true);
    let before = with_device(|(_, h)| (verifies(h), h.pin_retries_left()));
    for _ in 0..5 {
        assert_eq!(pin_status(), status(true, false));
        inspect().unwrap();
    }
    assert_eq!(
        with_device(|(_, h)| (verifies(h), h.pin_retries_left())),
        before
    );
    assert_eq!(
        save_pin(pin(SIMULATOR_DEFAULT_PIN), None).unwrap(),
        status(true, false)
    );
    let after = with_device(|(_, h)| verifies(h));
    for _ in 0..5 {
        pin_status();
    }
    assert_eq!(with_device(|(_, h)| verifies(h)), after);

    let json = serde_json::to_string(&pin_status()).unwrap();
    assert_eq!(json, r#"{"configured":true,"sessionOnly":false}"#);
    assert!(!format!("{:?}", pin_status()).contains(SIMULATOR_DEFAULT_PIN));
    let e = save_pin(pin("135790"), None).unwrap_err();
    assert!(!e.contains("135790"), "{e}");
}

#[test]
fn only_the_current_default_collection_supplies_the_pin_after_restart() {
    let keyring = FakeKeyring::default();
    // Alte Standardsammlung mit veralteter PIN und fremdem Eintrag.
    keyring.set_default("/collection/alt");
    keyring.insert("/collection/alt", true, "111111");
    keyring.insert("/collection/alt", false, "999999");
    keyring.tick();
    // Wechsel der Standardsammlung; dort liegt bereits eine ältere Doppelung.
    keyring.set_default("/collection/login");
    keyring.insert("/collection/login", true, "222222");
    keyring.tick();

    let (mut c, _) = start_with(&options(), Box::new(keyring.clone()), Some("333333"));
    assert_eq!(c.save_pin(pin(PIN), None).unwrap(), status(true, false));
    assert_eq!(keyring.count("/collection/login"), 1);
    drop(c);

    // Später entsteht in der alten Sammlung ein noch neuerer Eintrag, der bei
    // einer Suche über alle Sammlungen gewonnen hätte.
    keyring.tick();
    keyring.insert("/collection/alt", true, "444444");

    // Neustart ohne Umgebungsvariable: PIN nur aus der Standardsammlung,
    // kein Fehlversuch, Signatur sofort möglich.
    let (mut c, handle) = start_with(&options(), Box::new(keyring.clone()), None);
    assert_eq!(c.pin_status(), status(true, false));
    c.signer.sign_es256(INPUT).unwrap();
    assert_eq!(handle.signature_count(), 1);
    assert_eq!(verifies(&handle), 1);
    assert_eq!(handle.pin_retries_left(), Some(3));
    assert_eq!(
        keyring.count("/collection/alt"),
        2,
        "andere Sammlung unberührt"
    );
}

#[test]
fn ambiguous_locked_or_missing_default_collection_never_supplies_a_stale_pin() {
    // Zwei gleich alte, widersprüchliche Einträge: keine PIN, kein Fehlversuch.
    let keyring = FakeKeyring::default();
    keyring.set_default("/collection/login");
    keyring.insert("/collection/login", true, "111111");
    keyring.insert("/collection/login", true, PIN);
    assert_eq!(keyring.load().unwrap_err(), StoreError::Failed);
    let (mut c, handle) = start_with(&options(), Box::new(keyring.clone()), None);
    assert_eq!(c.pin_status(), status(false, false));
    assert!(c.signer.sign_es256(INPUT).is_err());
    assert_eq!(verifies(&handle), 0);
    // Gleich alte Doppelungen mit derselben PIN sind eindeutig.
    let same = FakeKeyring::default();
    same.set_default("/collection/login");
    same.insert("/collection/login", true, PIN);
    same.insert("/collection/login", true, PIN);
    assert_eq!(
        same.load().unwrap().as_deref().map(String::as_str),
        Some(PIN)
    );
    // Speichern bereinigt die Mehrdeutigkeit.
    keyring.tick();
    let (mut c, _) = start_with(&options(), Box::new(keyring.clone()), None);
    assert_eq!(c.save_pin(pin(PIN), None).unwrap(), status(true, false));
    assert_eq!(keyring.count("/collection/login"), 1);
    assert_eq!(
        keyring.load().unwrap().as_deref().map(String::as_str),
        Some(PIN)
    );

    // Gesperrte Sammlung: nur Sitzung, nichts geschrieben; Start fällt auf
    // RKSV_CARD_PIN zurück.
    let locked = FakeKeyring::default();
    locked.set_default("/collection/login");
    locked.insert("/collection/login", true, "111111");
    locked.set_locked(true);
    let (mut c, _) = start_with(&options(), Box::new(locked.clone()), Some(PIN));
    c.signer.sign_es256(INPUT).unwrap();
    assert_eq!(c.save_pin(pin(PIN), None).unwrap(), status(true, true));
    locked.set_locked(false);
    assert_eq!(
        locked.load().unwrap().as_deref().map(String::as_str),
        Some("111111")
    );

    // Keine Standardsammlung: keine PIN geladen, Speichern nur für die Sitzung.
    let none = FakeKeyring::default();
    none.insert("/collection/session", true, "111111");
    assert_eq!(none.load().unwrap(), None);
    let (mut c, _) = start_with(&options(), Box::new(none.clone()), None);
    assert_eq!(c.save_pin(pin(PIN), None).unwrap(), status(true, true));
    assert_eq!(none.count("/collection/session"), 1);
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
#[ignore = "benötigt den entsperrten Betriebssystemspeicher"]
fn simulator_signs_after_restart_with_system_store() {
    let restart = || {
        #[cfg(target_os = "linux")]
        let store = secure_store::linux::SecretService::new("rksv-simulator-restart-test");
        #[cfg(windows)]
        let store = secure_store::windows::CredentialManager::new(
            "Imbuss Kasse/rksv-simulator-restart-test",
        );
        let (transport, handle) = simulator(&options()).unwrap();
        let config = SignerConfig {
            issuers: vec![simulator_issuer_mapping()],
            ..Default::default()
        };
        (
            Channel::start(transport, config, Box::new(store), None),
            handle,
        )
    };
    let (mut channel, _) = restart();
    assert_eq!(
        channel.save_pin(pin(PIN), None).unwrap(),
        status(true, false)
    );
    drop(channel);
    let (mut channel, handle) = restart();
    assert_eq!(channel.pin_status(), status(true, false));
    assert_eq!(verifies(&handle), 0);
    channel.signer.sign_es256(INPUT).unwrap();
    assert_eq!(handle.signature_count(), 1);
}
