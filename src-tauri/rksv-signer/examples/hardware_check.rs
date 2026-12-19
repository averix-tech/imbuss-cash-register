//! Reproduzierbarer Test am echten Gerät (a.sign RK CHIP über PC/SC).
//!
//! ```text
//! RKSV_CARD_PIN=123456 cargo run --features pcsc --example hardware_check -- \
//!     [--reader "Teil des Lesernamens"] [--expect-serial HEX] [--count 5] [--reconnect-test]
//! ```
//!
//! Die PIN wird nur aus der Umgebungsvariable gelesen (nicht als Argument, damit
//! sie nicht in der Shell-Historie landet) und nie ausgegeben.

use std::io::{self, Write};
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::Signature;
use rksv_signer::{DeviceState, PcscTransport, RksvCardSigner, SignerConfig};
use zeroize::Zeroizing;

struct Args {
    reader: Option<String>,
    expect_serial: Option<String>,
    count: u32,
    reconnect_test: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        reader: None,
        expect_serial: None,
        count: 3,
        reconnect_test: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--reader" => args.reader = Some(it.next().ok_or("--reader braucht einen Wert")?),
            "--expect-serial" => {
                args.expect_serial = Some(it.next().ok_or("--expect-serial braucht einen Wert")?)
            }
            "--count" => {
                args.count = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .filter(|n| (1..=100).contains(n))
                    .ok_or("--count erwartet 1 bis 100")?
            }
            "--reconnect-test" => args.reconnect_test = true,
            other => return Err(format!("Unbekanntes Argument {other}")),
        }
    }
    Ok(args)
}

fn signing_input(n: u32) -> String {
    let payload = format!(
        "_R1-AT1_HW-TEST_{n}_2026-01-01T12:00:00_0,00_0,00_0,00_0,00_0,00_AAAAAAAAAAA=_0_AAAAAAAAAAA="
    );
    format!("eyJhbGciOiJFUzI1NiJ9.{}", URL_SAFE_NO_PAD.encode(payload))
}

fn step(ok: bool, text: &str) -> bool {
    println!("[{}] {text}", if ok { " OK " } else { "FEHLER" });
    ok
}

fn wait_for(signer: &mut RksvCardSigner<PcscTransport>, wanted: DeviceState, what: &str) -> bool {
    println!("… {what} (max. 60 s)");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if signer.status().state == wanted {
            return true;
        }
        sleep(Duration::from_millis(500));
    }
    false
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match PcscTransport::list_readers() {
        Ok(readers) => {
            println!("Kartenleser:");
            for r in &readers {
                println!("  - {r}");
            }
        }
        Err(e) => println!("Kartenleser nicht auflistbar: {e}"),
    }
    let config = SignerConfig {
        pin: std::env::var("RKSV_CARD_PIN").ok().map(Zeroizing::new),
        expected_serial_hex: args.expect_serial.clone(),
        ..SignerConfig::default()
    };
    let mut signer = RksvCardSigner::new(PcscTransport::new(args.reader.clone()), config);
    let mut all_ok = true;

    let status = signer.status();
    println!(
        "Status: {:?} – {} ({})",
        status.state, status.message, status.transport
    );
    all_ok &= step(status.state == DeviceState::Ready, "Gerätestatus bereit");
    let info = match signer.device_info() {
        Ok(info) => info,
        Err(e) => {
            step(false, &format!("Kartendaten lesen: {e}"));
            return ExitCode::FAILURE;
        }
    };
    println!("Karte:            {}", info.card.label());
    println!("ZDA-ID:           {}", info.zda_id);
    println!("Seriennummer hex: {}", info.certificate_serial_hex);
    println!("Seriennummer dez: {}", info.certificate_serial_decimal);
    println!("Aussteller:       {}", info.issuer);
    println!("Inhaber:          {}", info.subject);
    println!("Gültig bis (Unix):{}", info.not_after_unix);
    all_ok &= step(!info.simulated, "echte Karte (kein Simulator)");
    all_ok &= step(
        info.zda_id == "AT1",
        "Vertrauensdiensteanbieter A-Trust (AT1)",
    );

    let sign_round = |signer: &mut RksvCardSigner<PcscTransport>, label: &str, n: u32| {
        let input = signing_input(n);
        let start = Instant::now();
        match signer.sign_es256(input.as_bytes()) {
            Ok(sig) => {
                let ms = start.elapsed().as_millis();
                let independent = Signature::from_slice(&sig)
                    .map(|s| info.verifying_key.verify(input.as_bytes(), &s).is_ok())
                    .unwrap_or(false);
                step(
                    independent,
                    &format!("{label}: Signatur {n} gültig ({ms} ms)"),
                )
            }
            Err(e) => step(false, &format!("{label}: Signatur {n}: {e}")),
        }
    };
    for n in 1..=args.count {
        all_ok &= sign_round(&mut signer, "Signatur", n);
    }

    if args.reconnect_test {
        print!("Bitte jetzt die Karte ziehen … ");
        let _ = io::stdout().flush();
        all_ok &= step(
            wait_for(&mut signer, DeviceState::NoCard, "warte auf gezogene Karte"),
            "Karte gezogen erkannt (NoCard)",
        );
        let failed = signer.sign_es256(signing_input(900).as_bytes()).is_err();
        all_ok &= step(failed, "Signatur ohne Karte abgewiesen, kein Ersatzwert");
        print!("Bitte die Karte wieder stecken … ");
        let _ = io::stdout().flush();
        all_ok &= step(
            wait_for(&mut signer, DeviceState::Ready, "warte auf Karte"),
            "Karte wieder bereit",
        );
        all_ok &= sign_round(&mut signer, "Nach Wiederverbindung", 901);
    }

    if all_ok {
        println!("Ergebnis: BESTANDEN");
        ExitCode::SUCCESS
    } else {
        println!("Ergebnis: NICHT BESTANDEN");
        ExitCode::FAILURE
    }
}
