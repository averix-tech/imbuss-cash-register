//! Terminal adapters. Only opaque transaction references cross the IPC boundary.
pub mod ipc;
mod types;
pub use types::*;
mod local;
use zeroize::Zeroizing;
impl Config {
    pub fn zvt(&self) -> bool {
        matches!(self.provider.as_str(), "worldline" | "hobex")
    }
    pub fn validate(&self) -> Result<(), String> {
        if self == &Self::default() {
            return Ok(());
        }
        if !matches!(
            self.provider.as_str(),
            "sumup" | "stripe" | "worldline" | "hobex"
        ) || self.merchant.is_empty()
            || self.merchant.len() > 80
            || !self
                .merchant
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || self.terminal.is_empty()
            || self.terminal.len() > 100
            || !self
                .terminal
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c))
        {
            return Err("Bitte Händler- und Terminaldaten prüfen.".into());
        }
        if self.zvt() {
            local::validate(self)?;
        }
        Ok(())
    }
    pub fn credential(&self) -> Result<Zeroizing<String>, String> {
        self.validate()?;
        let target = format!("Imbuss/{}/{}", self.provider, self.merchant);
        credential(&target).filter(|s| !s.is_empty()).ok_or_else(|| format!("Zugangsdaten fehlen oder sind gesperrt. Bitte „{target}“ im Anmeldeinformationsspeicher prüfen."))
    }
    pub fn run(
        &self,
        secret: &str,
        action: Action,
        key: &str,
        cents: i64,
        reference: &str,
        refund_id: &str,
    ) -> Result<Outcome, String> {
        self.validate()?;
        if self.provider == "manual" || (self.test && action != Action::Test) {
            return Err("Keine Live-Zahlung möglich.".into());
        }
        if self.zvt() {
            return local::run(self, secret, action, key, cents, reference, refund_id);
        }
        gateway(
            self,
            secret,
            "terminal",
            serde_json::json!({"config":self,"action":action,"key":key,"cents":cents,"reference":reference,"refund_id":refund_id}),
        )
    }
    pub fn pair(mut self, code: String, location: String) -> Result<String, String> {
        if self.test || !matches!(self.provider.as_str(), "sumup" | "stripe") {
            return Err("Kopplung hier nicht verfügbar.".into());
        }
        self.terminal = "pair".into();
        let token = self.credential()?;
        self.terminal.clear();
        gateway(
            &self,
            &token,
            "pair",
            serde_json::json!({"config":self,"code":code,"location":location}),
        )
    }
    pub fn check(&self) -> Result<String, String> {
        self.validate()?;
        if self.provider == "manual" {
            return Ok("Manuelles Kartenterminal".into());
        }
        let result = self.run(&self.credential()?, Action::Test, "", 0, "", "")?;
        if result.status != Status::Succeeded {
            return Err(result.message);
        }
        Ok(result.message)
    }
}

// Generic credentials created with Windows Credential Manager store a UTF-16 password.
#[cfg(windows)]
fn credential(target: &str) -> Option<Zeroizing<String>> {
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };
    let name: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: name is NUL terminated. Copy into aligned, zeroized memory
    // before freeing the blob owned by the credential manager.
    unsafe {
        if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
            return None;
        }
        let len = (*ptr).CredentialBlobSize as usize;
        let mut words = Zeroizing::new(vec![0u16; len / 2]);
        if len > 0 && len % 2 == 0 && !(*ptr).CredentialBlob.is_null() {
            use zeroize::Zeroize;
            let blob = std::slice::from_raw_parts_mut((*ptr).CredentialBlob, len);
            std::ptr::copy_nonoverlapping(blob.as_ptr(), words.as_mut_ptr().cast(), len);
            blob.zeroize();
        }
        CredFree(ptr.cast());
        String::from_utf16(&words).ok().map(Zeroizing::new)
    }
}
#[cfg(target_os = "linux")]
fn credential(target: &str) -> Option<Zeroizing<String>> {
    use dbus_secret_service::{EncryptionType, SecretService};
    let service = SecretService::connect_with_max_prompt_timeout(EncryptionType::Dh, 0).ok()?;
    let collection = service.get_default_collection().ok()?;
    let entries = collection
        .search_items(std::collections::HashMap::from([(
            "imbuss-payment",
            target,
        )]))
        .ok()?;
    let [item] = entries.as_slice() else {
        return None;
    };
    if item.is_locked().ok()? {
        return None;
    }
    let bytes = Zeroizing::new(item.get_secret().ok()?);
    Some(Zeroizing::new(std::str::from_utf8(&bytes).ok()?.to_owned()))
}
#[cfg(not(any(windows, target_os = "linux")))]
fn credential(_: &str) -> Option<Zeroizing<String>> {
    None
}

// The endpoint is provisioned by the operator outside the webview. No provider
// secret, PAN or customer identity belongs on the checkout machine.
fn gateway<T: serde::de::DeserializeOwned>(
    config: &Config,
    token: &str,
    route: &str,
    body: serde_json::Value,
) -> Result<T, String> {
    const FAILED: &str = "Zahlungsdienst nicht erreichbar. Verbindung und Zugangskennung prüfen.";
    let endpoint = format!(
        "IMBUSS_PAYMENT_GATEWAY_{}_{}",
        config.provider, config.merchant
    );
    let base = std::env::var(endpoint)
        .or_else(|_| std::env::var("IMBUSS_PAYMENT_GATEWAY"))
        .map_err(|_| "IMBUSS_PAYMENT_GATEWAY ist nicht eingerichtet.")?;
    let url = reqwest::Url::parse(&base).map_err(|_| FAILED)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(FAILED.into());
    }
    let client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|_| FAILED)?;
    client
        .post(format!("{}/{route}", base.trim_end_matches('/')))
        .bearer_auth(token)
        .json(&body)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json::<Result<T, String>>())
        .map_err(|_| FAILED)?
}
