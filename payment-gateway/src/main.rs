//! One instance, one checkout and one dedicated reader. See docs/gateway.md.
#[path = "../../src-tauri/src/payments/cloud.rs"]
mod cloud;
#[path = "../../src-tauri/src/payments/types.rs"]
#[allow(dead_code)] // State is used only by the checkout IPC layer.
mod types;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header::AUTHORIZATION, HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use std::{
    env,
    path::Path,
    sync::{Arc, Mutex},
};
use subtle::ConstantTimeEq;
use types::{Action, Config, Outcome, Status};

const DENIED: &str = "Vorgang stimmt nicht mit dem Zahlungsjournal überein.";
const UNCERTAIN: &str = "Vorgang bereits begonnen. Beim Anbieter prüfen, nicht erneut auslösen.";
type Result<T> = std::result::Result<T, String>;
fn db_error(_: rusqlite::Error) -> String {
    "Zahlungsjournal nicht verfügbar. Beim Anbieter prüfen.".into()
}
fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(DENIED.into())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payment {
    config: Config,
    action: Action,
    key: String,
    cents: i64,
    reference: String,
    refund_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    config: Config,
    code: String,
    location: String,
}

struct Gateway {
    config: Config,
    secret: String,
    db: Connection,
}

impl Gateway {
    fn new(db: Connection, mut config: Config, secret: String) -> Result<Self> {
        require(
            matches!(config.provider.as_str(), "stripe" | "sumup")
                && !config.merchant.is_empty()
                && !secret.is_empty(),
        )?;
        // EXCLUSIVE retains the file lock across commits and outbound requests.
        db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS binding(id INTEGER PRIMARY KEY CHECK(id=1),provider TEXT,merchant TEXT,test INTEGER,terminal TEXT);
            CREATE TABLE IF NOT EXISTS payments(
                key TEXT PRIMARY KEY,cents INTEGER NOT NULL,reference TEXT UNIQUE,
                processed INTEGER NOT NULL DEFAULT 0,cancelled INTEGER NOT NULL DEFAULT 0,
                result TEXT, refund_key TEXT UNIQUE, refund_result TEXT
            );").map_err(db_error)?;
        db.execute(
            "INSERT OR IGNORE INTO binding VALUES(1,?,?,?,?)",
            params![
                config.provider,
                config.merchant,
                config.test,
                config.terminal
            ],
        )
        .map_err(db_error)?;
        let stored = db
            .query_row(
                "SELECT terminal FROM binding WHERE provider=? AND merchant=? AND test=?",
                params![config.provider, config.merchant, config.test],
                |row| row.get::<_, String>(0),
            )
            .map_err(db_error)?;
        require(config.terminal.is_empty() || config.terminal == stored)?;
        config.terminal = stored;
        Ok(Self { config, secret, db })
    }

    fn pair(&mut self, req: Pair) -> Result<String> {
        require(!self.config.test && req.config == self.config && self.config.terminal.is_empty())?;
        let id = cloud::pair(&self.config, &self.secret, &req.code, &req.location)?;
        require(
            self.db
                .execute("UPDATE binding SET terminal=? WHERE terminal=''", [&id])
                .map_err(db_error)?
                == 1,
        )?;
        self.config.terminal = id.clone();
        Ok(id)
    }

    fn payment(&self, mut req: Payment) -> Result<Outcome> {
        if req.action == Action::Poll && req.reference.is_empty() {
            require(req.config == self.config)?;
            req.reference=self.db.query_row(
                "SELECT reference FROM payments WHERE key=? AND cents=? AND reference IS NOT NULL",
                params![req.key,req.cents],|r|r.get(0)
            ).optional().map_err(db_error)?.ok_or(UNCERTAIN)?;
        }
        self.execute(&req, || {
            cloud::run(
                &self.config,
                &self.secret,
                req.action,
                &req.key,
                req.cents,
                &req.reference,
                &req.refund_id,
            )
        })
    }

    fn execute(&self, req: &Payment, send: impl FnOnce() -> Result<Outcome>) -> Result<Outcome> {
        use Action::*;
        let Payment {
            config,
            key,
            cents,
            action,
            reference,
            refund_id,
        } = req;
        require(*config == self.config && !config.terminal.is_empty())?;
        if *action == Test {
            require(reference.is_empty() && refund_id.is_empty() && *cents == 0)?;
            return send();
        }
        require(
            !config.test
                && *cents > 0
                && *action != Status
                && uuid::Uuid::parse_str(key)
                    .is_ok_and(|id| id.to_string() == *key && !id.is_nil()),
        )?;
        let refund = matches!(action, Refund | PollRefund);
        require(*action == PollRefund || refund_id.is_empty())?;
        if *action == Start {
            require(reference.is_empty())?;
            let cached = self
                .db
                .query_row(
                    "SELECT cents,result FROM payments WHERE key=?",
                    [key],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)),
                )
                .optional()
                .map_err(db_error)?;
            if let Some((amount, result)) = cached {
                require(amount == *cents)?;
                return decode(result);
            }
            // Autocommit BEFORE sending. A crash leaves a durable tombstone.
            self.db
                .execute(
                    "INSERT INTO payments(key,cents) VALUES(?,?)",
                    params![key, cents],
                )
                .map_err(db_error)?;
        } else {
            require(!reference.is_empty())?;
            let (owner,processed,cancelled,previous,refund_key,refund_result)=self.db.query_row(
                "SELECT key,processed,cancelled,result,refund_key,refund_result FROM payments WHERE reference=? AND cents=?",
                params![reference,cents],|r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,r.get::<_,bool>(2)?,r.get(3)?,r.get::<_,Option<String>>(4)?,r.get(5)?))
            ).optional().map_err(db_error)?.ok_or(DENIED)?;
            let previous = decode(previous)?;
            if refund {
                require(previous.status == types::Status::Succeeded && key != &owner)?;
                if let Some(existing) = refund_key {
                    require(existing == *key)?;
                    if *action == Refund {
                        return decode(refund_result);
                    }
                    if let Some(data) = refund_result {
                        let last = decode(Some(data))?;
                        require(refund_id.is_empty() || *refund_id == last.refund_id)?;
                        if last.status != types::Status::Refunding {
                            return Ok(last);
                        }
                    } else {
                        require(refund_id.is_empty())?
                    }
                } else {
                    require(*action == Refund)?;
                    self.db
                        .execute(
                            "UPDATE payments SET refund_key=? WHERE reference=?",
                            params![key, reference],
                        )
                        .map_err(db_error)?;
                }
            } else {
                require(*key == owner)?;
                if matches!(
                    previous.status,
                    types::Status::Succeeded | types::Status::Declined | types::Status::Cancelled
                ) {
                    return Ok(previous);
                }
                match action {
                    Process => {
                        require(config.provider == "stripe" && !cancelled)?;
                        if processed {
                            return if previous.status == types::Status::Ready {
                                Err(UNCERTAIN.into())
                            } else {
                                Ok(previous)
                            };
                        }
                        require(previous.status == types::Status::Ready)?;
                        self.db
                            .execute("UPDATE payments SET processed=1 WHERE key=?", [key])
                            .map_err(db_error)?;
                    }
                    Cancel => {
                        // SumUp cancellation affects the current reader, never cancel a past attempt.
                        require(!cancelled && self.db.execute("UPDATE payments SET cancelled=1 WHERE key=? AND rowid=(SELECT max(rowid) FROM payments)",[key]).map_err(db_error)?==1)?;
                    }
                    Poll => {}
                    _ => return Err(DENIED.into()),
                }
            }
        }
        let out = send()?;
        require(!out.reference.is_empty() && (*action == Start || out.reference == *reference))?;
        let data = serde_json::to_string(&out).map_err(|_| UNCERTAIN)?;
        let updated = if refund {
            self.db.execute(
                "UPDATE payments SET refund_result=? WHERE refund_key=?",
                params![data, key],
            )
        } else {
            self.db.execute(
                "UPDATE payments SET result=?,reference=? WHERE key=?",
                params![data, out.reference, key],
            )
        }
        .map_err(db_error)?;
        require(updated == 1)?;
        Ok(out)
    }
}
fn decode(data: Option<String>) -> Result<Outcome> {
    serde_json::from_str(&data.ok_or(UNCERTAIN)?).map_err(|_| UNCERTAIN.into())
}

#[derive(Clone)]
struct Server {
    token: Arc<String>,
    gateway: Arc<Mutex<Gateway>>,
}
impl Server {
    async fn dispatch<T: serde::de::DeserializeOwned + Send + 'static, U: Send + 'static>(
        self,
        headers: HeaderMap,
        body: Bytes,
        call: impl FnOnce(&mut Gateway, T) -> Result<U> + Send + 'static,
    ) -> std::result::Result<Json<Result<U>>, StatusCode> {
        let mut auth = headers.get_all(AUTHORIZATION).iter();
        let value = auth.next().ok_or(StatusCode::UNAUTHORIZED)?;
        if auth.next().is_some() || !bool::from(self.token.as_bytes().ct_eq(value.as_bytes())) {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let req = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
        tokio::task::spawn_blocking(move || {
            let mut gw = self
                .gateway
                .try_lock()
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            Ok(Json(call(&mut gw, req)))
        })
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    }
}

fn setting(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} fehlt"))
}

#[tokio::main]
async fn main() {
    let token = setting("IMBUSS_TOKEN");
    assert!(
        token.len() == 64 && token.bytes().all(|c| c.is_ascii_hexdigit()),
        "IMBUSS_TOKEN ungültig"
    );
    let config = Config {
        provider: setting("IMBUSS_PROVIDER"),
        merchant: setting("IMBUSS_MERCHANT"),
        test: setting("IMBUSS_TEST")
            .parse()
            .expect("IMBUSS_TEST muss true oder false sein"),
        terminal: env::var("IMBUSS_TERMINAL").unwrap_or_default(),
    };
    let path = setting("IMBUSS_DB");
    assert!(
        Path::new(&path).is_absolute(),
        "IMBUSS_DB benötigt einen absoluten Pfad"
    );
    let db = Connection::open(path).expect("Journal nicht verfügbar");
    let gateway = Gateway::new(db, config, setting("IMBUSS_SECRET"))
        .expect("Gateway-Konfiguration oder Journal prüfen");
    let server = Server {
        token: Arc::new(format!("Bearer {token}")),
        gateway: Arc::new(Mutex::new(gateway)),
    };
    let app = Router::new()
        .route(
            "/terminal",
            post(|State(s): State<Server>, h: HeaderMap, b: Bytes| {
                s.dispatch(h, b, |g, p| g.payment(p))
            }),
        )
        .route(
            "/pair",
            post(|State(s): State<Server>, h: HeaderMap, b: Bytes| s.dispatch(h, b, Gateway::pair)),
        )
        .layer(DefaultBodyLimit::max(8192))
        .with_state(server);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8787")
        .await
        .expect("Gateway-Port belegt");
    axum::serve(listener, app).await.expect("Gateway-Fehler");
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Gateway, Payment) {
        let config = Config {
            provider: "stripe".into(),
            merchant: "acct_store".into(),
            terminal: "tmr_reader".into(),
            test: false,
        };
        let gw = Gateway::new(
            Connection::open_in_memory().unwrap(),
            config.clone(),
            "fake".into(),
        )
        .unwrap();
        let req = Payment {
            config,
            action: Action::Start,
            key: "dacde421-381f-4059-9ba7-bdced47d9deb".into(),
            cents: 100,
            reference: String::new(),
            refund_id: String::new(),
        };
        (gw, req)
    }
    fn reply(status: Status) -> Result<Outcome> {
        Ok(Outcome {
            status,
            reference: "pi_one".into(),
            refund_id: if matches!(status, Status::Refunded | Status::Refunding) {
                "re_one".into()
            } else {
                "".into()
            },
            message: String::new(),
        })
    }
    fn never() -> Result<Outcome> {
        panic!("unexpected provider request")
    }

    #[test]
    fn ambiguous_request_cannot_be_replayed() {
        let (g, p) = fixture();
        assert!(g.execute(&p, || Err("timeout".into())).is_err());
        assert!(g.execute(&p, never).is_err());
    }
    #[test]
    fn enforce_payment_and_refund_ownership() {
        let (mut g, mut p) = fixture();
        assert!(g
            .pair(Pair {
                config: p.config.clone(),
                code: String::new(),
                location: String::new()
            })
            .is_err());
        g.execute(&p, || reply(Status::Ready)).unwrap();
        assert_eq!(g.execute(&p, never).unwrap().status, Status::Ready);
        p.cents = 99;
        assert!(g.execute(&p, never).is_err());
        p.action = Action::Process;
        p.reference = "pi_one".into();
        assert!(g.execute(&p, never).is_err());
        p.cents = 100;
        p.config.merchant = "acct_other".into();
        assert!(g.execute(&p, never).is_err());
        p.config = g.config.clone();
        p.reference = "pi_other".into();
        assert!(g.execute(&p, never).is_err());
        p.reference = "pi_one".into();
        g.execute(&p, || reply(Status::Pending)).unwrap();
        assert_eq!(g.execute(&p, never).unwrap().status, Status::Pending);
        p.action = Action::Poll;
        g.execute(&p, || reply(Status::Succeeded)).unwrap();
        // Recover a lost response from the journal, even if the register did not persist the ID.
        assert_eq!(
            g.payment(Payment {
                config: p.config.clone(),
                key: p.key.clone(),
                action: Action::Poll,
                cents: p.cents,
                reference: String::new(),
                refund_id: String::new()
            })
            .unwrap()
            .reference,
            "pi_one"
        );
        p.action = Action::Refund;
        assert!(g.execute(&p, never).is_err());
        p.key = "f36ddc27-065a-4f48-a6f6-246bdc6165fc".into();
        g.execute(&p, || reply(Status::Refunding)).unwrap();
        assert_eq!(g.execute(&p, never).unwrap().status, Status::Refunding);
        let key = p.key.clone();
        p.key = "f36ddc27-065a-4f48-a6f6-246bdc6165fd".into();
        assert!(g.execute(&p, never).is_err());
        p.action = Action::PollRefund;
        assert!(g.execute(&p, never).is_err());
        p.key = key;
        p.refund_id = "re_other".into();
        assert!(g.execute(&p, never).is_err());
        p.refund_id = "re_one".into();
        g.execute(&p, || reply(Status::Refunded)).unwrap();
        assert_eq!(g.execute(&p, never).unwrap().status, Status::Refunded);
    }

    #[tokio::test]
    async fn reject_bad_token_before_deserialization() {
        let (g, _) = fixture();
        let s = Server {
            token: Arc::new("Bearer abc".into()),
            gateway: Arc::new(Mutex::new(g)),
        };
        let mut h = HeaderMap::new();
        h.insert(AUTHORIZATION, "Bearer xyz".parse().unwrap());
        assert_eq!(
            s.dispatch(h, Bytes::new(), Gateway::pair)
                .await
                .unwrap_err(),
            StatusCode::UNAUTHORIZED
        );
    }
}
