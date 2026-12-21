use super::*;

fn matches_cents(amount: &Value, cents: i64) -> bool {
    // Reject fractional cents. Compare canonical decimal representations without rounding.
    let Some(n) = amount.as_number() else {
        return false;
    };
    let text = n.to_string();
    let (major, minor) = text.split_once('.').unwrap_or((&text, ""));
    minor.len() <= 2
        && major == (cents / 100).to_string()
        && format!("{minor:0<2}") == format!("{:02}", cents % 100)
}

fn client_id(s: &str) -> bool {
    valid(s)
        || (s.starts_with("urn:sumup:")
            && s.len() <= 200
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b';')))
}

impl Request<'_> {
    pub(super) fn sumup(&self) -> Result<Outcome> {
        let c = self.config;
        check(c.terminal.starts_with("rdr_"))?;
        let reader = format!("/v0.1/merchants/{}/readers/{}", c.merchant, c.terminal);
        if matches!(self.action, Action::Test | Action::Start) {
            let r = self.get(&reader)?;
            check(r["id"] == c.terminal && r["status"] == "paired")?;
            if self.action == Action::Test {
                return Ok(self.outcome(Status::Succeeded, "SumUp-Leser ist gekoppelt."));
            }
            let body = json!({"total_amount":{"currency":"EUR","value":self.cents},"description":self.key});
            let created = self.send(
                self.client
                    .post(format!("{}{reader}/checkout", self.base))
                    .json(&body),
            )?;
            let mut out = self.outcome(Status::Pending, "Bitte am SumUp-Leser bezahlen.");
            out.reference = created["data"]["client_transaction_id"]
                .as_str()
                .filter(|s| client_id(s))
                .ok_or(INVALID)?
                .into();
            return Ok(out);
        }
        let reference = self.reference;
        check(client_id(reference))?;
        let tx = self.send(
            self.client
                .get(format!(
                    "{}/v2.1/merchants/{}/transactions",
                    self.base, c.merchant
                ))
                .query(&[("client_transaction_id", reference)]),
        )?;
        check(
            tx["merchant_code"] == c.merchant
                && tx["client_transaction_id"] == reference
                && tx["currency"] == "EUR"
                && matches_cents(&tx["amount"], self.cents),
        )?;
        let tid = id(&tx["id"])?;
        let events = tx["events"]
            .as_array()
            .into_iter()
            .chain(tx["transaction_events"].as_array())
            .flatten();
        let mut refunds = events.filter(|e| e["type"] == "REFUND" && e["status"] != "FAILED");
        if matches!(self.action, Action::Refund | Action::PollRefund) {
            check(self.refund_id.is_empty() || self.refund_id == tid)?;
            let mut out = self.outcome(Status::Refunding, "Erstattungsstatus bei SumUp prüfen.");
            out.refund_id = tid.into();
            if tx["status"] == "REFUNDED"
                && refunds.clone().any(|e| {
                    matches!(e["status"].as_str(), Some("REFUNDED" | "SUCCESSFUL"))
                        && matches_cents(&e["amount"], self.cents)
                })
            {
                out.status = Status::Refunded;
                out.message = "SumUp hat die vollständige Erstattung bestätigt.".into();
            } else if self.action == Action::Refund {
                check(tx["status"] == "SUCCESSFUL" && refunds.next().is_none())?;
                self.send(
                    self.client
                        .post(format!(
                            "{}/v1.0/merchants/{}/payments/{tid}/refunds",
                            self.base, c.merchant
                        ))
                        .json(&json!({"amount":self.cents})),
                )?;
            }
            return Ok(out);
        }
        check(matches!(self.action, Action::Poll | Action::Cancel))?;
        Ok(match tx["status"].as_str() {
            Some("SUCCESSFUL") if refunds.next().is_none() => {
                self.outcome(Status::Succeeded, "SumUp-Zahlung bestätigt.")
            }
            Some("CANCELLED") => self.outcome(Status::Cancelled, "SumUp-Zahlung abgebrochen."),
            Some("FAILED") => self.outcome(Status::Declined, "SumUp-Zahlung fehlgeschlagen."),
            Some("PENDING") if self.action == Action::Cancel => {
                self.send(self.client.post(format!("{}{reader}/terminate", self.base)))?;
                self.outcome(Status::Pending, "Abbruch angefragt. Status erneut prüfen.")
            }
            Some("PENDING") => self.outcome(Status::Pending, "SumUp-Zahlung läuft."),
            _ => return Err(UNCERTAIN.into()),
        })
    }
}
