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
    use super::{load_from, save_to, Keyring, PinStore, StoreError};
    use dbus_secret_service::{
        Collection, EncryptionType, Error, Item, Path, SecretService as Service,
    };
    use std::collections::HashMap;
    use zeroize::Zeroizing;

    const APPLICATION: &str = "at.imbuss-bude.kasse";
    #[cfg_attr(test, allow(dead_code))]
    pub(crate) const PURPOSE: &str = "rksv-card-pin";

    pub(crate) struct SecretService {
        purpose: &'static str,
    }

    impl SecretService {
        pub(crate) fn new(purpose: &'static str) -> Self {
            SecretService { purpose }
        }

        fn attributes(&self) -> HashMap<&'static str, &'static str> {
            HashMap::from([("application", APPLICATION), ("purpose", self.purpose)])
        }
    }

    fn connect() -> Result<Service, StoreError> {
        // Bereits die erste Statusabfrage liest die PIN. Ein gesperrter
        // Schlüsselbund darf den Offline-Start nicht mit einem Dialog blockieren.
        Service::connect_with_max_prompt_timeout(EncryptionType::Dh, 0).map_err(map)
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

    /// Verbindung zum Secret Service mit den Attributen dieses Eintrags.
    pub(crate) struct Dbus {
        service: Service,
        attributes: HashMap<&'static str, &'static str>,
    }

    fn path(id: &str) -> Result<Path<'static>, StoreError> {
        Path::new(id.to_owned()).map_err(|_| StoreError::Failed)
    }

    impl Keyring for Dbus {
        fn default_collection(&self) -> Result<Option<String>, StoreError> {
            let collection = match self.service.get_default_collection() {
                Ok(c) => c,
                Err(Error::NoResult) => return Ok(None),
                Err(e) => return Err(map(e)),
            };
            if collection.is_locked().map_err(map)? {
                return Err(StoreError::Unavailable);
            }
            Ok(Some(collection.path.to_string()))
        }

        fn items(&self, collection: &str) -> Result<Vec<(String, u64)>, StoreError> {
            let collection = Collection::new(&self.service, path(collection)?);
            collection
                .search_items(self.attributes.clone())
                .map_err(map)?
                .iter()
                .map(|item| Ok((item.path.to_string(), item.get_modified().map_err(map)?)))
                .collect()
        }

        fn secret(&self, item: &str) -> Result<Zeroizing<Vec<u8>>, StoreError> {
            let item = Item::new(&self.service, path(item)?);
            if item.is_locked().map_err(map)? {
                return Err(StoreError::Unavailable);
            }
            Ok(Zeroizing::new(item.get_secret().map_err(map)?))
        }

        fn create(&self, collection: &str, secret: &[u8]) -> Result<String, StoreError> {
            let collection = Collection::new(&self.service, path(collection)?);
            let item = collection
                .create_item(
                    "Imbuss Kasse – RKSV-Karten-PIN",
                    self.attributes.clone(),
                    secret,
                    true,
                    "text/plain",
                )
                .map_err(map)?;
            Ok(item.path.to_string())
        }

        fn delete(&self, item: &str) -> Result<(), StoreError> {
            Item::new(&self.service, path(item)?).delete().map_err(map)
        }
    }

    impl SecretService {
        pub(crate) fn connect(&self) -> Result<Dbus, StoreError> {
            Ok(Dbus {
                service: connect()?,
                attributes: self.attributes(),
            })
        }
    }

    impl PinStore for SecretService {
        fn load(&self) -> Result<Option<Zeroizing<String>>, StoreError> {
            load_from(&self.connect()?)
        }

        fn save(&self, pin: &str) -> Result<(), StoreError> {
            save_to(&self.connect()?, pin)
        }
    }
}

/// Ablage mit mehreren Sammlungen (Secret Service). Gelesen und geschrieben
/// wird ausschließlich in der aktuellen Standardsammlung; Einträge in anderen
/// Sammlungen werden nie verwendet. Nach dem Schreiben bleibt dort genau ein
/// passender Eintrag übrig.
#[cfg(any(test, target_os = "linux"))]
pub(crate) trait Keyring {
    /// Pfad der aktuellen, entsperrten Standardsammlung; `None` ohne Standardsammlung.
    fn default_collection(&self) -> Result<Option<String>, StoreError>;
    /// Passende Einträge der Sammlung mit Änderungszeit (Unix-Sekunden).
    fn items(&self, collection: &str) -> Result<Vec<(String, u64)>, StoreError>;
    fn secret(&self, item: &str) -> Result<Zeroizing<Vec<u8>>, StoreError>;
    /// Legt den Eintrag an bzw. ersetzt den mit gleichen Attributen.
    fn create(&self, collection: &str, secret: &[u8]) -> Result<String, StoreError>;
    fn delete(&self, item: &str) -> Result<(), StoreError>;
}

/// Neuester Eintrag der Standardsammlung. Mehrere gleich neue Einträge mit
/// unterschiedlicher PIN sind mehrdeutig und werden nicht verwendet.
#[cfg(any(test, target_os = "linux"))]
pub(crate) fn load_from(k: &impl Keyring) -> Result<Option<Zeroizing<String>>, StoreError> {
    let Some(collection) = k.default_collection()? else {
        return Ok(None);
    };
    let items = k.items(&collection)?;
    let Some(newest) = items.iter().map(|(_, modified)| *modified).max() else {
        return Ok(None);
    };
    let mut pin: Option<Zeroizing<Vec<u8>>> = None;
    for (id, _) in items.iter().filter(|(_, modified)| *modified == newest) {
        let secret = k.secret(id)?;
        match &pin {
            Some(p) if *p != secret => return Err(StoreError::Failed),
            Some(_) => {}
            None => pin = Some(secret),
        }
    }
    let pin = pin.ok_or(StoreError::Failed)?;
    let text = std::str::from_utf8(&pin).map_err(|_| StoreError::Failed)?;
    Ok(Some(Zeroizing::new(text.to_owned())))
}

/// Schreibt in die Standardsammlung und entfernt dort ältere Doppelungen.
#[cfg(any(test, target_os = "linux"))]
pub(crate) fn save_to(k: &impl Keyring, pin: &str) -> Result<(), StoreError> {
    let collection = k.default_collection()?.ok_or(StoreError::Failed)?;
    let created = k.create(&collection, pin.as_bytes())?;
    for (id, _) in k.items(&collection)? {
        if id != created {
            k.delete(&id)?;
        }
    }
    Ok(())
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
    use super::{load_from, save_to, Keyring, PinStore, StoreError};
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

    /// Secret Service mit mehreren Sammlungen, umschaltbarer Standardsammlung
    /// und Änderungszeiten wie beim echten Dienst (gleiche Sekunde möglich).
    #[derive(Clone, Default)]
    pub(crate) struct FakeKeyring(Arc<Mutex<Vault>>);

    /// (Eintrag, Sammlung, passend, Änderungszeit, Geheimnis)
    type FakeItem = (String, String, bool, u64, Zeroizing<Vec<u8>>);

    #[derive(Default)]
    struct Vault {
        default: Option<String>,
        locked: bool,
        items: Vec<FakeItem>,
        clock: u64,
        next: u32,
    }

    impl FakeKeyring {
        pub(crate) fn set_default(&self, collection: &str) {
            self.0.lock().unwrap().default = Some(collection.into());
        }
        pub(crate) fn set_locked(&self, locked: bool) {
            self.0.lock().unwrap().locked = locked;
        }
        /// Uhr in Sekunden weiterstellen; ohne Aufruf entstehen gleich alte Einträge.
        pub(crate) fn tick(&self) {
            self.0.lock().unwrap().clock += 1;
        }
        /// Eintrag direkt anlegen (fremde oder ältere Programmversion).
        pub(crate) fn insert(&self, collection: &str, matching: bool, secret: &str) {
            let mut v = self.0.lock().unwrap();
            v.next += 1;
            let (id, clock) = (format!("/item/{}", v.next), v.clock);
            v.items.push((
                id,
                collection.into(),
                matching,
                clock,
                Zeroizing::new(secret.as_bytes().to_vec()),
            ));
        }
        /// Passende Einträge je Sammlung.
        pub(crate) fn count(&self, collection: &str) -> usize {
            let v = self.0.lock().unwrap();
            v.items.iter().filter(|i| i.1 == collection && i.2).count()
        }
    }

    impl Keyring for FakeKeyring {
        fn default_collection(&self) -> Result<Option<String>, StoreError> {
            let v = self.0.lock().unwrap();
            if v.locked {
                return Err(StoreError::Failed);
            }
            Ok(v.default.clone())
        }
        fn items(&self, collection: &str) -> Result<Vec<(String, u64)>, StoreError> {
            let v = self.0.lock().unwrap();
            Ok(v.items
                .iter()
                .filter(|i| i.1 == collection && i.2)
                .map(|i| (i.0.clone(), i.3))
                .collect())
        }
        fn secret(&self, item: &str) -> Result<Zeroizing<Vec<u8>>, StoreError> {
            let v = self.0.lock().unwrap();
            let found = v.items.iter().find(|i| i.0 == item);
            found.map(|i| i.4.clone()).ok_or(StoreError::Failed)
        }
        fn create(&self, collection: &str, secret: &[u8]) -> Result<String, StoreError> {
            let mut v = self.0.lock().unwrap();
            let clock = v.clock;
            // Wie gnome-keyring: ersetzt den ersten Eintrag mit gleichen Attributen.
            if let Some(i) = v.items.iter_mut().find(|i| i.1 == collection && i.2) {
                i.3 = clock;
                i.4 = Zeroizing::new(secret.to_vec());
                return Ok(i.0.clone());
            }
            v.next += 1;
            let id = format!("/item/{}", v.next);
            v.items.push((
                id.clone(),
                collection.into(),
                true,
                clock,
                Zeroizing::new(secret.to_vec()),
            ));
            Ok(id)
        }
        fn delete(&self, item: &str) -> Result<(), StoreError> {
            self.0.lock().unwrap().items.retain(|i| i.0 != item);
            Ok(())
        }
    }

    impl PinStore for FakeKeyring {
        fn load(&self) -> Result<Option<Zeroizing<String>>, StoreError> {
            load_from(self)
        }
        fn save(&self, pin: &str) -> Result<(), StoreError> {
            save_to(self, pin)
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

    /// Ältere Einträge in einer anderen Sammlung (hier „session“) und
    /// Doppelungen in der Standardsammlung dürfen die gespeicherte PIN nicht
    /// verdrängen.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "benötigt einen laufenden Secret Service (z. B. gnome-keyring)"]
    fn linux_secret_service_reads_only_the_default_collection() {
        use dbus_secret_service::{EncryptionType, SecretService};
        use std::collections::HashMap;
        let store = linux::SecretService::new("rksv-card-pin-collections-test");
        let attributes = HashMap::from([
            ("application", "at.imbuss-bude.kasse"),
            ("purpose", "rksv-card-pin-collections-test"),
        ]);
        let service = SecretService::connect(EncryptionType::Dh).unwrap();
        let default = service.get_default_collection().unwrap();
        let other = service.get_collection_by_alias("session").unwrap();
        assert_ne!(default.path, other.path);
        let stale = |collection: &dbus_secret_service::Collection<'_>, pin: &str| {
            collection
                .create_item(
                    "Test",
                    attributes.clone(),
                    pin.as_bytes(),
                    false,
                    "text/plain",
                )
                .unwrap();
        };
        stale(&other, "1111");
        store.save("482916").unwrap();
        stale(&default, "2222");
        stale(&other, "3333");
        // Gleich alte, widersprüchliche Doppelungen sind mehrdeutig.
        match store.load() {
            Err(e) => assert_eq!(e, StoreError::Failed),
            Ok(pin) => assert_eq!(pin.as_deref().map(String::as_str), Some("2222")),
        }
        store.save("482916").unwrap();
        assert_eq!(default.search_items(attributes.clone()).unwrap().len(), 1);
        assert_eq!(
            store.load().unwrap().as_deref().map(String::as_str),
            Some("482916")
        );
        for item in other.search_items(attributes.clone()).unwrap() {
            item.delete().unwrap();
        }
        for item in default.search_items(attributes).unwrap() {
            item.delete().unwrap();
        }
        assert_eq!(store.load().unwrap(), None);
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
