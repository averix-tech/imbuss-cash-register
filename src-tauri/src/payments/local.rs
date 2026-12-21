//! ZVT 13.12 §§2.1, 2.2, 3.1. See docs/local-payments.md for the supported profile.
use super::{Action, Config, Outcome, Status};
use std::io::{Read, Write};
use std::net::{SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const UNKNOWN: &str = "ZVT-Ergebnis unklar. Terminaljournal prüfen, Zahlung nicht wiederholen.";
const INVALID: &str = "ZVT benötigt eine private IPv4-Adresse mit Port 20007, achtstellige Terminal-ID und sechsstelliges ZVT-Passwort.";
const EUR: [u8; 2] = [0x09, 0x78];
const ACK: [u8; 3] = [0x80, 0, 0];

fn bcd<const N: usize>(digits: &str) -> Result<[u8; N], String> {
    if digits.len() != 2 * N || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID.into());
    }
    let bytes = digits.as_bytes();
    Ok(std::array::from_fn(|i| {
        (bytes[2 * i] - b'0') << 4 | (bytes[2 * i + 1] - b'0')
    }))
}

fn address(terminal: &str) -> Result<SocketAddrV4, String> {
    terminal
        .parse::<SocketAddrV4>()
        .ok()
        .filter(|a| a.ip().is_private() && a.port() == 20007)
        .ok_or_else(|| INVALID.into())
}

pub(super) fn validate(config: &Config) -> Result<(), String> {
    address(&config.terminal)?;
    if bcd::<4>(&config.merchant)? == [0; 4] {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(super) fn run(
    config: &Config,
    secret: &str,
    action: Action,
    _key: &str,
    cents: i64,
    _reference: &str,
    _refund_id: &str,
) -> Result<Outcome, String> {
    if !matches!(config.provider.as_str(), "worldline" | "hobex") {
        return Err(INVALID.into());
    }
    match action {
        Action::Refund => {
            return Ok(outcome(
                Status::RefundFailed,
                "ZVT unterstützt hier keine zugeordnete Rückzahlung. Keine Gutschrift gesendet.",
            ))
        }
        Action::Test => {}
        Action::Start if !config.test && (1..=999_999_999_999).contains(&cents) => {}
        _ => return Err("ZVT-Aktion nicht verfügbar. Vorgang direkt am Terminal prüfen.".into()),
    }
    let addr = address(&config.terminal)?;
    let tid = bcd::<4>(&config.merchant)?;
    if tid == [0; 4] {
        return Err(INVALID.into());
    }
    let password = Zeroizing::new(bcd::<3>(secret)?);
    let mut socket = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(4))
        .map_err(|_| "ZVT-Terminal nicht erreichbar. Adresse und Netzwerk prüfen.")?;
    if action == Action::Test {
        return Ok(outcome(
            Status::Succeeded,
            "TCP-Port erreichbar. Terminal-ID und Passwort wurden nicht geprüft.",
        ));
    }
    socket
        .set_write_timeout(Some(Duration::from_secs(4)))
        .map_err(|_| UNKNOWN)?;
    let mut registration = Zeroizing::new([6, 0, 6, 0, 0, 0, 0, EUR[0], EUR[1]]);
    registration[3..6].copy_from_slice(&*password);
    let mut session = Session {
        socket: &mut socket,
        deadline: Instant::now() + Duration::from_secs(12),
    };
    session.command(&registration[..])?;
    let (cmd, data) = session.frame()?;
    if cmd != 0x060f {
        return Err("ZVT-Anmeldung fehlgeschlagen. Keine Zahlung gesendet.".into());
    }
    let fields = parse(&data)?;
    session.send(&ACK)?;
    if fields.tid != Some(&tid) || fields.currency != Some(&EUR) || fields.mode.unwrap_or(0) != 0 {
        return Err("ZVT-Anmeldung prüfen. Terminal-ID, EUR oder Betriebsart nicht bestätigt. Keine Zahlung gesendet.".into());
    }
    let amount = bcd::<6>(&format!("{cents:012}"))?;
    session.deadline = Instant::now() + Duration::from_secs(180);
    session.authorize(&tid, &amount)
}

fn outcome(status: Status, message: &str) -> Outcome {
    Outcome {
        status,
        reference: String::new(),
        refund_id: String::new(),
        message: message.into(),
    }
}

struct Session<'a> {
    socket: &'a mut TcpStream,
    deadline: Instant,
}
impl Session<'_> {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.socket.write_all(bytes).map_err(|_| UNKNOWN.into())
    }
    fn read(&mut self, mut buf: &mut [u8]) -> Result<(), String> {
        while !buf.is_empty() {
            let left = self
                .deadline
                .checked_duration_since(Instant::now())
                .ok_or(UNKNOWN)?;
            self.socket
                .set_read_timeout(Some(left))
                .map_err(|_| UNKNOWN)?;
            let n = self.socket.read(buf).map_err(|_| UNKNOWN)?;
            if n == 0 {
                return Err(UNKNOWN.into());
            }
            buf = &mut buf[n..];
        }
        Ok(())
    }
    fn frame(&mut self) -> Result<(u16, Zeroizing<Vec<u8>>), String> {
        let mut header = [0; 3];
        self.read(&mut header)?;
        let size = if header[2] == 255 {
            let mut size = [0; 2];
            self.read(&mut size)?;
            u16::from_le_bytes(size) as usize
        } else {
            header[2] as usize
        };
        let mut data = Zeroizing::new(vec![0; size]);
        self.read(&mut data)?;
        Ok((u16::from_be_bytes([header[0], header[1]]), data))
    }
    fn command(&mut self, request: &[u8]) -> Result<(), String> {
        self.send(request)?;
        let (cmd, data) = self.frame()?;
        if cmd != 0x8000 || !data.is_empty() {
            return Err(UNKNOWN.into());
        }
        Ok(())
    }
    fn authorize(&mut self, tid: &[u8; 4], amount: &[u8; 6]) -> Result<Outcome, String> {
        let mut request = [6, 1, 10, 4, 0, 0, 0, 0, 0, 0, 0x49, EUR[0], EUR[1]];
        request[4..10].copy_from_slice(amount);
        self.command(&request)?;
        let mut approved = None;
        loop {
            let (cmd, data) = self.frame()?;
            match cmd {
                0x04ff if !data.is_empty() => {}
                0x040f => {
                    let fields = parse(&data)?;
                    if fields.result.ok_or(UNKNOWN)? == 0 {
                        let reference = fields.reference(tid, amount)?;
                        if approved.as_ref().is_some_and(|prev| prev != &reference) {
                            return Err(UNKNOWN.into());
                        }
                        approved = Some(reference);
                    } else if approved.is_some() {
                        return Err(UNKNOWN.into());
                    }
                }
                0x060f if data.is_empty() => {
                    let reference = approved.ok_or(UNKNOWN)?;
                    self.send(&ACK)?;
                    return Ok(Outcome {
                        reference,
                        ..outcome(Status::Succeeded, "Zahlung am ZVT-Terminal bestätigt.")
                    });
                }
                0x061e => {
                    self.send(&ACK)?;
                    if approved.is_some() {
                        return Err(UNKNOWN.into());
                    }
                    return match data.first() {
                        Some(0x6c) => Ok(outcome(
                            Status::Cancelled,
                            "Vorgang am Terminal abgebrochen.",
                        )),
                        Some(0x1d | 0x5d) => {
                            Ok(outcome(Status::Declined, "Zahlung am Terminal abgelehnt."))
                        }
                        _ => Err(UNKNOWN.into()),
                    };
                }
                _ => return Err(UNKNOWN.into()),
            }
            self.send(&ACK)?;
        }
    }
}

#[derive(Default)]
struct Fields<'a> {
    amount: Option<&'a [u8]>,
    currency: Option<&'a [u8]>,
    tid: Option<&'a [u8]>,
    receipt: Option<&'a [u8]>,
    result: Option<u8>,
    mode: Option<u8>,
}
impl Fields<'_> {
    fn reference(&self, tid: &[u8; 4], amount: &[u8; 6]) -> Result<String, String> {
        let receipt = self.receipt.ok_or(UNKNOWN)?;
        if self.amount != Some(amount)
            || self.tid != Some(tid)
            || self.currency != Some(&EUR)
            || receipt.iter().any(|b| b >> 4 > 9 || b & 15 > 9)
        {
            return Err(UNKNOWN.into());
        }
        Ok(format!(
            "{:08X}-{:02X}{:02X}",
            u32::from_be_bytes(*tid),
            receipt[0],
            receipt[1]
        ))
    }
}

// Skip optional transaction fields by their specified length. Never search inside
// other fields for a bitmap, or retain card data or terminal text in the result.
fn parse(mut buf: &[u8]) -> Result<Fields<'_>, String> {
    let mut f = Fields::default();
    let mut seen = [false; 256];
    while let Some((&tag, rest)) = buf.split_first() {
        if std::mem::replace(&mut seen[tag as usize], true) {
            return Err(UNKNOWN.into());
        }
        buf = rest;
        let size = match tag {
            0x19 | 0x27 | 0x8a | 0x8c | 0xa0 => 1,
            0x0d | 0x0e | 0x17 | 0x49 | 0x87 => 2,
            0x0b | 0x0c | 0x37 | 0x88 => 3,
            0x29 => 4,
            0xba => 5,
            4 => 6,
            0x3b => 8,
            0x2a => 15,
            0x22 | 0x4c | 0x8b | 0x3c | 0x9a => {
                let n = if matches!(tag, 0x3c | 0x9a) { 3 } else { 2 };
                let mut len = 0;
                for &d in buf.get(..n).ok_or(UNKNOWN)? {
                    if !(0xf0..=0xf9).contains(&d) {
                        return Err(UNKNOWN.into());
                    }
                    len = len * 10 + usize::from(d & 15);
                }
                buf = &buf[n..];
                len
            }
            _ => return Err(UNKNOWN.into()),
        };
        let v = buf.get(..size).ok_or(UNKNOWN)?;
        match tag {
            4 => f.amount = Some(v),
            0x19 => f.mode = Some(v[0]),
            0x27 => f.result = Some(v[0]),
            0x29 => f.tid = Some(v),
            0x49 => f.currency = Some(v),
            0x87 => f.receipt = Some(v),
            _ => {}
        }
        buf = &buf[size..];
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    const TID: [u8; 4] = [0x12, 0x34, 0x56, 0x78];
    const AMOUNT: [u8; 6] = [0, 0, 0, 0, 0x12, 0x34];
    const STATUS: [u8; 20] = [
        0x27, 0, 4, 0, 0, 0, 0, 0x12, 0x34, 0x29, 0x12, 0x34, 0x56, 0x78, 0x49, 9, 0x78, 0x87,
        0x01, 0x23,
    ];

    #[test]
    fn restrict_endpoint_and_validate_bcd() {
        for addr in [
            "localhost:20007",
            "127.0.0.1:20007",
            "8.8.8.8:20007",
            "10.0.0.2:80",
            "169.254.1.1:20007",
        ] {
            assert!(address(addr).is_err());
        }
        assert!(address("192.168.1.45:20007").is_ok());
        assert_eq!(bcd::<6>("000000001234").unwrap(), AMOUNT);
        assert!(bcd::<3>("123x56").is_err());
    }

    #[test]
    fn validate_before_acknowledgement() {
        for i in [3, 10, 15, 19] {
            let mut data = STATUS;
            data[i] = 0xff;
            assert!(parse(&data).unwrap().reference(&TID, &AMOUNT).is_err());
        }
        for end in 0..STATUS.len() {
            assert!(parse(&STATUS[..end])
                .and_then(|f| f.reference(&TID, &AMOUNT))
                .is_err());
        }
        let mut bytes = STATUS.to_vec();
        bytes.extend([0x27, 0]);
        assert!(parse(&bytes).is_err());
        assert!(parse(&[0x22, 0xf2, 0xf0, 0x27, 0]).is_err());
        assert!(parse(&[0x22, 0xf0, 0xf2, 0x27, 0])
            .unwrap()
            .result
            .is_none());
    }

    fn simulate(reply: Vec<u8>) -> Result<Outcome, String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let peer = thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = [0; 13];
            client.read_exact(&mut request).unwrap();
            assert_eq!(
                request,
                [6, 1, 10, 4, 0, 0, 0, 0, 0x12, 0x34, 0x49, 9, 0x78]
            );
            client.write_all(&ACK).unwrap();
            client.write_all(&reply).unwrap();
            client.shutdown(std::net::Shutdown::Write).unwrap();
            let mut received = Vec::new();
            client.read_to_end(&mut received).unwrap();
            received
        });
        let result = Session {
            socket: &mut socket,
            deadline: Instant::now() + Duration::from_secs(2),
        }
        .authorize(&TID, &AMOUNT);
        drop(socket);
        let received = peer.join().unwrap();
        if result.is_ok() {
            assert!(received.ends_with(&ACK))
        }
        result
    }

    #[test]
    fn approval_requires_completion() {
        let mut reply = vec![4, 0xff, 1, 0, 4, 0x0f, 20];
        reply.extend(STATUS);
        assert!(simulate(reply.clone()).is_err());
        reply.extend([6, 0xf, 0]);
        let result = simulate(reply).unwrap();
        assert_eq!(result.status, Status::Succeeded);
        assert_eq!(result.reference, "12345678-0123");
        assert!(simulate(vec![6, 0xf, 0]).is_err());
        assert_eq!(
            simulate(vec![6, 0x1e, 1, 0x6c]).unwrap().status,
            Status::Cancelled
        );
        assert_eq!(
            simulate(vec![6, 0x1e, 1, 0x1d]).unwrap().status,
            Status::Declined
        );
    }
}
