//! Ein DEP pro Kasse. Die Buchung und ihr unveränderlicher Fiskalbeleg teilen
//! sich immer die Transaktion und den Generationswechsel des Verkaufsjournals.
use super::{
    bump_generation, load_sale_header_by_id, load_sale_vat, operations, validate_note,
    validate_request_id, validate_visible_text, Store,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use jiff::{civil::Date, Timestamp};
use rksv_core::{
    prepare_receipt, vienna_local_time, AesKey, ChainState, DepCheckOptions, DepEntry, RateGross,
    ReceiptInput, ReceiptKind as Kind, RegisterIdentity, SignatureOutcome, SignedReceipt,
    SigningDevice, TaxSums,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
mod card;
pub(crate) use card::CardPinStatus;
#[cfg(test)]
pub(crate) use card::{connected as test_card, test_card_activity, test_without_pin};
#[cfg(test)]
thread_local! { static TIME:std::cell::Cell<Option<Timestamp>>=const{std::cell::Cell::new(None)}; }
#[cfg(test)]
pub(crate) fn test_time(t: Option<Timestamp>) {
    TIME.set(t)
}

type Result<T> = std::result::Result<T, String>;
const INVALID: &str = "RKSV-Daten unvollständig oder widersprüchlich. Kassenstand prüfen.";
const LOCKED: &str = "Vor dem Kassieren die Inbetriebnahme unter Schicht → RKSV abschließen.";
fn error(e: impl std::fmt::Display) -> String {
    format!("RKSV: {e}")
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key].as_str().ok_or_else(|| format!("Feld {key} fehlt."))
}
fn now() -> Timestamp {
    #[cfg(test)]
    if let Some(t) = TIME.get() {
        return t;
    }
    Timestamp::now()
}
fn today() -> Result<String> {
    Ok(vienna_local_time(now().as_millisecond()).map_err(error)?[..10].to_string())
}
fn date(value: &str, min: &str) -> Result<()> {
    if value.parse::<Date>().map_err(error)?.to_string() != value
        || value < min
        || value > today()?.as_str()
    {
        return Err("Datum außerhalb des zulässigen Zeitraums.".into());
    }
    Ok(())
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    business: Value,
    id: String,
    signer: Value,
    certificate: String,
    zda: String,
    aes: String,
    registration: Value,
    verification: Value,
    annual_pending: Option<i64>,
    outage: Value,
    last_export: Option<String>,
    first_sale: Option<i64>,
    chain: ChainState,
}

impl Config {
    fn load(db: &Connection) -> Result<Self> {
        let raw: String = db
            .query_row("SELECT config FROM fiscal_state WHERE slot=1", [], |row| {
                row.get(0)
            })
            .map_err(error)?;
        let c: Self = serde_json::from_str(&raw).map_err(error)?;
        let last = receipt(db, "number=(SELECT MAX(number) FROM fiscal_receipts)", [])?;
        if last
            .as_ref()
            .map(|r| &r.next_state)
            .cloned()
            .unwrap_or_default()
            != c.chain
            || c.first_sale.is_some() != c.chain.is_started()
            || (c.chain.outage.is_some() && c.outage.is_null())
        {
            return Err(INVALID.into());
        }
        Ok(c)
    }
    fn save(&self, db: &Connection) -> Result<()> {
        if db
            .execute(
                "UPDATE fiscal_state SET config=? WHERE slot=1",
                [serde_json::to_string(self).map_err(error)?],
            )
            .map_err(error)?
            != 1
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    fn active(&self) -> bool {
        self.chain.is_started()
            && self.verification["result"] == "ok"
            && self.verification["receiptNumber"] == "1"
            && self.registration["registeredOn"].is_string()
    }
    fn allow_payment(&self) -> Result<()> {
        self.require_open()?;
        if self.chain.is_started() && !self.active() {
            return Err(LOCKED.into());
        }
        Ok(())
    }
    fn require_open(&self) -> Result<()> {
        if self.chain.closed {
            return Err("Diese Kasse wurde mit einem Schlussbeleg außer Betrieb genommen.".into());
        }
        Ok(())
    }
    fn identity(&self) -> Result<RegisterIdentity> {
        RegisterIdentity::new(&self.id, AesKey::from_base64(&self.aes).map_err(error)?, 8)
            .map_err(error)
    }
    fn device(&self) -> Result<SigningDevice> {
        SigningDevice::new(
            &self.zda,
            field(&self.signer, "certificateSerial")?,
            rksv_core::verifying_key_from_base64(&self.certificate).map_err(error)?,
        )
        .map_err(error)
    }
    fn status(&self, db: &Connection) -> Result<Value> {
        let get = |n: i64| -> Result<Option<Value>> {
            receipt(db, "number=?", [n])?
                .map(|r| view(db, &r, &self.id, false))
                .transpose()
        };
        let annual_checks = annual_checks(db)?;
        let period = if self.chain.closed {
            None
        } else {
            next_period(db)?
        };
        let day = today()?;
        let due = period.filter(|p| p.as_str() < &day[..7]);
        let annual = due.as_ref().is_some_and(|p| p.ends_with("-12"));
        Ok(json!({
            "annualVerification":annual_checks.last(),"annualVerifications":annual_checks,
            "mode":if self.chain.closed{"closed"}else if self.active(){"production"}else{"setup"},
            "business":self.business,"registerId":(!self.id.is_empty()).then_some(&self.id),
            "signerOptions":[{"id":"atrust","label":"A-Trust a.sign RK CHIP","offline":true,"hint":"PC/SC"}],
            "cardPin":card::pin_status(),
            "signer":self.signer,
            "aesChecksum":if self.aes.is_empty(){None}else{Some(self.identity()?.aes_key().check_value())},
            "startReceipt":get(1)?,"registration":self.registration,"startVerification":self.verification,
            "outage":self.outage,
            "due":{"monthly":if annual{None}else{due.as_ref()},"annual":if annual{due.as_deref().map(|v| &v[..4])}else{None}},
            "annualVerificationPending":get(self.annual_pending.unwrap_or(0))?,
            "lastReceipt":get(self.chain.receipt_count as i64)?,"lastDepExportAt":self.last_export
        }))
    }
}

fn receipt(
    db: &Connection,
    condition: &str,
    args: impl rusqlite::Params,
) -> Result<Option<SignedReceipt>> {
    let raw: Option<String> = db
        .query_row(
            &format!("SELECT receipt FROM fiscal_receipts WHERE {condition}"),
            args,
            |row| row.get(0),
        )
        .optional()
        .map_err(error)?;
    raw.map(|s| serde_json::from_str(&s).map_err(error))
        .transpose()
}
fn view(db: &Connection, r: &SignedReceipt, id: &str, sale: bool) -> Result<Value> {
    let time = Timestamp::from_millisecond(r.next_state.last_receipt_unix_millis.ok_or(INVALID)?)
        .map_err(error)?
        .to_string();
    let kind = match (r.kind, sale) {
        (Kind::Sale, false) => json!("normal"),
        (Kind::Cancellation, true) => json!("reversal"),
        _ => json!(r.kind),
    };
    Ok(if sale {
        json!({"kind":kind,"registerId":id,"receiptId":r.receipt_number,"issuedAt":time,"qrPayload":r.qr_code,"signatureFailed":!r.signed})
    } else {
        let (period, replaces) = if matches!(r.kind, Kind::Annual | Kind::Monthly) {
            db.query_row(
                "SELECT period, (SELECT json_extract(event,'$.replaces') FROM fiscal_events
                  WHERE json_extract(event,'$.replacement')=?1)
                 FROM fiscal_receipts WHERE number=?1",
                [&r.receipt_number],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                    ))
                },
            )
            .map_err(error)?
        } else {
            (None, None)
        };
        json!({"period":period,"replaces":replaces,"kind":kind,"receiptNumber":r.receipt_number,"createdAt":time,"qrPayload":r.qr_code,"signatureFailed":!r.signed,"totalCents":r.amounts.total().map_err(error)?})
    })
}

// Auch bestehende Prüfungen aus dem unveränderlichen Ereignisjournal lesen.
fn annual_checks(db: &Connection) -> Result<Vec<Value>> {
    let mut stmt = db
        .prepare(
            "SELECT recorded_at,json_extract(event,'$.input') FROM fiscal_events
         WHERE json_extract(event,'$.action')='verify'
           AND json_extract(event,'$.input.receipt')='annual' ORDER BY id",
        )
        .map_err(error)?;
    let mut rows = stmt.query([]).map_err(error)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().map_err(error)? {
        let mut record: Value =
            serde_json::from_str(&row.get::<_, String>(1).map_err(error)?).map_err(error)?;
        record["recordedAt"] = json!(row.get::<_, String>(0).map_err(error)?);
        result.push(record);
    }
    Ok(result)
}
pub(super) fn require_open(db: &Connection) -> Result<()> {
    Config::load(db)?.require_open()
}
pub(super) fn require_demo(db: &Connection) -> Result<()> {
    if Config::load(db)?.chain.is_started() {
        return Err("Der Belegkopf ist seit dem Startbeleg festgeschrieben.".into());
    }
    Ok(())
}
pub(super) fn sale_receipt(db: &Connection, sale: i64) -> Result<Option<Value>> {
    let c = Config::load(db)?;
    let r = receipt(db, "sale_id=?", [sale])?;
    if c.first_sale.is_some_and(|first| sale >= first) != r.is_some() {
        return Err(INVALID.into());
    }
    r.map(|r| view(db, &r, &c.id, true)).transpose()
}

fn amounts(db: &Connection, id: i64) -> Result<TaxSums> {
    let rates: Vec<_> = load_sale_vat(db, id)?
        .into_iter()
        .map(|v| RateGross {
            vat_permille: v.vat_rate,
            gross_cents: v.gross_cents,
        })
        .collect();
    TaxSums::from_rates(&rates).map_err(error)
}
fn event(db: &Connection, data: &Value) -> Result<()> {
    db.execute(
        "INSERT INTO fiscal_events(recorded_at,event) VALUES(?,?)",
        params![now().to_string(), data.to_string()],
    )
    .map_err(error)?;
    Ok(())
}
fn outage(db: &Connection, c: &mut Config, reason: &str, detected: bool) -> Result<()> {
    if !c.outage.is_null() {
        return Err("Ein Ausfall ist bereits erfasst.".into());
    }
    c.outage =
        json!({"since":now().to_string(),"reason":reason,"detected":detected,"unsignedReceipts":0});
    event(db, &json!({"outage":c.outage}))
}

struct Booking<'a> {
    request: &'a str,
    sale: Option<i64>,
    kind: Kind,
    amounts: TaxSums,
    time: Timestamp,
    period: Option<String>,
}
fn issue(db: &Connection, c: &mut Config, b: Booking<'_>) -> Result<SignedReceipt> {
    let number = c.chain.receipt_count.checked_add(1).ok_or(INVALID)?;
    let device = c.device()?;
    let input = ReceiptInput {
        receipt_number: &number.to_string(),
        unix_millis: b.time.as_millisecond(),
        kind: b.kind,
        amounts: b.amounts,
    };
    let prepared = prepare_receipt(&c.identity()?, &device, &c.chain, &input).map_err(error)?;
    let outcome = if !c.outage.is_null() && b.kind != Kind::Collective {
        SignatureOutcome::DeviceFailure
    } else {
        match card::sign(prepared.signing_input(), device.certificate_serial()) {
            Ok(raw) => SignatureOutcome::Signed(raw),
            Err(msg) if b.kind.allows_outage() => {
                outage(db, c, &msg, true)?;
                SignatureOutcome::DeviceFailure
            }
            Err(msg) => return Err(msg),
        }
    };
    let r = prepared.complete(&outcome).map_err(error)?;
    if b.kind == Kind::Collective {
        event(db, &json!({"recovered":number,"outage":c.outage}))?;
        c.outage = Value::Null;
    }
    if let Some(o) = &r.next_state.outage {
        c.outage["unsignedReceipts"] = json!(o.receipt_count)
    }
    db.execute("INSERT INTO fiscal_receipts(number,request_id,sale_id,kind,period,receipt) VALUES(?,?,?,?,?,?)",
        params![number,b.request,b.sale,json!(b.kind).as_str(),b.period,serde_json::to_string(&r).map_err(error)?]).map_err(error)?;
    c.chain = r.next_state.clone();
    if b.kind == Kind::Annual {
        c.annual_pending = Some(number as i64)
    }
    Ok(r)
}

pub(super) fn book(db: &Connection, id: i64) -> Result<()> {
    let mut c = Config::load(db)?;
    c.allow_payment()?;
    if !c.active() {
        return Ok(());
    }
    let h = load_sale_header_by_id(db, id)?.ok_or(INVALID)?;
    if h.reversal_of_sale_id
        .is_some_and(|orig| orig < c.first_sale.unwrap_or(i64::MAX))
    {
        return Err("Demoverkäufe können im Produktivbetrieb nicht storniert werden.".into());
    }
    if h.is_reversal {
        check_period(db, &c)?
    }
    let kind = if h.is_reversal {
        Kind::Cancellation
    } else {
        Kind::Sale
    };
    let sums = amounts(db, id)?;
    if sums.total().map_err(error)? != h.total_cents {
        return Err(INVALID.into());
    }
    issue(
        db,
        &mut c,
        Booking {
            request: &h.request_id,
            sale: Some(id),
            kind,
            amounts: sums,
            time: h.created_at.parse::<Timestamp>().map_err(error)?,
            period: None,
        },
    )?;
    c.save(db)
}

// Geschäftsschluss am letzten Öffnungstag. Dezember ist zugleich der Jahresbeleg.
fn next_period(db: &Connection) -> Result<Option<String>> {
    let last: Option<String> = db
        .query_row("SELECT MAX(period) FROM fiscal_receipts", [], |row| {
            row.get(0)
        })
        .map_err(error)?;
    if let Some(last) = last {
        // Weitere Umsätze nach einem verfrühten Abschluss erfordern einen
        // neuen Endstand. Der ursprüngliche Nullbeleg bleibt im DEP erhalten.
        let more: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM fiscal_receipts WHERE sale_id IS NOT NULL
             AND number > (SELECT MAX(number) FROM fiscal_receipts WHERE period=?1)
             AND substr(json_extract(receipt,'$.localTime'),1,7)=?1)",
                [&last],
                |row| row.get(0),
            )
            .map_err(error)?;
        if more {
            return Ok(Some(last));
        }
        let date = format!("{last}-01").parse::<Date>().map_err(error)?;
        return Ok(Some(
            date.last_of_month().tomorrow().map_err(error)?.to_string()[..7].into(),
        ));
    }
    Ok(receipt(db, "number=1", [])?.map(|r| r.local_time[..7].into()))
}

fn special(db: &Connection, c: &mut Config, request: &Value) -> Result<Value> {
    let id = field(request, "requestId")?;
    validate_request_id(id)?;
    let kind: Kind = serde_json::from_value(request["kind"].clone()).map_err(error)?;
    if kind == Kind::Closing && (request["confirmRegisterId"] != c.id || !c.active()) {
        return Err("Zur Außerbetriebnahme die Kassen-ID bestätigen.".into());
    }
    if matches!(kind, Kind::Sale | Kind::Cancellation) {
        return Err("Ungültige Sonderbelegart.".into());
    }
    let replaces = request
        .get("replaces")
        .map(|_| field(request, "replaces"))
        .transpose()?;
    if let Some(old) = receipt(db, "request_id=?", [id])? {
        let saved = view(db, &old, &c.id, false)?;
        if old.kind != kind || saved["replaces"].as_str() != replaces {
            return Err("Buchungs-ID bereits vergeben.".into());
        }
        return Ok(saved);
    }
    c.require_open()?;
    operations::ensure_request_unused(db, id)?;
    if kind == Kind::Closing {
        if operations::open_shift_id(db)?.is_some()
            || !c.outage.is_null()
            || c.annual_pending.is_some()
        {
            return Err("Vor dem Schlussbeleg die Schicht abschließen, Ausfälle beheben und offene Jahresbelege prüfen.".into());
        }
        check_period(db, c)?;
    }
    let mut period = None;
    if kind == Kind::Start {
        require_demo(db)?;
        if operations::open_shift_id(db)?.is_some() {
            return Err("Vor dem Startbeleg bitte die Demoschicht abschließen.".into());
        }
        let first: i64 = db
            .query_row("SELECT COALESCE(MAX(id),0)+1 FROM sales", [], |r| r.get(0))
            .map_err(error)?;
        db.execute("INSERT INTO receipt_profiles VALUES(?,?,?,?) ON CONFLICT(first_sale_id) DO UPDATE SET name=excluded.name,address=excluded.address,register_id=excluded.register_id",
            params![first,field(&c.business,"name")?,field(&c.business,"address")?,c.id]).map_err(error)?;
        c.first_sale = Some(first);
    } else if !c.active() {
        return Err(LOCKED.into());
    }
    if kind == Kind::Collective && c.outage.is_null() {
        return Err("Kein offener Ausfall.".into());
    }
    if let Some(old) = replaces {
        let pending = c.annual_pending.ok_or("Kein offener Jahresbeleg.")?;
        let checks = annual_checks(db)?;
        let last = checks.last().ok_or("Keine negative Jahresprüfung.")?;
        if kind != Kind::Annual
            || !c.outage.is_null()
            || old != pending.to_string()
            || last["receiptNumber"] != old
            || last["result"] != "failed"
        {
            return Err("Ersatz erst nach negativer Prüfung und Wiederherstellung möglich.".into());
        }
        period = Some(
            db.query_row(
                "SELECT period FROM fiscal_receipts WHERE number=? AND kind='annual'",
                [pending],
                |row| row.get::<_, String>(0),
            )
            .map_err(error)?,
        );
    } else if matches!(kind, Kind::Monthly | Kind::Annual) {
        let month = next_period(db)?.ok_or(INVALID)?;
        if month.as_str() > &today()?[..7] {
            return Err("Für diesen Monat ist bereits ein Abschluss gespeichert.".into());
        }
        if (kind == Kind::Annual) != month.ends_with("-12") {
            return Err(format!("Offener Abschluss für {month}. Im Dezember bitte den Jahresbeleg wählen, sonst den Monatsbeleg."));
        }
        if kind == Kind::Annual && c.annual_pending.is_some() {
            return Err("Bitte zuerst den letzten Jahresbeleg prüfen.".into());
        }
        period = Some(month);
    }
    let sums = if kind == Kind::Training {
        TaxSums {
            reduced1_cents: 100,
            ..TaxSums::ZERO
        }
    } else {
        TaxSums::ZERO
    };
    let r = issue(
        db,
        c,
        Booking {
            request: id,
            sale: None,
            kind,
            amounts: sums,
            time: now(),
            period,
        },
    )?;
    if let Some(original) = replaces {
        event(
            db,
            &json!({"replaces":original,"replacement":r.receipt_number}),
        )?;
    }
    view(db, &r, &c.id, false)
}

fn configure(db: &Connection, c: &mut Config, input: &Value) -> Result<()> {
    require_demo(db)?;
    match field(input, "step")? {
        "business" => {
            let business = &input["business"];
            let id = field(input, "registerId")?;
            validate_visible_text(field(business, "name")?, 80, "Betriebsname")?;
            validate_visible_text(field(business, "address")?, 160, "Anschrift")?;
            if !regex::Regex::new(r"^[A-Za-z0-9][A-Za-z0-9.-]{0,39}$")
                .unwrap()
                .is_match(id)
                || !regex::Regex::new(r"(?i)^(ATU[0-9]{8}|[0-9]{2}-?[0-9]{3}/[0-9]{4})$")
                    .unwrap()
                    .is_match(field(business, "taxNumber")?)
            {
                return Err("Kassen-ID und Steuernummer prüfen.".into());
            }
            c.id = id.into();
            c.business = business.clone();
        }
        "signer" if input["signerId"] == "atrust" && !c.id.is_empty() => {
            c.signer = json!({"optionId":"atrust","state":"unchecked","certificateSerial":null});
            c.certificate.clear();
        }
        "aes" if c.signer["state"] == "ok" => {
            if c.aes.is_empty() {
                c.aes = AesKey::generate().map_err(error)?.to_base64()
            }
        }
        _ => return Err("Bitte die Einrichtungsschritte der Reihe nach durchführen.".into()),
    }
    Ok(())
}

fn inspect(db: &Connection, c: &mut Config) -> Result<Value> {
    require_demo(db)?;
    if c.signer["optionId"] != "atrust" {
        return Err("Bitte die Signaturkarte auswählen.".into());
    }
    let info = card::inspect()?;
    c.certificate = STANDARD.encode(info.certificate_der);
    c.zda = info.zda_id;
    c.signer = json!({"optionId":"atrust","state":"ok","certificateSerial":info.certificate_serial_hex,
        "issuer":info.issuer,"validUntil":Timestamp::from_second(info.not_after_unix).map_err(error)?.to_string(),
        "checkedAt":now().to_string(),"message":null});
    c.device()?;
    Ok(c.signer.clone())
}

fn record_check(db: &Connection, c: &mut Config, input: &Value) -> Result<()> {
    c.require_open()?;
    let annual = field(input, "receipt")? == "annual";
    let n = if annual {
        c.annual_pending.ok_or(INVALID)?
    } else {
        if c.active() || input["receipt"] != "start" {
            return Err("Keine Startprüfung offen.".into());
        }
        1
    };
    if field(input, "receiptNumber")? != n.to_string()
        || !matches!(input["result"].as_str(), Some("ok" | "failed"))
    {
        return Err("Prüfergebnis oder Belegnummer ungültig.".into());
    }
    let r = receipt(db, "number=?", [n])?.ok_or(INVALID)?;
    date(
        field(input, "checkedOn")?,
        field(&c.registration, "registeredOn")?.max(&r.local_time[..10]),
    )?;
    validate_visible_text(field(input, "checkedBy")?, 60, "Prüfer")?;
    validate_note(field(input, "note")?, 200, "Anmerkung")?;
    let mut record = input.clone();
    record["recordedAt"] = json!(now().to_string());
    if input["result"] == "failed" {
        validate_visible_text(field(input, "note")?, 200, "Fehlermeldung")?;
        if annual && c.outage.is_null() {
            outage(db, c, "Jahresbelegprüfung fehlgeschlagen", true)?
        }
    } else if annual {
        c.annual_pending = None;
    } else {
        let info = card::inspect()?;
        if STANDARD.encode(info.certificate_der) != c.certificate {
            return Err("Startbeleg und Signaturkarte stimmen nicht überein.".into());
        }
        verify(db)?;
    }
    if annual {
        event(db, &json!({"action":"verify","input":record}))?;
    } else {
        c.verification = record;
        event(db, &json!({"action":"verify","input":c.verification}))?;
    }
    Ok(())
}

// Vor der ersten neuen Zahlung den Vormonat abschließen. Bereits
// vorgemerkte Zahlungen bleiben selbst über Mitternacht abschließbar.
fn check_period(db: &Connection, c: &Config) -> Result<()> {
    if c.active() && c.outage.is_null() {
        let month = next_period(db)?.ok_or(INVALID)?;
        if month.as_str() < &today()?[..7] {
            return Err(format!("Vor der nächsten Buchung unter Schicht → RKSV den Abschluss für {month} erstellen."));
        }
    }
    Ok(())
}

// Das Journal übernimmt die vollständige Anfrage. Auch versehentlich über
// den allgemeinen Befehl gesendete PIN-Felder vor der Verarbeitung ablehnen.
fn contains_pin(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().any(contains_pin),
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            matches!(
                key.replace(['_', '-'], "").to_ascii_lowercase().as_str(),
                "pin" | "cardpin" | "rksvcardpin"
            ) || contains_pin(value)
        }),
        _ => false,
    }
}

impl Store {
    pub fn save_card_pin(&self, pin: zeroize::Zeroizing<String>) -> Result<CardPinStatus> {
        let conn = self.conn.lock().map_err(|_| INVALID)?;
        let config = Config::load(&conn)?;
        config.require_open()?;
        if config.id.is_empty() {
            return Err("Bitte zuerst Betriebsdaten und Kassen-ID speichern.".into());
        }
        let serial = if config.chain.is_started() || config.signer["state"] == "ok" {
            Some(field(&config.signer, "certificateSerial")?)
        } else {
            None
        };
        card::save_pin(pin, serial)
    }

    pub fn require_live_terminal(&self) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| INVALID)?;
        if !Config::load(&conn)?.active() {
            return Err("Echte Terminalzahlungen sind im Demomodus gesperrt.".into());
        }
        Ok(())
    }

    pub fn allow_payment(&self) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| INVALID)?;
        let config = Config::load(&conn)?;
        config.allow_payment()?;
        // Nur neue Zahlungen sperren. Bereits reservierte Zahlungen und ein
        // erfasster Signaturausfall behalten ihren Wiederanlaufpfad.
        if config.active() && config.outage.is_null() && !card::pin_status().configured {
            return Err("Vor dem Kassieren die Karten-PIN unter Schicht → RKSV eingeben.".into());
        }
        check_period(&conn, &config)
    }
    pub fn fiscal(&self, dir: &Path, request: Value) -> Result<Value> {
        if contains_pin(&request) {
            return Err("Karten-PIN ausschließlich über die PIN-Einrichtung eingeben.".into());
        }
        let mut conn = self.conn.lock().map_err(|_| INVALID)?;
        let db = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let mut c = Config::load(&db)?;
        let input = &request["input"];
        let action = field(&request, "action")?;
        let answer = match action {
            "status" => return c.status(&db),
            "findSpecial" => {
                let number = field(&request, "number")?
                    .parse::<i64>()
                    .map_err(|_| "Ungültige Belegnummer.")?;
                let r = receipt(&db, "number=?", [number])?.ok_or("Beleg nicht gefunden.")?;
                if r.kind.updates_turnover() {
                    let id: i64 = db
                        .query_row(
                            "SELECT sale_id FROM fiscal_receipts WHERE number=?",
                            [number],
                            |r| r.get(0),
                        )
                        .map_err(error)?;
                    let prefix = if r.kind == Kind::Cancellation {
                        "S"
                    } else {
                        "V"
                    };
                    return Err(format!(
                        "Verkauf oder Storno. Im Verlauf nach Vorgang Nr. {id} ({prefix}-{id}) suchen."
                    ));
                }
                return view(&db, &r, &c.id, false);
            }
            "reveal" if !c.active() && !c.aes.is_empty() => return Ok(json!(c.aes)),
            "configure" => {
                configure(&db, &mut c, input)?;
                Value::Null
            }
            "checkSigner" => inspect(&db, &mut c)?,
            "receipt" => special(&db, &mut c, &request)?,
            "register" if c.chain.is_started() && c.registration.is_null() => {
                let start = receipt(&db, "number=1", [])?.ok_or(INVALID)?;
                date(field(input, "registeredOn")?, &start.local_time[..10])?;
                validate_note(field(input, "reference")?, 200, "Referenz")?;
                c.registration = input.clone();
                c.registration["recordedAt"] = json!(now().to_string());
                Value::Null
            }
            "verify" => {
                record_check(&db, &mut c, input)?;
                Value::Null
            }
            "outage" if c.active() => {
                c.require_open()?;
                let reason = field(&request, "reason")?;
                validate_visible_text(reason, 120, "Ausfallgrund")?;
                outage(&db, &mut c, reason, false)?;
                Value::Null
            }
            "export" if c.chain.is_started() => export(&db, &mut c, dir)?,
            _ => return Err("Dieser RKSV-Schritt ist derzeit nicht möglich.".into()),
        };
        if !matches!(action, "receipt" | "verify") {
            event(&db, &request)?
        }
        c.save(&db)?;
        bump_generation(&db)?;
        db.commit().map_err(error)?;
        Ok(answer)
    }
}

/// Belege aus gespeicherten Beträgen und Signaturen erneut aufbauen. Damit
/// werden auch QR-Inhalt, Status, Zuordnung und fortgeschriebener Zähler geprüft.
pub(super) fn verify(db: &Connection) -> Result<Vec<DepEntry>> {
    let c = Config::load(db)?;
    let mut entries = Vec::new();
    if !c.chain.is_started() {
        return Ok(entries);
    }
    let identity = c.identity()?;
    let device = c.device()?;
    let first = c.first_sale.ok_or(INVALID)?;
    let profile = operations::receipt_business(db, i64::MAX)?;
    if profile.register_id != c.id
        || profile.name != c.business["name"]
        || profile.address != c.business["address"]
    {
        return Err(INVALID.into());
    }
    let mut state = ChainState::new();
    let mut next = first;
    let mut stmt = db
        .prepare(
            "SELECT number,request_id,sale_id,kind,receipt FROM fiscal_receipts ORDER BY number",
        )
        .map_err(error)?;
    let mut rows = stmt.query([]).map_err(error)?;
    while let Some(row) = rows.next().map_err(error)? {
        let n: u64 = row.get(0).map_err(error)?;
        let request: String = row.get(1).map_err(error)?;
        let sale: Option<i64> = row.get(2).map_err(error)?;
        let kind: String = row.get(3).map_err(error)?;
        let raw: String = row.get(4).map_err(error)?;
        let r: SignedReceipt = serde_json::from_str(&raw).map_err(error)?;
        let ms = r.next_state.last_receipt_unix_millis.ok_or(INVALID)?;
        if n != state.receipt_count + 1
            || json!(r.kind) != kind
            || sale.is_some() != r.kind.updates_turnover()
        {
            return Err(INVALID.into());
        }
        if let Some(id) = sale {
            let h = load_sale_header_by_id(db, id)?.ok_or(INVALID)?;
            if id != next
                || h.request_id != request
                || h.is_reversal != (r.kind == Kind::Cancellation)
                || h.created_at
                    .parse::<Timestamp>()
                    .map_err(error)?
                    .as_millisecond()
                    != ms
                || r.amounts != amounts(db, id)?
                || r.amounts.total().map_err(error)? != h.total_cents
            {
                return Err(INVALID.into());
            }
            next += 1;
        }
        let prepared = prepare_receipt(
            &identity,
            &device,
            &state,
            &ReceiptInput {
                receipt_number: &n.to_string(),
                unix_millis: ms,
                kind: r.kind,
                amounts: r.amounts,
            },
        )
        .map_err(error)?;
        let outcome = if r.signed {
            SignatureOutcome::Signed(
                rksv_core::ParsedReceipt::from_jws(&r.jws)
                    .map_err(error)?
                    .signature,
            )
        } else {
            SignatureOutcome::DeviceFailure
        };
        if prepared.complete(&outcome).map_err(error)? != r {
            return Err(INVALID.into());
        }
        entries.push(DepEntry {
            jws: r.jws,
            certificate: c.certificate.clone(),
            ca_certificates: vec![],
        });
        state = r.next_state;
    }
    let after: i64 = db
        .query_row("SELECT COALESCE(MAX(id),0)+1 FROM sales", [], |r| r.get(0))
        .map_err(error)?;
    if next != after || state != c.chain || (!c.active() && state.receipt_count != 1) {
        return Err(INVALID.into());
    }
    Ok(entries)
}

fn export(db: &Connection, c: &mut Config, dir: &Path) -> Result<Value> {
    use std::io::Write;
    operations::check_journal_values(db)?;
    let entries = verify(db)?;
    let content = rksv_core::export_dep_json(&entries).map_err(error)?;
    let report = rksv_core::validate_dep(
        &content,
        &DepCheckOptions {
            aes_key: Some(c.identity()?.aes_key().clone()),
            expect_start_receipt: true,
            ..Default::default()
        },
    );
    if !report.is_valid() || report.final_turnover_cents != Some(c.chain.turnover_cents) {
        return Err(format!(
            "DEP-Prüfung fehlgeschlagen. {}",
            report.issues.first().map_or(INVALID, |i| &i.message)
        ));
    }
    let folder = dir.join("Exporte");
    crate::checkout::private_directory(&folder).map_err(error)?;
    let path = folder.join(format!("DEP-{}.json", now().as_nanosecond()));
    let mut file = std::fs::File::create_new(&path).map_err(error)?;
    if let Err(e) = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all())
    {
        let _ = std::fs::remove_file(&path);
        return Err(error(e));
    }
    // Erst den Dateinamen, dann den ggf. neu angelegten Ordner verankern.
    #[cfg(unix)]
    for directory in [&folder as &Path, dir] {
        std::fs::File::open(directory)
            .and_then(|f| f.sync_all())
            .map_err(error)?;
    }
    c.last_export = Some(now().to_string());
    Ok(
        json!({"path":path.display().to_string(),"receiptCount":entries.len(),"structureValid":true,"chainValid":true,"issues":[]}),
    )
}

/// Berichtstag der Inbetriebnahme erst ab dem Startbeleg auswerten.
pub(super) fn report_start(db: &Connection) -> Result<Option<i64>> {
    Ok(receipt(db, "number=1", [])?.and_then(|r| r.next_state.last_receipt_unix_millis))
}
