//! Provider I/O is outside RegisterState's mutex and all SQLite transactions.
//! A separate try-lock serializes remote calls. A crash loses the lock but
//! leaves an Unknown/Refunding row, so subsequent calls can only inquire.
use super::*;
use crate::payments::{Action, Config, Outcome, State, Status};
use serde::Deserialize;

const BUSY: &str = "Terminalvorgang läuft. Bitte kurz warten.";
const INVALID: &str = "Terminalvorgang passt nicht zur Buchung. Bitte Zahlungsstatus prüfen.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Attempt {
    config: Config,
    cents: i64,
    key: String,
    refund_key: String,
    refund_id: String,
    state: State,
    evidence: Option<String>,
}

fn encode(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|_| INVALID.into())
}

fn config(db: &Connection) -> Result<Config, String> {
    let value: Option<String> = db
        .query_row(
            "SELECT settings FROM main.terminal_config WHERE slot=1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_error)?;
    let config: Config = match value {
        Some(json) => serde_json::from_str(&json).map_err(|_| INVALID)?,
        None => Config::default(),
    };
    config.validate()?;
    if config.test {
        return Err(INVALID.into());
    }
    Ok(config)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardMode {
    Manual,
    Terminal,
}

pub(super) fn matches_mode(
    db: &Connection,
    id: &str,
    mode: Option<CardMode>,
) -> Result<bool, String> {
    let Some(mode) = mode else { return Ok(true) };
    Ok((mode == CardMode::Terminal) == attempt(db, id)?.is_some())
}

pub(super) fn reserve(
    tx: &Connection,
    request: &SaleRequest,
    mode: Option<CardMode>,
) -> Result<(), String> {
    let Some(card) = request
        .payments
        .iter()
        .find(|p| p.method == PaymentMethod::Card)
    else {
        return Ok(());
    };
    let config = config(tx)?;
    if mode == Some(CardMode::Manual) {
        tx.execute(
            "INSERT INTO main.manual_card_choices(request_id) VALUES(?)",
            [&request.request_id],
        )
        .map_err(sql_error)?;
        return Ok(());
    }
    if config.provider == "manual" {
        return if mode == Some(CardMode::Terminal) {
            Err(INVALID.into())
        } else {
            Ok(())
        };
    }
    let attempt = Attempt {
        state: State {
            provider: config.provider.clone(),
            status: Status::New,
            reference: String::new(),
            message: String::new(),
            manual_refund: config.zvt(),
        },
        config,
        cents: card.amount_cents,
        key: uuid::Uuid::new_v4().to_string(),
        refund_key: uuid::Uuid::new_v4().to_string(),
        refund_id: String::new(),
        evidence: None,
    };
    tx.execute(
        "INSERT INTO main.terminal_attempt(request_id,attempt) VALUES(?1,?2)",
        rusqlite::params![request.request_id, encode(&attempt)?],
    )
    .map_err(sql_error)?;
    Ok(())
}

fn attempt(db: &Connection, id: &str) -> Result<Option<Attempt>, String> {
    let row: Option<String> = db
        .query_row(
            "SELECT attempt FROM main.terminal_attempt WHERE request_id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_error)?;
    row.map(|json| serde_json::from_str(&json).map_err(|_| INVALID.into()))
        .transpose()
}

impl Session {
    fn terminal_write(
        &self,
        write: impl FnOnce(&Connection) -> Result<(), String>,
    ) -> Result<(), String> {
        let tx = self.journal.unchecked_transaction().map_err(sql_error)?;
        write(&tx)?;
        Self::rotate(&tx)?;
        tx.commit().map_err(sql_error)?;
        self.settle_generation()
    }

    // A missing attempt for an integrated reservation must never silently
    // downgrade to manual confirmation after a restart.
    pub(super) fn check_reservation(
        &self,
        request: &SaleRequest,
        confirmed: bool,
    ) -> Result<(), String> {
        if !has_card(request) {
            return Ok(());
        }
        let settings = config(&self.journal)?;
        let manual: bool = self
            .journal
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM main.manual_card_choices WHERE request_id=?)",
                [&request.request_id],
                |row| row.get(0),
            )
            .map_err(sql_error)?;
        match attempt(&self.journal, &request.request_id)? {
            Some(_) if manual => Err(INVALID.into()),
            None if manual || settings.provider == "manual" => Ok(()),
            Some(a)
                if a.config == settings
                    && a.state.provider == settings.provider
                    && confirmed == (a.state.status == Status::Succeeded)
                    && request
                        .payments
                        .iter()
                        .any(|p| p.method == PaymentMethod::Card && p.amount_cents == a.cents) =>
            {
                Ok(())
            }
            _ => Err(INVALID.into()),
        }
    }

    pub(super) fn guard_terminal(&self, id: &str, release: bool) -> Result<(), String> {
        if let Some(a) = attempt(&self.journal, id)? {
            if !release
                || !matches!(
                    a.state.status,
                    Status::New | Status::Declined | Status::Cancelled
                )
            {
                return Err(
                    "Diese Kartenzahlung am angebundenen Terminal abschließen oder abgleichen."
                        .into(),
                );
            }
        }
        Ok(())
    }

    fn sale_request(&self, sale: i64) -> Result<String, String> {
        self.journal
            .query_row(
                "SELECT request_id FROM ledger.sales WHERE id=?1",
                [sale],
                |r| r.get(0),
            )
            .map_err(sql_error)
    }

    pub(super) fn sale_terminal(&self, id: i64) -> Result<Option<State>, String> {
        Ok(attempt(&self.journal, &self.sale_request(id)?)?.map(|a| a.state))
    }

    pub(super) fn decorate(&self, mut sale: SaleRecord) -> Result<SaleRecord, String> {
        if sale
            .payments
            .iter()
            .any(|p| p.method == PaymentMethod::Card)
        {
            sale.terminal = self.sale_terminal(sale.reversal_of_sale_id.unwrap_or(sale.sale_id))?;
            if let Some(state) = &mut sale.terminal {
                if state.manual_refund
                    && (sale
                        .reversal
                        .as_ref()
                        .is_some_and(|r| r.card_refund_confirmed)
                        || sale.is_reversal
                            && sale
                                .payments
                                .iter()
                                .any(|p| p.method == PaymentMethod::Card && p.confirmed))
                {
                    state.status = Status::Refunded;
                    state.message = "Erstattung am Terminal bestätigt.".into();
                }
            }
        }
        Ok(sale)
    }
    pub(super) fn page(&self, mut page: SalesPage) -> Result<SalesPage, String> {
        page.sales = page
            .sales
            .into_iter()
            .map(|s| self.decorate(s))
            .collect::<Result<_, _>>()?;
        Ok(page)
    }
    fn refund_target(&self, reversal: i64) -> Result<(String, i64, bool), String> {
        let sale = self.store.get_receipt(reversal)?;
        let original = sale.reversal_of_sale_id.ok_or(INVALID)?;
        let card = sale
            .payments
            .iter()
            .find(|p| p.method == PaymentMethod::Card && p.amount_cents < 0)
            .ok_or(INVALID)?;
        Ok((
            self.sale_request(original)?,
            -card.amount_cents,
            card.confirmed,
        ))
    }
    pub(super) fn allow_manual_refund(&self, reversal: i64) -> Result<(), String> {
        let (id, _, _) = self.refund_target(reversal)?;
        if attempt(&self.journal, &id)?.is_some_and(|a| !a.state.manual_refund) {
            return Err("Bitte über den ursprünglichen Anbieter erstatten.".into());
        }
        Ok(())
    }
    fn lookup(&self, target: Target) -> Result<(String, Option<Attempt>), String> {
        let (id, cents) = match target {
            Target::Payment(id) => {
                let c = self.current()?.ok_or(INVALID)?;
                if !c.reserved || c.request.request_id != id {
                    return Err(INVALID.into());
                }
                let card = c
                    .request
                    .payments
                    .iter()
                    .find(|p| p.method == PaymentMethod::Card)
                    .ok_or(INVALID)?;
                (id.to_owned(), card.amount_cents)
            }
            Target::Refund(sale) => {
                let (id, cents, _) = self.refund_target(sale)?;
                (id, cents)
            }
        };
        let row = attempt(&self.journal, &id)?;
        if let Some(a) = &row {
            if a.cents != cents
                || cents <= 0
                || a.config.test
                || a.config.provider != a.state.provider
            {
                return Err(INVALID.into());
            }
        }
        Ok((id, row))
    }
    fn update(&self, target: Target, old: &Attempt, next: &Attempt) -> Result<(), String> {
        let (id, row) = self.lookup(target)?;
        if row.as_ref() != Some(old) {
            return Err(INVALID.into());
        }
        if old != next {
            self.terminal_write(|tx| {
                let updated = tx.execute(
                    "UPDATE main.terminal_attempt SET attempt=?1,updated_at=CURRENT_TIMESTAMP WHERE request_id=?2",
                    rusqlite::params![encode(next)?,id],
                ).map_err(sql_error)?;
                if updated != 1 {return Err(INVALID.into())}
                if matches!(target,Target::Payment(_)) && next.state.status==Status::Succeeded {
                    let confirmed=tx.execute("UPDATE main.reservation SET card_confirmed=1 WHERE slot=1",[]).map_err(sql_error)?;
                    if confirmed!=1 {return Err(INVALID.into())}
                }
                Ok(())
            })?;
        }
        if let Target::Refund(reversal) = target {
            if next.state.status == Status::Refunded && !self.refund_target(reversal)?.2 {
                self.ledger_change(|store| {
                    store.confirm_card_refund(reversal).map_err(financial_error)
                })?;
            }
        }
        Ok(())
    }
}

#[derive(Copy, Clone)]
pub enum Target<'a> {
    Payment(&'a str),
    Refund(i64),
}
impl Target<'_> {
    fn access(self) -> Access {
        match self {
            Self::Payment(_) => Access::Write,
            Self::Refund(_) => Access::Settled,
        }
    }
}

impl Register {
    pub fn payment_config(&self, dir: &Path) -> Result<Config, String> {
        self.with_session(dir, Access::Read, |s| config(&s.journal))
    }
    pub fn pair_terminal(
        &self,
        dir: &Path,
        config: Config,
        code: String,
        location: String,
    ) -> Result<String, String> {
        let _guard = self.1.try_lock().map_err(|_| BUSY)?;
        self.with_session(dir, Access::Settled, |s| self.manager(s))?;
        config.pair(code, location)
    }
    pub fn configure(&self, dir: &Path, settings: Config) -> Result<(), String> {
        let _guard = self.1.try_lock().map_err(|_| BUSY)?;
        if settings.test {
            return Err("Testmodus nur für den Verbindungstest.".into());
        }
        self.with_session(dir, Access::Settled, |s| self.manager(s))?;
        settings.check()?;
        self.store_config(dir, &settings)
    }
    pub(super) fn store_config(&self, dir: &Path, settings: &Config) -> Result<(), String> {
        self.with_session(dir, Access::Settled, |s| {
            self.manager(s)?;
            s.terminal_write(|tx| {
                tx.execute(
                    "INSERT OR REPLACE INTO main.terminal_config(slot,settings) VALUES(1,?1)",
                    [encode(settings)?],
                )
                .map_err(sql_error)?;
                Ok(())
            })
        })
    }
    pub fn terminal(&self, dir: &Path, target: Target, action: Action) -> Result<State, String> {
        let _guard = self.1.try_lock().map_err(|_| BUSY)?;
        if action == Action::Start {
            self.with_session(dir, Access::Write, |s| s.store.require_live_terminal())?;
        }
        self.execute_terminal(dir, target, action, |a| {
            let secret = a.config.credential()?;
            Ok(move |action: Action, a: &Attempt| {
                let key = if matches!(action, Action::Refund | Action::PollRefund) {
                    &a.refund_key
                } else {
                    &a.key
                };
                a.config.run(
                    &secret,
                    action,
                    key,
                    a.cents,
                    &a.state.reference,
                    &a.refund_id,
                )
            })
        })
    }

    fn execute_terminal<F>(
        &self,
        dir: &Path,
        target: Target,
        action: Action,
        connect: impl FnOnce(&Attempt) -> Result<F, String>,
    ) -> Result<State, String>
    where
        F: Fn(Action, &Attempt) -> Result<Outcome, String>,
    {
        use Status::*;
        let refund = matches!(target, Target::Refund(_));
        let (_, row) = self.with_session(dir, Access::Read, |s| s.lookup(target))?;
        let Some(mut a) = row else {
            return Ok(State {
                provider: "manual".into(),
                status: Manual,
                reference: String::new(),
                message: String::new(),
                manual_refund: true,
            });
        };
        let write = |old: &Attempt, next: &Attempt| {
            self.with_session(dir, target.access(), |s| s.update(target, old, next))
        };
        if refund && a.state.status == Refunded {
            // Recover if power failed after the provider result but before ledger confirmation.
            write(&a, &a)?;
            return Ok(a.state);
        }
        match (target, action, a.state.status) {
            (_, Action::Status, _) => return Ok(a.state),
            (Target::Payment(_), Action::Start, New) => {}
            (Target::Payment(_), Action::Poll | Action::Cancel, Pending | Unknown)
                if !a.config.zvt() => {}
            (Target::Refund(_), Action::Refund, Succeeded) if !a.state.manual_refund => {}
            (Target::Refund(_), Action::PollRefund, Refunding) if !a.state.manual_refund => {}
            _ => return Ok(a.state),
        }
        // Also check write permissions before cancellations and polls in a
        // restored or trial session, even when no preflight write is needed.
        self.with_session(dir, target.access(), |_| Ok(()))?;
        let call = connect(&a)?;
        if matches!(action, Action::Start | Action::Refund) {
            let old = a.clone();
            a.state.status = if refund { Refunding } else { Unknown };
            a.state.message = "Vorgang unterbrochen? Status prüfen, nicht erneut kassieren.".into();
            write(&old, &a)?;
        }
        let mut op = action;
        loop {
            let old = a.clone();
            let result = call(op, &a);
            let mut process = false;
            match result {
                Err(message) => {
                    a.state.status = if refund { Refunding } else { Unknown };
                    a.state.message = message;
                }
                Ok(out) => {
                    if matches!(out.status, Manual | New)
                        || (out.status == Ready
                            && (op != Action::Start || a.config.provider != "stripe"))
                        || (!a.state.reference.is_empty() && out.reference != a.state.reference)
                        || (matches!(out.status, Ready | Succeeded | Pending)
                            && out.reference.is_empty())
                        || refund != matches!(out.status, Refunded | Refunding | RefundFailed)
                    {
                        return Err(INVALID.into());
                    }
                    process =
                        out.status == Ready && op == Action::Start && a.config.provider == "stripe";
                    a.state.status = if process { Pending } else { out.status };
                    a.state.reference = out.reference;
                    a.state.message = out.message;
                    a.refund_id = out.refund_id;
                }
            }
            write(&old, &a)?;
            if !process {
                return Ok(a.state);
            }
            op = Action::Process;
        }
    }

    pub fn reconcile(
        &self,
        dir: &Path,
        id: &str,
        evidence: String,
        paid: bool,
    ) -> Result<State, String> {
        let _guard = self.1.try_lock().map_err(|_| BUSY)?;
        let evidence = evidence.trim();
        if !(6..=100).contains(&evidence.len()) || evidence.chars().any(char::is_control) {
            return Err("Bitte Beleg- oder Prüfvermerk angeben (6–100 Zeichen).".into());
        }
        self.with_session(dir, Access::Write, |s| {
            let target = Target::Payment(id);
            let (_, row) = s.lookup(target)?;
            let old = row.ok_or(INVALID)?;
            if old.state.status != Status::Unknown || !old.state.reference.is_empty() {
                return Err(INVALID.into());
            }
            let mut next = old.clone();
            next.state.status = if paid {
                Status::Succeeded
            } else {
                Status::Cancelled
            };
            next.evidence = Some(evidence.into());
            next.state.manual_refund = true;
            next.state.message = "Manuell mit Terminaljournal abgeglichen.".into();
            s.update(target, &old, &next)?;
            Ok(next.state)
        })
    }
}

#[cfg(test)]
impl Register {
    pub(super) fn simulate(
        &self,
        dir: &Path,
        target: Target,
        action: Action,
        call: impl Fn(Action, i64, &Config) -> Result<Outcome, String>,
    ) -> Result<State, String> {
        let _guard = self.1.try_lock().map_err(|_| BUSY)?;
        self.execute_terminal(dir, target, action, |_| {
            Ok(|op, a: &Attempt| call(op, a.cents, &a.config))
        })
    }
}
