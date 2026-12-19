//! Ein Kartenkanal pro Prozess. PIN-Fehler bleiben bis zum Neustart gesperrt.
use super::{error, Result};
use rksv_signer::{DeviceInfo, RksvCardSigner, SignerConfig};

#[cfg(not(test))]
fn access<T>(
    action: impl FnOnce(&mut RksvCardSigner<rksv_signer::PcscTransport>) -> Result<T>,
) -> Result<T> {
    use rksv_signer::PcscTransport;
    use std::sync::{LazyLock, Mutex};
    static CARD: LazyLock<Mutex<RksvCardSigner<PcscTransport>>> = LazyLock::new(|| {
        let config = SignerConfig {
            pin: std::env::var("RKSV_CARD_PIN").ok().map(Into::into),
            ..Default::default()
        };
        Mutex::new(RksvCardSigner::new(
            PcscTransport::new(std::env::var("RKSV_READER").ok()),
            config,
        ))
    });
    let mut signer = CARD.lock().map_err(|_| "Kartenleser gesperrt.")?;
    action(&mut signer)
}

#[cfg(test)]
use rksv_signer::simulator::*;
#[cfg(test)]
thread_local! {
    static TEST_CARD: (std::cell::RefCell<RksvCardSigner<SimulatedCard>>,SimulatorHandle) = {
        let options=SimulatorOptions::new(rksv_signer::CardProfile::AcosId);
        let (transport,handle)=simulator(&options).unwrap();
        let config=SignerConfig{pin:Some(options.pin.into()),issuers:vec![simulator_issuer_mapping()],..Default::default()};
        (std::cell::RefCell::new(RksvCardSigner::new(transport,config)),handle)
    };
}
#[cfg(test)]
pub(crate) fn connected(yes: bool) {
    TEST_CARD.with(|(_, handle)| {
        if yes {
            handle.insert_card()
        } else {
            handle.remove_card()
        }
    });
}
#[cfg(test)]
fn access<T>(action: impl FnOnce(&mut RksvCardSigner<SimulatedCard>) -> Result<T>) -> Result<T> {
    // Tauri verteilt die Testkommandos auf mehrere Threads. Sie müssen
    // für genau diesen isolierten Prozess dieselbe simulierte Karte sehen.
    if std::env::var_os("RKSV_DESKTOP_TMP").is_some() {
        static SHARED: std::sync::LazyLock<std::sync::Mutex<RksvCardSigner<SimulatedCard>>> =
            std::sync::LazyLock::new(|| {
                let options = SimulatorOptions::new(rksv_signer::CardProfile::AcosId);
                let (transport, _) = simulator(&options).unwrap();
                std::sync::Mutex::new(RksvCardSigner::new(
                    transport,
                    SignerConfig {
                        pin: Some(options.pin.into()),
                        issuers: vec![simulator_issuer_mapping()],
                        ..Default::default()
                    },
                ))
            });
        return action(&mut SHARED.lock().unwrap());
    }
    TEST_CARD.with(|(signer, _)| action(&mut signer.borrow_mut()))
}

pub(super) fn inspect() -> Result<DeviceInfo> {
    access(|card| {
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
    access(|card| {
        let info = card.device_info().map_err(error)?;
        if info.simulated != cfg!(test) || info.certificate_serial_hex != serial {
            return Err("Die Karte stimmt nicht mit der Anmeldung überein.".into());
        }
        card.sign_es256(input.as_bytes())
            .map(|v| v.to_vec())
            .map_err(error)
    })
}
