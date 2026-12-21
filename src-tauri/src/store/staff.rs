//! Stammdaten und Anmeldung. Nur die Anmeldung lebt im Arbeitsspeicher.
use super::{operations::ensure_request_unused, validate_request_id, validate_visible_text, Store};
use argon2::{password_hash::SaltString, Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const INVALID: &str = "Bitte einen aktiven Mitarbeiter wählen.";
const DENIED: &str = "Nur die Leitung darf diese Änderung vornehmen.";
const ERROR: &str = "Mitarbeiterdaten konnten nicht verarbeitet werden.";

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Leitung,
    Mitarbeiter,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Employee {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub active: bool,
    pub has_pin: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmployeeRequest {
    pub request_id: String,
    pub id: String,
    name: String,
    role: Role,
    active: bool,
    // None behält die bisherige PIN, eine leere Eingabe entfernt sie.
    pin: Option<String>,
}

fn hash(bytes: &[u8]) -> Result<String, String> {
    let salt = SaltString::encode_b64(uuid::Uuid::new_v4().as_bytes()).map_err(|_| ERROR)?;
    Argon2::default()
        .hash_password(bytes, &salt)
        .map(|p| p.to_string())
        .map_err(|_| ERROR.into())
}

fn matches(bytes: &[u8], stored: &str) -> bool {
    PasswordHash::new(stored)
        .is_ok_and(|hash| Argon2::default().verify_password(bytes, &hash).is_ok())
}

pub(super) fn snapshot(db: &Connection, id: Option<&str>) -> Result<Option<String>, String> {
    let Some(id) = id else {
        return if db
            .query_row("SELECT EXISTS(SELECT 1 FROM employees)", [], |r| {
                r.get::<_, bool>(0)
            })
            .map_err(|_| ERROR)?
        {
            Err(INVALID.into())
        } else {
            Ok(None)
        };
    };
    db.query_row(
        "SELECT name FROM employees WHERE id=? AND active=1",
        [id],
        |r| r.get(0),
    )
    .map(Some)
    .map_err(|_| INVALID.into())
}

#[derive(Default)]
pub struct Login {
    pub current: Option<String>,
    failures: HashMap<String, (u8, Instant)>,
}

impl Login {
    pub fn authorize(&self, store: &Store, id: Option<&str>, manager: bool) -> Result<(), String> {
        if self.current.as_deref() != id {
            return Err(INVALID.into());
        }
        let conn = store.lock()?;
        snapshot(&conn, id)?;
        if manager
            && id.is_some()
            && !conn
                .query_row(
                    "SELECT role='leitung' FROM employees WHERE id=?",
                    [id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(|_| ERROR)?
        {
            return Err(DENIED.into());
        }
        Ok(())
    }

    pub fn verify(&mut self, store: &Store, id: &str, pin: &str) -> Result<(), String> {
        let conn = store.lock()?;
        let stored: Option<String> = conn
            .query_row(
                "SELECT pin_hash FROM employees WHERE active=1 AND id=?",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| INVALID)?;
        if let Some(hash) = stored {
            let locked = "Zu viele Fehlversuche. Bitte 30 Sekunden warten.";
            let (attempts, last) = self
                .failures
                .entry(id.to_owned())
                .or_insert((0, Instant::now()));
            if *attempts >= 5 {
                if last.elapsed() < Duration::from_secs(30) {
                    return Err(locked.into());
                }
                *attempts = 0;
            }
            if pin.len() > 6 || !matches(pin.as_bytes(), &hash) {
                *attempts += 1;
                *last = Instant::now();
                return Err(if *attempts == 5 {
                    locked
                } else {
                    "Falsche PIN."
                }
                .into());
            }
            self.failures.remove(id);
        }
        self.current = Some(id.to_owned());
        Ok(())
    }
}

fn replay(db: &Connection, req: &EmployeeRequest) -> Result<Option<()>, String> {
    let digest: Option<String> = db
        .query_row(
            "SELECT digest FROM employee_requests WHERE request_id=?",
            [&req.request_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| ERROR)?;
    let Some(digest) = digest else {
        return Ok(None);
    };
    if !matches(
        &Zeroizing::new(serde_json::to_vec(req).map_err(|_| ERROR)?),
        &digest,
    ) {
        return Err("Buchungs-ID bereits vergeben.".into());
    }
    Ok(Some(()))
}

impl Store {
    pub fn employees(&self) -> Result<Vec<Employee>, String> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT id,name,role='leitung',active,pin_hash IS NOT NULL FROM employees ORDER BY name,id").map_err(|_| ERROR)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Employee {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    role: if r.get(2)? {
                        Role::Leitung
                    } else {
                        Role::Mitarbeiter
                    },
                    active: r.get(3)?,
                    has_pin: r.get(4)?,
                })
            })
            .map_err(|_| ERROR)?;
        rows.collect::<Result<_, _>>().map_err(|_| ERROR.into())
    }

    pub fn employee_saved(&self, req: &EmployeeRequest) -> Result<bool, String> {
        let db = self.lock()?;
        Ok(replay(&db, req)?.is_some())
    }

    pub fn save_employee(&self, req: &EmployeeRequest) -> Result<(), String> {
        validate_request_id(&req.request_id)?;
        validate_request_id(&req.id)?;
        validate_visible_text(req.name.trim(), 40, "Name")?;
        self.write_once(
            |db| replay(db, req),
            |db| {
                ensure_request_unused(db, &req.request_id)?;
                let pin = match req.pin.as_deref() {
                    Some(pin) if !pin.is_empty() => {
                        if !(4..=6).contains(&pin.len()) || !pin.bytes().all(|v| v.is_ascii_digit()) {
                            return Err("Die PIN muss 4 bis 6 Ziffern haben.".into());
                        }
                        Some(hash(pin.as_bytes())?)
                    }
                    _ => None,
                };
                let role = if req.role == Role::Leitung { "leitung" } else { "mitarbeiter" };
                db.execute(
                    "INSERT INTO employees(id,name,role,active,pin_hash,created_at)
                VALUES (?1,?2,?3,?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                ON CONFLICT(id) DO UPDATE SET name=?2,role=?3,active=?4,pin_hash=CASE WHEN ?6 THEN ?5 ELSE pin_hash END",
                    params![req.id, req.name.trim(), role, req.active, pin, req.pin.is_some()],
                )
                .map_err(|_| ERROR)?;
                if !db.query_row("SELECT EXISTS(SELECT 1 FROM employees WHERE active=1 AND role='leitung')", [], |r| r.get::<_, bool>(0)).map_err(|_| ERROR)? {
                    return Err("Es muss mindestens eine aktive Leitung geben.".into());
                }
                let digest = hash(&Zeroizing::new(serde_json::to_vec(req).map_err(|_| ERROR)?))?;
                db.execute("INSERT INTO employee_requests(request_id,digest) VALUES (?,?)", params![req.request_id, digest]).map_err(|_| ERROR)?;
                Ok(())
            },
        )
    }
}

pub(super) fn sale_employee(
    db: &Connection,
    sale: i64,
) -> Result<(Option<String>, Option<String>), String> {
    // Die Sicherungsprüfung liest auch das unberührte Schema vor der Probeöffnung.
    if db
        .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map_err(|_| ERROR)?
        < 12
    {
        return Ok((None, None));
    }
    db.query_row(
        "SELECT employee_id,employee_name FROM sales WHERE id=?",
        [sale],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(|_| ERROR.into())
}
