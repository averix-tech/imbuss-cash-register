use super::*;

impl Request<'_> {
    fn stripe_post(&self, path: &str, operation: &str, fields: &[(&str, &str)]) -> Result<Value> {
        self.send(
            self.client
                .post(format!("{}{path}", self.base))
                .header(
                    "Idempotency-Key",
                    format!("imbuss-{operation}-{}", self.key),
                )
                .form(fields),
        )
    }

    fn stripe_reader(&self) -> Result<Value> {
        let c = self.config;
        let r = self.get(&format!("/terminal/readers/{}", c.terminal))?;
        check(r["id"] == c.terminal && r["livemode"] == !c.test)?;
        Ok(r)
    }

    pub(super) fn verify_account(&self) -> Result<()> {
        let c = self.config;
        check(c.merchant.starts_with("acct_"))?;
        let prefixes = if c.test {
            ["sk_test_", "rk_test_"]
        } else {
            ["sk_live_", "rk_live_"]
        };
        check(
            prefixes
                .iter()
                .any(|prefix| self.secret.starts_with(prefix)),
        )?;
        check(self.get("/account")?["id"] == c.merchant)
    }

    pub(super) fn stripe(&self) -> Result<Outcome> {
        let c = self.config;
        check(c.terminal.starts_with("tmr_"))?;
        self.verify_account()?;
        let amount = self.cents.to_string();
        let reader = format!("/terminal/readers/{}", c.terminal);
        if matches!(self.action, Action::Test | Action::Start) {
            let r = self.stripe_reader()?;
            if r["status"] != "online" {
                return Err("Stripe-Leser ist offline.".into());
            }
            if self.action == Action::Test {
                return Ok(self.outcome(Status::Succeeded, "Stripe-Leser ist online."));
            }
            if r["action"]["status"] == "in_progress" {
                return Err("Stripe-Leser ist belegt.".into());
            }
        }

        let reference = self.reference;
        let path = format!("/payment_intents/{reference}");
        let pi = if self.action == Action::Start {
            self.stripe_post(
                "/payment_intents",
                "create",
                &[
                    ("amount", &amount),
                    ("currency", "eur"),
                    ("capture_method", "automatic"),
                    ("payment_method_types[]", "card_present"),
                    ("metadata[reader]", &c.terminal),
                    ("metadata[attempt]", self.key),
                ],
            )?
        } else {
            check(valid(reference) && reference.starts_with("pi_"))?;
            self.get(&path)?
        };
        let pid = id(&pi["id"])?;
        check(
            pid.starts_with("pi_")
                && pi["livemode"] == true
                && pi["currency"] == "eur"
                && pi["amount"] == self.cents
                && pi["metadata"]["reader"] == c.terminal
                && (self.action == Action::Start || pid == reference),
        )?;
        let state = pi["status"].as_str().ok_or(INVALID)?;
        if state == "succeeded" {
            check(pi["amount_received"] == self.cents)?
        }
        if matches!(self.action, Action::Refund | Action::PollRefund) {
            check(state == "succeeded")?;
            return self.stripe_refund();
        }
        check(pi["metadata"]["attempt"] == self.key)?;
        if self.action == Action::Start {
            check(state == "requires_payment_method")?;
            let mut out = self.outcome(Status::Ready, "Zahlung angelegt.");
            out.reference = pid.into();
            return Ok(out);
        }
        match state {
            "succeeded" => return Ok(self.outcome(Status::Succeeded, "Stripe-Zahlung bestätigt.")),
            "canceled" => return Ok(self.outcome(Status::Cancelled, "Stripe-Zahlung abgebrochen.")),
            "processing" => {
                return Ok(self.outcome(Status::Pending, "Stripe verarbeitet die Zahlung."))
            }
            "requires_payment_method" | "requires_confirmation" => {}
            _ => return Err(UNCERTAIN.into()),
        }

        if self.action == Action::Process {
            check(state == "requires_payment_method")?;
            let r = self.stripe_post(
                &format!("{reader}/process_payment_intent"),
                "process",
                &[
                    ("payment_intent", pid),
                    ("process_config[skip_tipping]", "true"),
                ],
            )?;
            check(
                r["id"] == c.terminal
                    && r["livemode"] == true
                    && r["action"]["process_payment_intent"]["payment_intent"] == pid,
            )?;
        } else {
            let r = self.stripe_reader()?;
            let action = &r["action"];
            let ours = action["process_payment_intent"]["payment_intent"] == pid;
            let failed = ours && action["status"] == "failed";
            if self.action == Action::Cancel || failed {
                if ours && action["status"] == "in_progress" {
                    self.stripe_post(&format!("{reader}/cancel_action"), "stop", &[])?;
                }
                // A failed reader action leaves a reusable intent. Close it before allowing a new sale.
                let closed = self.stripe_post(&format!("{path}/cancel"), "cancel", &[])?;
                check(closed["id"] == pid && closed["status"] == "canceled")?;
                return Ok(if failed {
                    self.outcome(
                        Status::Declined,
                        "Stripe-Leser meldet Fehler. Zahlung abgebrochen.",
                    )
                } else {
                    self.outcome(Status::Cancelled, "Stripe-Zahlung abgebrochen.")
                });
            }
        }
        Ok(self.outcome(Status::Pending, "Bitte am Stripe-Leser bezahlen."))
    }

    fn stripe_refund(&self) -> Result<Outcome> {
        let pid = self.reference;
        let refund = if self.action == Action::Refund {
            self.stripe_post(
                "/refunds",
                "refund",
                &[
                    ("payment_intent", pid),
                    ("amount", &self.cents.to_string()),
                    ("metadata[attempt]", self.key),
                ],
            )?
        } else if self.refund_id.is_empty() {
            let list = self.get(&format!("/refunds?payment_intent={pid}&limit=100"))?;
            list["data"]
                .as_array()
                .and_then(|items| items.iter().find(|r| r["metadata"]["attempt"] == self.key))
                .ok_or(UNCERTAIN)?
                .clone()
        } else {
            check(valid(self.refund_id) && self.refund_id.starts_with("re_"))?;
            self.get(&format!("/refunds/{}", self.refund_id))?
        };
        let rid = id(&refund["id"])?;
        check(
            rid.starts_with("re_")
                && (self.refund_id.is_empty() || self.refund_id == rid)
                && refund["amount"] == self.cents
                && refund["currency"] == "eur"
                && refund["payment_intent"] == pid
                && refund["metadata"]["attempt"] == self.key,
        )?;
        let mut out = match refund["status"].as_str() {
            Some("succeeded") => self.outcome(Status::Refunded, "Stripe-Erstattung bestätigt."),
            Some("failed" | "canceled") => {
                self.outcome(Status::RefundFailed, "Stripe-Erstattung fehlgeschlagen.")
            }
            _ => self.outcome(Status::Refunding, "Erstattungsstatus bei Stripe prüfen."),
        };
        out.refund_id = rid.into();
        Ok(out)
    }
}
