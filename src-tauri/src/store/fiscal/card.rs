//! Ein Kartenkanal pro Prozess. PIN-Fehler bleiben bis zum Neustart gesperrt.
//! Die Karten-PIN liegt nur im Signierer (Zeroizing) und im sicheren Speicher
//! des Betriebssystems, nie in SQLite, Fiskaljournal, Protokoll oder Status.
use super::{error, Result};
use rksv_signer::{
    CardTransport, DeviceInfo, RksvCardSigner, SignerConfig, SignerError, UnavailableReason,
};
use serde::Serialize;
use zeroize::Zeroizing;

mod secure_store;
#[cfg(test)]
mod tests;

use secure_store::PinStore;

/// Einrichtungsstatus der Karten-PIN für die Oberfläche, ohne die PIN selbst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardPinStatus {
    /// Eine formal gültige PIN ist für Signaturen eingerichtet.
    pub configured: bool,
    /// Die PIN liegt nur im Arbeitsspeicher und fehlt nach einem Neustart.
    pub session_only: bool,
}

/// Signierer samt PIN-Ablage; nur hinter dem gemeinsamen Mutex verwenden.
struct Channel<T: CardTransport> {
    signer: RksvCardSigner<T>,
    store: Box<dyn PinStore>,
    session_only: bool,
}

/// PIN beim Start: Der sichere Speicher hat Vorrang vor `RKSV_CARD_PIN`. Die
/// gespeicherte PIN wird erst beim Signieren verwendet, nie beim Start geprüft.
fn startup_pin(
    store: &dyn PinStore,
    env_pin: Option<Zeroizing<String>>,
) -> Option<Zeroizing<String>> {
    match store.load() {
        Ok(Some(pin)) if rksv_signer::validate_pin(&pin).is_ok() => Some(pin),
        _ => env_pin,
    }
}

impl<T: CardTransport> Channel<T> {
    fn start(
        transport: T,
        mut config: SignerConfig,
        store: Box<dyn PinStore>,
        env_pin: Option<Zeroizing<String>>,
    ) -> Self {
        config.pin = startup_pin(store.as_ref(), env_pin);
        Channel {
            signer: RksvCardSigner::new(transport, config),
            store,
            session_only: false,
        }
    }

    fn pin_status(&self) -> CardPinStatus {
        let configured = self.signer.has_pin();
        CardPinStatus {
            configured,
            session_only: configured && self.session_only,
        }
    }

    /// Prüft die PIN mit genau einem VERIFY und übernimmt nur eine bestätigte
    /// PIN: zuerst in den sicheren Speicher, dann sofort in den Signierer.
    fn save_pin(
        &mut self,
        pin: Zeroizing<String>,
        expected_serial: Option<&str>,
    ) -> Result<CardPinStatus> {
        rksv_signer::validate_pin(&pin)
            .map_err(|_| "Die Karten-PIN muss aus genau 4 oder 6 Ziffern bestehen.")?;
        if self.signer.is_simulated() != cfg!(test) {
            return Err("Die Signaturkarte ist ein Simulator und nicht zulässig.".into());
        }
        self.signer
            .verify_pin(&pin, expected_serial)
            .map_err(pin_message)?;
        self.session_only = self.store.save(&pin).is_err();
        self.signer.set_pin(pin);
        Ok(self.pin_status())
    }
}

/// Verständliche Meldung ohne PIN-Inhalt.
fn pin_message(e: SignerError) -> String {
    match e {
        SignerError::NotConfigured(_) => {
            "Die Karten-PIN muss aus genau 4 oder 6 Ziffern bestehen.".into()
        }
        SignerError::WrongPin {
            retries_left: Some(1),
        } => {
            "Die Karten-PIN ist falsch. Nur noch 1 Versuch, danach wird die Karte gesperrt.".into()
        }
        SignerError::WrongPin {
            retries_left: Some(n),
        } => {
            format!("Die Karten-PIN ist falsch. Noch {n} Versuche, bevor die Karte gesperrt wird.")
        }
        SignerError::WrongPin { retries_left: None } => {
            "Die Karten-PIN ist falsch. Bitte die Eingabe prüfen.".into()
        }
        SignerError::PinBlocked => "Die Karten-PIN ist gesperrt. Die Karte mit dem PUK \
            entsperren (A-Trust) und die Kasse danach neu starten."
            .into(),
        SignerError::Unavailable(UnavailableReason::NoReader) => {
            "Kein Kartenleser gefunden. Kartenleser anschließen und erneut prüfen.".into()
        }
        SignerError::Unavailable(UnavailableReason::NoCard) => {
            "Keine Signaturkarte im Leser. Karte einstecken und erneut prüfen.".into()
        }
        SignerError::Unavailable(UnavailableReason::Service(m)) if m.contains("PC/SC-Dienst") => {
            "PC/SC-Dienst starten und den Kartenleser erneut prüfen.".into()
        }
        SignerError::Unavailable(_) => {
            "Verbindung zur Signaturkarte unterbrochen. Karte prüfen und erneut versuchen.".into()
        }
        SignerError::WrongCard(_) => {
            "Die gesteckte Karte ist nicht die eingerichtete Signaturkarte. \
             Die richtige Karte einstecken."
                .into()
        }
        other => error(other),
    }
}

#[cfg(not(test))]
fn channel<T>(
    action: impl FnOnce(&mut Channel<rksv_signer::PcscTransport>) -> Result<T>,
) -> Result<T> {
    use rksv_signer::PcscTransport;
    use std::sync::{LazyLock, Mutex};
    static CARD: LazyLock<Mutex<Channel<PcscTransport>>> = LazyLock::new(|| {
        let env_pin = std::env::var("RKSV_CARD_PIN").ok().map(Zeroizing::new);
        Mutex::new(Channel::start(
            PcscTransport::new(std::env::var("RKSV_READER").ok()),
            SignerConfig::default(),
            secure_store::system(),
            env_pin,
        ))
    });
    let mut channel = CARD.lock().map_err(|_| "Kartenleser gesperrt.")?;
    action(&mut channel)
}

#[cfg(test)]
use rksv_signer::simulator::*;
#[cfg(test)]
type TestCard = (std::sync::Mutex<Channel<SimulatedCard>>, SimulatorHandle);

#[cfg(test)]
fn test_device() -> TestCard {
    let mut options = SimulatorOptions::new(rksv_signer::CardProfile::AcosId);
    let desktop = std::env::var_os("RKSV_DESKTOP_TMP").is_some();
    if desktop {
        options.pin = "805917".into();
    }
    let (transport, handle) = simulator(&options).unwrap();
    let config = SignerConfig {
        issuers: vec![simulator_issuer_mapping()],
        ..Default::default()
    };
    let channel = Channel::start(
        transport,
        config,
        Box::new(secure_store::memory::MemoryStore::default()),
        (!desktop).then(|| options.pin.into()),
    );
    (std::sync::Mutex::new(channel), handle)
}

#[cfg(test)]
fn with_device<T>(action: impl FnOnce(&TestCard) -> T) -> T {
    // Desktop-Kommandos arbeiten auf mehreren Threads. Nur dieser isolierte
    // Testprozess teilt seine Karte. Unit-Tests erhalten je eine eigene.
    if std::env::var_os("RKSV_DESKTOP_TMP").is_some() {
        static SHARED: std::sync::LazyLock<TestCard> = std::sync::LazyLock::new(test_device);
        return action(&SHARED);
    }
    thread_local! { static CARD: TestCard = test_device(); }
    CARD.with(action)
}

#[cfg(test)]
pub(crate) fn test_card_activity() -> (u64, usize, Option<u8>) {
    with_device(|(_, h)| (h.connect_count(), h.apdu_log().len(), h.pin_retries_left()))
}

/// Simuliert eine neue Sitzung ohne verfügbare PIN bei unveränderter Testkarte.
#[cfg(test)]
pub(crate) fn test_without_pin() {
    with_device(|(card, _)| {
        let mut channel = card.lock().unwrap();
        let mut config = channel.signer.config().clone();
        config.pin = None;
        channel.signer.set_config(config);
        channel.store = Box::new(secure_store::Unavailable);
        channel.session_only = false;
    });
}

#[cfg(test)]
pub(crate) fn connected(yes: bool) {
    with_device(|(_, handle)| {
        if yes {
            handle.insert_card()
        } else {
            handle.remove_card()
        }
    });
}

#[cfg(test)]
fn channel<T>(action: impl FnOnce(&mut Channel<SimulatedCard>) -> Result<T>) -> Result<T> {
    with_device(|(card, _)| action(&mut card.lock().unwrap()))
}

pub(super) fn inspect() -> Result<DeviceInfo> {
    channel(|c| {
        let card = &mut c.signer;
        let state = card.status();
        if state.state != rksv_signer::DeviceState::Ready || state.simulated != cfg!(test) {
            return Err(if state.message.contains("PC/SC-Dienst läuft nicht") {
                "PC/SC-Dienst starten und den Kartenleser erneut prüfen.".into()
            } else {
                state.message
            });
        }
        card.device_info().map_err(error)
    })
}

pub(super) fn sign(input: &str, serial: &str) -> Result<Vec<u8>> {
    channel(|c| {
        let card = &mut c.signer;
        let info = card.device_info().map_err(error)?;
        if info.simulated != cfg!(test) || info.certificate_serial_hex != serial {
            return Err("Die Karte stimmt nicht mit der Anmeldung überein.".into());
        }
        card.sign_es256(input.as_bytes())
            .map(|v| v.to_vec())
            .map_err(error)
    })
}

/// Prüft die eingegebene Karten-PIN auf der Karte (ohne Fiskalbeleg) und
/// übernimmt sie nur bei Erfolg. `expected_serial` ist die bereits
/// registrierte Zertifikatsseriennummer (hex), sofern vorhanden.
pub(super) fn save_pin(
    pin: Zeroizing<String>,
    expected_serial: Option<&str>,
) -> Result<CardPinStatus> {
    channel(|c| c.save_pin(pin, expected_serial))
}

/// Einrichtungsstatus ohne Kartenkontakt und ohne PIN-Versuch.
pub(super) fn pin_status() -> CardPinStatus {
    channel(|c| Ok(c.pin_status())).unwrap_or(CardPinStatus {
        configured: false,
        session_only: false,
    })
}
