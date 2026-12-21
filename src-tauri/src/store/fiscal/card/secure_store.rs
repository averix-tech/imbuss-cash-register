//! Sicherer Betriebssystemspeicher für die Karten-PIN: Windows-
//! Anmeldeinformationsverwaltung (DPAPI-geschützt), unter Linux der Secret
//! Service (GNOME-Schlüsselbund, KWallet, KeePassXC). Ohne solchen Speicher
//! bleibt die PIN nur im Arbeitsspeicher der Sitzung. Es gibt bewusst keinen
//! Ausweich auf Dateien, Datenbank oder Umgebungsvariablen.
use zeroize::Zeroizing;

/// Warum der sichere Speicher nicht genutzt werden konnte. Enthält nie die PIN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StoreError {
    /// Kein sicherer Speicher auf diesem System bzw. in dieser Sitzung.
    Unavailable,
    /// Speicher vorhanden, aber gesperrt, abgelehnt oder fehlerhaft.
    Failed,
}

pub(crate) trait PinStore: Send {
    /// Gespeicherte PIN, `None` wenn keine hinterlegt ist.
    fn load(&self) -> Result<Option<Zeroizing<String>>, StoreError>;
    /// Ersetzt die gespeicherte PIN.
    fn save(&self, pin: &str) -> Result<(), StoreError>;
}

/// Ablage des Betriebssystems für diese Plattform.
#[cfg(not(test))]
pub(crate) fn system() -> Box<dyn PinStore> {
    #[cfg(windows)]
    return Box::new(windows::CredentialManager::new(windows::TARGET));
    #[cfg(target_os = "linux")]
    return Box::new(linux::SecretService::new(linux::PURPOSE));
    #[cfg(not(any(windows, target_os = "linux")))]
    return Box::new(Unavailable);
}

/// Plattformen ohne angebundenen sicheren Speicher.
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) struct Unavailable;

impl PinStore for Unavailable {
    fn load(&self) -> Result<Option<Zeroizing<String>>, StoreError> {
        Err(StoreError::Unavailable)
    }
    fn save(&self, _: &str) -> Result<(), StoreError> {
        Err(StoreError::Unavailable)
    }
}

#[cfg(target_os = "linux")]
pub(crate) mod linux {
    use super::{PinStore, StoreError};
    use dbus_secret_service::{EncryptionType, Error, SecretService as Service};
    use std::collections::HashMap;
    use zeroize::Zeroizing;

    const APPLICATION: &str = "at.imbuss-bude.kasse";
    #[cfg_attr(test, allow(dead_code))]
    pub(crate) const PURPOSE: &str = "rksv-card-pin";
    /// Höchstens so lange auf eine Entsperrabfrage des Schlüsselbunds warten.
    const PROMPT_SECONDS: u64 = 60;

    pub(crate) struct SecretService {
        purpose: &'static str,
    }

    impl SecretService {
        pub(crate) fn new(purpose: &'static str) -> Self {
            SecretService { purpose }
        }

        fn attributes(&self) -> HashMap<&str, &str> {
            HashMap::from([("application", APPLICATION), ("purpose", self.purpose)])
        }
    }

    fn connect() -> Result<Service, StoreError> {
        Service::connect_with_max_prompt_timeout(EncryptionType::Dh, PROMPT_SECONDS).map_err(map)
    }

    fn map(e: Error) -> StoreError {
        match e {
            Error::Unavailable => StoreError::Unavailable,
            Error::Dbus(e)
                if matches!(
                    e.name(),
                    Some(
                        "org.freedesktop.DBus.Error.ServiceUnknown"
                            | "org.freedesktop.DBus.Error.NoServer"
                            | "org.freedesktop.DBus.Error.FileNotFound"
                            | "org.freedesktop.DBus.Error.NotSupported"
                            | "org.freedesktop.DBus.Error.Spawn.ServiceNotFound"
                    )
                ) =>
            {
                StoreError::Unavailable
            }
            _ => StoreError::Failed,
        }
    }

    impl PinStore for SecretService {
        fn load(&self) -> Result<Option<Zeroizing<String>>, StoreError> {
            let service = connect()?;
            let found = service.search_items(self.attributes()).map_err(map)?;
            let Some(item) = found.unlocked.first().or(found.locked.first()) else {
                return Ok(None);
            };
            item.ensure_unlocked().map_err(map)?;
            let secret = Zeroizing::new(item.get_secret().map_err(map)?);
            let text = std::str::from_utf8(&secret).map_err(|_| StoreError::Failed)?;
            Ok(Some(Zeroizing::new(text.to_owned())))
        }

        fn save(&self, pin: &str) -> Result<(), StoreError> {
            let service = connect()?;
            let collection = service.get_default_collection().map_err(map)?;
            collection.ensure_unlocked().map_err(map)?;
            collection
                .create_item(
                    "Imbuss Kasse – RKSV-Karten-PIN",
                    self.attributes(),
                    pin.as_bytes(),
                    true,
                    "text/plain",
                )
                .map_err(map)?;
            Ok(())
        }
    }
}

#[cfg(windows)]
pub(crate) mod windows {
    use super::{PinStore, StoreError};
    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_NOT_FOUND, ERROR_NO_SUCH_LOGON_SESSION,
    };
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };
    use zeroize::{Zeroize, Zeroizing};

    #[cfg_attr(test, allow(dead_code))]
    pub(crate) const TARGET: &str = "Imbuss Kasse/at.imbuss-bude.kasse/rksv-card-pin";

    /// Generische Anmeldeinformation des angemeldeten Windows-Benutzers; die
    /// Anmeldeinformationsverwaltung verschlüsselt sie mit DPAPI.
    pub(crate) struct CredentialManager {
        target: Vec<u16>,
    }

    impl CredentialManager {
        pub(crate) fn new(target: &str) -> Self {
            CredentialManager {
                target: target.encode_utf16().chain(Some(0)).collect(),
            }
        }
    }

    fn last_error() -> StoreError {
        // SAFETY: Liest nur den Fehlercode des aktuellen Threads.
        match unsafe { GetLastError() } {
            ERROR_NO_SUCH_LOGON_SESSION => StoreError::Unavailable,
            _ => StoreError::Failed,
        }
    }

    impl PinStore for CredentialManager {
        fn load(&self) -> Result<Option<Zeroizing<String>>, StoreError> {
            let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
            // SAFETY: Nullterminierter Zielname; das Ergebnis gibt CredFree frei.
            if unsafe { CredReadW(self.target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) }
                == 0
            {
                // SAFETY: Fehlercode des aktuellen Threads direkt nach dem Aufruf.
                return match unsafe { GetLastError() } {
                    ERROR_NOT_FOUND => Ok(None),
                    _ => Err(last_error()),
                };
            }
            // SAFETY: CredReadW lieferte eine gültige Struktur mit
            // CredentialBlobSize Bytes; der Puffer gehört bis CredFree uns.
            let pin = unsafe {
                let c = &*credential;
                let blob = if c.CredentialBlob.is_null() {
                    &mut [][..]
                } else {
                    std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize)
                };
                let pin = std::str::from_utf8(blob)
                    .map(|s| Zeroizing::new(s.to_owned()))
                    .map_err(|_| StoreError::Failed);
                blob.zeroize();
                CredFree(credential as *const _);
                pin
            };
            pin.map(Some)
        }

        fn save(&self, pin: &str) -> Result<(), StoreError> {
            let mut blob = Zeroizing::new(pin.as_bytes().to_vec());
            let mut user: Vec<u16> = "Imbuss".encode_utf16().chain(Some(0)).collect();
            // SAFETY: Leere Struktur, alle benötigten Felder werden gesetzt.
            let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
            credential.Type = CRED_TYPE_GENERIC;
            credential.TargetName = self.target.as_ptr() as *mut u16;
            credential.UserName = user.as_mut_ptr();
            credential.CredentialBlobSize = blob.len() as u32;
            credential.CredentialBlob = blob.as_mut_ptr();
            credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
            // SAFETY: Alle Zeiger zeigen auf gültigen Speicher bis nach dem Aufruf.
            if unsafe { CredWriteW(&credential, 0) } == 0 {
                return Err(last_error());
            }
            Ok(())
        }
    }
}

/// Austauschbarer Speicher für Tests: verfügbar, fehlend oder fehlerhaft.
#[cfg(test)]
pub(crate) mod memory {
    use super::{PinStore, StoreError};
    use std::sync::{Arc, Mutex};
    use zeroize::Zeroizing;

    #[derive(Default)]
    struct State {
        failure: Option<StoreError>,
        pin: Option<Zeroizing<String>>,
        saves: u32,
    }

    #[derive(Clone, Default)]
    pub(crate) struct MemoryStore(Arc<Mutex<State>>);

    impl MemoryStore {
        pub(crate) fn unavailable() -> Self {
            let store = Self::default();
            store.fail(Some(StoreError::Unavailable));
            store
        }
        pub(crate) fn fail(&self, failure: Option<StoreError>) {
            self.0.lock().unwrap().failure = failure;
        }
        pub(crate) fn put(&self, pin: &str) {
            self.0.lock().unwrap().pin = Some(Zeroizing::new(pin.into()));
        }
        pub(crate) fn stored(&self) -> Option<String> {
            self.0.lock().unwrap().pin.as_ref().map(|p| p.to_string())
        }
        pub(crate) fn saves(&self) -> u32 {
            self.0.lock().unwrap().saves
        }
    }

    impl PinStore for MemoryStore {
        fn load(&self) -> Result<Option<Zeroizing<String>>, StoreError> {
            let s = self.0.lock().unwrap();
            match s.failure {
                Some(e) => Err(e),
                None => Ok(s.pin.clone()),
            }
        }
        fn save(&self, pin: &str) -> Result<(), StoreError> {
            let mut s = self.0.lock().unwrap();
            if let Some(e) = s.failure {
                return Err(e);
            }
            s.saves += 1;
            s.pin = Some(Zeroizing::new(pin.into()));
            Ok(())
        }
    }
}

/// Echte Plattformspeicher. Laufen nur mit `--ignored` auf einem System mit
/// entsperrtem Schlüsselbund und nutzen einen eigenen Testeintrag.
#[cfg(test)]
mod platform_tests {
    use super::*;

    fn round_trip(store: &dyn PinStore) {
        store.save("4711").unwrap();
        assert_eq!(
            store.load().unwrap().as_deref().map(String::as_str),
            Some("4711")
        );
        store.save("123456").unwrap();
        assert_eq!(
            store.load().unwrap().as_deref().map(String::as_str),
            Some("123456")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "benötigt einen laufenden Secret Service (z. B. gnome-keyring)"]
    fn linux_secret_service_round_trip() {
        round_trip(&linux::SecretService::new("rksv-card-pin-test"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "schreibt in die Windows-Anmeldeinformationsverwaltung"]
    fn windows_credential_manager_round_trip() {
        round_trip(&windows::CredentialManager::new(
            "Imbuss Kasse/at.imbuss-bude.kasse/rksv-card-pin-test",
        ));
    }

    #[test]
    fn missing_store_is_reported_as_unavailable() {
        assert_eq!(Unavailable.load().unwrap_err(), StoreError::Unavailable);
        assert_eq!(
            Unavailable.save("1234").unwrap_err(),
            StoreError::Unavailable
        );
    }
}
