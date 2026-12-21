use super::{Action, Config, Outcome, Status};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{json, Value};
use std::time::Duration;

#[path = "cloud/stripe.rs"]
mod stripe;
#[path = "cloud/sumup.rs"]
mod sumup;

type Result<T> = std::result::Result<T, String>;
const INVALID: &str = "Anbieterantwort passt nicht zum Vorgang. Bitte beim Anbieter prüfen.";
const UNCERTAIN: &str =
    "Ergebnis unklar. Status abfragen und beim Anbieter prüfen, nicht erneut auslösen.";

pub(super) fn run(
    config: &Config,
    secret: &str,
    action: Action,
    key: &str,
    cents: i64,
    reference: &str,
    refund_id: &str,
) -> Result<Outcome> {
    let base = endpoint(config)?;
    Request {
        config,
        secret,
        action,
        key,
        cents,
        reference,
        refund_id,
        base,
        client: client()?,
    }
    .execute()
}

fn endpoint(config: &Config) -> Result<&'static str> {
    let base = match config.provider.as_str() {
        "stripe" => "https://api.stripe.com/v1",
        "sumup" => "https://api.sumup.com",
        _ => return Err("Unbekannter Zahlungsanbieter.".into()),
    };
    Ok(base)
}

pub(super) fn pair(config: &Config, secret: &str, code: &str, location: &str) -> Result<String> {
    Request {
        config,
        secret,
        action: Action::Test,
        key: "",
        cents: 0,
        reference: "",
        refund_id: "",
        base: endpoint(config)?,
        client: client()?,
    }
    .pair(code.trim(), location.trim())
}

fn client() -> Result<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| "Verbindung zum Zahlungsanbieter nicht verfügbar.".into())
}

struct Request<'a> {
    config: &'a Config,
    secret: &'a str,
    action: Action,
    key: &'a str,
    cents: i64,
    reference: &'a str,
    refund_id: &'a str,
    base: &'a str,
    client: Client,
}

fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn check(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(INVALID.into())
    }
}

fn id(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| valid(s))
        .ok_or_else(|| INVALID.into())
}

impl Request<'_> {
    fn pair(&self, code: &str, location: &str) -> Result<String> {
        let c = self.config;
        check(valid(&c.merchant) && !self.secret.is_empty())?;
        match c.provider.as_str() {
            "stripe" => {
                if !valid(code) || !valid(location) || !location.starts_with("tml_") {
                    return Err("Stripe-Registrierungscode und Standort-ID (tml_…) prüfen.".into());
                }
                self.verify_account()?;
                let r = self.send(
                    self.client
                        .post(format!("{}/terminal/readers", self.base))
                        .form(&[("registration_code", code), ("location", location)]),
                )?;
                let terminal = id(&r["id"])?;
                check(
                    terminal.starts_with("tmr_")
                        && r["location"] == location
                        && r["livemode"] == !c.test,
                )?;
                Ok(terminal.into())
            }
            "sumup" => {
                if !(8..=9).contains(&code.len())
                    || !code.bytes().all(|b| b.is_ascii_alphanumeric())
                {
                    return Err("SumUp-Kopplungscode mit 8 oder 9 Zeichen eingeben.".into());
                }
                let r = self.send(
                    self.client
                        .post(format!(
                            "{}/v0.1/merchants/{}/readers",
                            self.base, c.merchant
                        ))
                        .json(&json!({"pairing_code":code,"name":"Imbuss"})),
                )?;
                let terminal = id(&r["id"])?;
                check(
                    terminal.starts_with("rdr_")
                        && matches!(r["status"].as_str(), Some("processing" | "paired")),
                )?;
                Ok(terminal.into())
            }
            _ => Err(INVALID.into()),
        }
    }

    fn execute(&self) -> Result<Outcome> {
        let c = self.config;
        check(valid(&c.merchant) && valid(&c.terminal) && !self.secret.is_empty())?;
        if self.action != Action::Test {
            check(!c.test && valid(self.key) && self.cents > 0)?;
            if self.action != Action::Start && self.reference.is_empty() {
                return Err(
                    "Anbieterreferenz fehlt. Vorgang direkt beim Anbieter abgleichen.".into(),
                );
            }
        }
        match c.provider.as_str() {
            "stripe" => self.stripe(),
            "sumup" => self.sumup(),
            _ => Err(INVALID.into()),
        }
    }

    fn send(&self, req: RequestBuilder) -> Result<Value> {
        let response = req.bearer_auth(self.secret).send().map_err(|_| UNCERTAIN)?;
        match response.status().as_u16() {
            202 | 204 => Ok(Value::Null),
            200..=299 => response.json().map_err(|_| UNCERTAIN.into()),
            401 | 403 => Err("Anbieterzugang oder Berechtigung prüfen.".into()),
            429 => Err("Zu viele Anfragen. Status später prüfen.".into()),
            n => Err(format!("Anbieter meldet HTTP {n}. {UNCERTAIN}")),
        }
    }

    fn get(&self, path: &str) -> Result<Value> {
        self.send(self.client.get(format!("{}{path}", self.base)))
    }

    fn outcome(&self, status: Status, message: &str) -> Outcome {
        Outcome {
            status,
            reference: self.reference.into(),
            refund_id: self.refund_id.into(),
            message: message.into(),
        }
    }
}
#[cfg(test)]
#[path = "cloud/tests.rs"]
mod tests;
