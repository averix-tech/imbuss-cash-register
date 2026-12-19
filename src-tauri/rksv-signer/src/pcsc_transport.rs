//! PC/SC-Transport (Windows WinSCard, macOS PCSC.framework, Linux pcsc-lite).

use std::ffi::{CStr, CString};

use pcsc::{Card, Context, Protocols, Scope, ShareMode, MAX_BUFFER_SIZE_EXTENDED};

use crate::transport::{CardTransport, TransportError};

/// Verbindung über den PC/SC-Dienst des Betriebssystems.
pub struct PcscTransport {
    reader: Option<String>,
    context: Option<Context>,
    card: Option<Card>,
    connected_reader: Option<String>,
}

fn map_error(error: pcsc::Error) -> TransportError {
    use pcsc::Error as E;
    match error {
        E::NoReadersAvailable | E::UnknownReader | E::ReaderUnavailable => TransportError::NoReader,
        E::NoSmartcard => TransportError::NoCard,
        E::RemovedCard => TransportError::CardRemoved,
        E::ResetCard => TransportError::CardReset,
        E::NoService | E::ServiceStopped => {
            TransportError::Communication("PC/SC-Dienst läuft nicht".into())
        }
        other => TransportError::Communication(other.to_string()),
    }
}

impl PcscTransport {
    /// `reader`: exakter Lesername oder eindeutiger Namensteil; `None` wählt den
    /// ersten Leser mit gesteckter Karte.
    pub fn new(reader: Option<String>) -> PcscTransport {
        PcscTransport {
            reader: reader.filter(|r| !r.trim().is_empty()),
            context: None,
            card: None,
            connected_reader: None,
        }
    }

    /// Listet die Namen aller angeschlossenen Kartenleser.
    pub fn list_readers() -> Result<Vec<String>, TransportError> {
        let context = Context::establish(Scope::User).map_err(map_error)?;
        let names = context.list_readers_owned().map_err(map_error)?;
        Ok(names
            .iter()
            .map(|n| n.to_string_lossy().into_owned())
            .collect())
    }

    fn context(&mut self) -> Result<&Context, TransportError> {
        let valid = self.context.as_ref().is_some_and(|c| c.is_valid().is_ok());
        if !valid {
            self.context = Some(Context::establish(Scope::User).map_err(map_error)?);
        }
        Ok(self.context.as_ref().expect("Kontext gesetzt"))
    }

    fn candidates(&mut self) -> Result<Vec<CString>, TransportError> {
        let wanted = self.reader.clone();
        let names = match self.context()?.list_readers_owned() {
            Ok(names) => names,
            Err(pcsc::Error::NoReadersAvailable) => Vec::new(),
            Err(e) => return Err(map_error(e)),
        };
        let matches: Vec<CString> = match &wanted {
            Some(want) => {
                let exact: Vec<CString> = names
                    .iter()
                    .filter(|n| n.to_string_lossy() == *want)
                    .cloned()
                    .collect();
                if exact.is_empty() {
                    names
                        .into_iter()
                        .filter(|n| n.to_string_lossy().contains(want.as_str()))
                        .collect()
                } else {
                    exact
                }
            }
            None => names,
        };
        if matches.is_empty() {
            return Err(TransportError::NoReader);
        }
        Ok(matches)
    }

    fn connect_reader(&self, name: &CStr) -> Result<Card, pcsc::Error> {
        let context = self.context.as_ref().ok_or(pcsc::Error::InvalidHandle)?;
        // A-Trust schreibt T=1 vor; manche Leser handeln nur „beliebig“ aus.
        context
            .connect(name, ShareMode::Shared, Protocols::T1)
            .or_else(|_| context.connect(name, ShareMode::Shared, Protocols::ANY))
    }
}

impl CardTransport for PcscTransport {
    fn connect(&mut self) -> Result<Vec<u8>, TransportError> {
        self.disconnect();
        let candidates = self.candidates()?;
        let mut last = TransportError::NoCard;
        for name in candidates {
            match self.connect_reader(&name) {
                Ok(card) => {
                    let status = card.status2_owned().map_err(map_error)?;
                    let atr = status.atr().to_vec();
                    self.connected_reader = Some(name.to_string_lossy().into_owned());
                    self.card = Some(card);
                    return Ok(atr);
                }
                Err(e) => last = map_error(e),
            }
            if self.reader.is_some() {
                break;
            }
        }
        Err(last)
    }

    fn transmit(&mut self, command: &[u8]) -> Result<Vec<u8>, TransportError> {
        let card = self.card.as_ref().ok_or(TransportError::CardRemoved)?;
        let mut buffer = vec![0u8; MAX_BUFFER_SIZE_EXTENDED];
        let response = card.transmit(command, &mut buffer).map_err(map_error)?;
        Ok(response.to_vec())
    }

    fn disconnect(&mut self) {
        if let Some(card) = self.card.take() {
            let _ = card.disconnect(pcsc::Disposition::LeaveCard);
        }
        self.connected_reader = None;
    }

    fn check_presence(&mut self) -> Result<(), TransportError> {
        let card = self.card.as_ref().ok_or(TransportError::CardRemoved)?;
        card.status2_owned().map(|_| ()).map_err(map_error)
    }

    fn description(&self) -> String {
        match (&self.connected_reader, &self.reader) {
            (Some(name), _) => format!("PC/SC: {name}"),
            (None, Some(name)) => format!("PC/SC: {name} (nicht verbunden)"),
            (None, None) => "PC/SC: automatische Leserwahl".into(),
        }
    }
}
