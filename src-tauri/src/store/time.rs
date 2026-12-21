//! Zeitbuchungen in UTC. Bei einer Korrektur bleibt das Original erhalten.
use super::{
    operations::{ensure_request_unused, normalize_instant},
    validate_request_id, validate_visible_text, Store,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
const ERROR: &str = "Zeitbuchungen konnten nicht verarbeitet werden.";

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    In,
    Out,
    BreakStart,
    BreakEnd,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    request_id: String,
    pub employee_id: String,
    pub recorded_by_id: String,
    kind: Kind,
    at: Option<String>,
    #[serde(default)]
    note: String,
    pub replaces_id: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    id: i64,
    employee_name: String,
    kind: Kind,
    at: String,
    note: String,
    replaces_id: Option<i64>,
    recorded_by_id: String,
    recorded_at: String,
}

fn entries(db: &Connection, id: &str) -> Result<Vec<Entry>, String> {
    let mut stmt = db
        .prepare(
            "SELECT t.id,t.employee_name,t.kind,t.at,t.note,t.replaces_id,t.recorded_by_id,t.recorded_at
      FROM time_entries t WHERE t.employee_id=? AND NOT EXISTS(SELECT 1 FROM time_entries newer WHERE newer.replaces_id=t.id)
      ORDER BY t.at,t.id",
        )
        .map_err(|_| ERROR)?;
    let rows = stmt
        .query_map([id], |r| {
            let kind = match r.get::<_, String>(2)?.as_str() {
                "in" => Kind::In,
                "out" => Kind::Out,
                "break_start" => Kind::BreakStart,
                "break_end" => Kind::BreakEnd,
                _ => return Err(rusqlite::Error::InvalidQuery),
            };
            Ok(Entry {
                id: r.get(0)?,
                employee_name: r.get(1)?,
                kind,
                at: r.get(3)?,
                note: r.get(4)?,
                replaces_id: r.get(5)?,
                recorded_by_id: r.get(6)?,
                recorded_at: r.get(7)?,
            })
        })
        .map_err(|_| ERROR)?;
    rows.collect::<Result<_, _>>().map_err(|_| ERROR.into())
}

fn kind_text(kind: Kind) -> &'static str {
    match kind {
        Kind::In => "in",
        Kind::Out => "out",
        Kind::BreakStart => "break_start",
        Kind::BreakEnd => "break_end",
    }
}

fn replay(db: &Connection, req: &Request) -> Result<Option<()>, String> {
    let found: Option<bool> = db
        .query_row(
            "SELECT employee_id=?2 AND recorded_by_id=?3 AND kind=?4 AND note=?5 AND replaces_id IS ?6 AND (?7 IS NULL OR at=?7)
        FROM time_entries WHERE request_id=?1",
            params![req.request_id, req.employee_id, req.recorded_by_id, kind_text(req.kind), req.note, req.replaces_id, req.at],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| ERROR)?;
    match found {
        None => Ok(None),
        Some(true) => Ok(Some(())),
        Some(false) => Err("Buchungs-ID bereits vergeben.".into()),
    }
}

impl Store {
    pub fn time_entries(&self, id: &str) -> Result<Vec<Entry>, String> {
        let db = self.lock()?;
        entries(&db, id)
    }

    pub fn time_saved(&self, req: &Request) -> Result<bool, String> {
        let db = self.lock()?;
        Ok(replay(&db, req)?.is_some())
    }

    pub fn record_time(&self, req: &Request) -> Result<(), String> {
        validate_request_id(&req.request_id)?;
        self.write_once(
            |db| replay(db, req),
            |db| {
                ensure_request_unused(db, &req.request_id)?;
                let now: String = db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |r| r.get(0)).map_err(|_| ERROR)?;
                let (at, name) = if let Some(replaces) = req.replaces_id {
                    validate_visible_text(&req.note, 500, "Begründung")?;
                    let at = req.at.as_deref().ok_or("Bitte die korrigierte Zeit eingeben.")?;
                    if normalize_instant(at)? != at || at > now.as_str() {
                        return Err("Ungültige Korrekturzeit.".into());
                    }
                    let name: String = db
                        .query_row("SELECT employee_name FROM time_entries WHERE id=? AND employee_id=? AND NOT EXISTS(SELECT 1 FROM time_entries WHERE replaces_id=?)", params![replaces, req.employee_id, replaces], |r| r.get(0))
                        .map_err(|_| "Bitte Zeitbuchungen neu laden.")?;
                    (at.to_owned(), name)
                } else {
                    if req.at.is_some() || !req.note.is_empty() || req.employee_id != req.recorded_by_id {
                        return Err(ERROR.into());
                    }
                    (now.clone(), super::staff::snapshot(db, Some(&req.employee_id))?.ok_or(ERROR)?)
                };
                db.execute(
                    "INSERT INTO time_entries(request_id,employee_id,employee_name,kind,at,recorded_at,recorded_by_id,note,replaces_id) VALUES(?,?,?,?,?,?,?,?,?)",
                    params![req.request_id, req.employee_id, name, kind_text(req.kind), at, now, req.recorded_by_id, req.note, req.replaces_id],
                )
                .map_err(|_| ERROR)?;
                let mut last = Kind::Out;
                for entry in entries(db, &req.employee_id)? {
                    use Kind::*;
                    if !matches!((last, entry.kind), (Out, In) | (In | BreakEnd, BreakStart | Out) | (BreakStart, BreakEnd)) {
                        return Err("Diese Reihenfolge ist nicht möglich. Bitte Kommen, Pause, Pause Ende und Gehen prüfen.".into());
                    }
                    last = entry.kind;
                }
                Ok(())
            },
        )
    }
}
