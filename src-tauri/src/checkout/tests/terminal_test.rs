use super::*;
use crate::payments::{Action, Config, Outcome, Status};

fn setup(provider: &str, split: bool) -> (Directory, Register, SaleRequest) {
    let d = Directory::new();
    let r = Register::default();
    ensure_shift(&r, &d.0);
    assert_eq!(r.payment_config(&d.0).unwrap(), Config::default());
    let mut cfg = Config {
        provider: provider.into(),
        merchant: "acct_test".into(),
        terminal: "tmr_test".into(),
        test: false,
    };
    if cfg.zvt() {
        cfg.merchant = "12345678".into();
        cfg.terminal = "192.168.10.1:20007".into();
    }
    r.store_config(&d.0, &cfg).unwrap();
    let mut request = card_request("terminal-test");
    if split {
        let cash = request.payments[0].amount_cents - 150;
        request.payments[0].amount_cents = 150;
        request.payments[0].tendered_cents = 150;
        request.payments.push(Payment {
            foreign: None,
            method: PaymentMethod::Cash,
            amount_cents: cash,
            tendered_cents: cash,
            confirmed: false,
            tip_cents: 0,
        });
    }
    r.reserve(&d.0, request.clone(), None).unwrap();
    (d, r, request)
}

fn response(status: Status) -> Result<Outcome, String> {
    Ok(Outcome {
        status,
        reference: "pi_test".into(),
        refund_id: String::new(),
        message: String::new(),
    })
}

#[test]
fn split_card_single_charge_after_restart_and_original_provider_refund() {
    let (d, r, request) = setup("stripe", true);
    let id = request.request_id.as_str();
    let t = Target::Payment(id);
    assert!(r.terminal(&d.0, t, Action::Start).is_err()); // demo cannot send live transactions
    assert!(r.confirm_card(&d.0, id).is_err());
    assert!(r.configure(&d.0, Config::default()).is_err());
    let calls = RefCell::new(Vec::new());
    let state = r
        .simulate(&d.0, t, Action::Start, |op, cents, _| {
            calls.borrow_mut().push(op);
            assert_eq!(cents, 150);
            assert!(r.terminal(&d.0, t, Action::Cancel).is_err());
            assert!(r.release(&d.0, id).is_err());
            response(if op == Action::Start {
                Status::Ready
            } else {
                Status::Pending
            })
        })
        .unwrap();
    assert_eq!(*calls.borrow(), [Action::Start, Action::Process]);
    assert_eq!(state.status, Status::Pending);
    assert!(r.save(planned(&request), None).is_err());
    drop(r);
    let r = Register::default();
    r.recover(&d.0).unwrap();
    r.simulate(&d.0, t, Action::Start, |_, _, _| panic!("second charge"))
        .unwrap();
    r.simulate(&d.0, t, Action::Poll, |_, _, _| response(Status::Succeeded))
        .unwrap();
    assert!(r.release(&d.0, id).is_err());
    let backup = d.0.join("snapshot");
    r.backup(&d.0, &backup).unwrap();
    drop(r);
    let r = Register::default();
    assert!(r.recover(&d.0).unwrap().unwrap().card_confirmed);
    let sale = r.save(planned(&request), None).unwrap();
    assert_eq!(
        r.get_receipt(&d.0, sale.sale_id)
            .unwrap()
            .terminal
            .unwrap()
            .reference,
        "pi_test"
    );
    r.configure(&d.0, Config::default()).unwrap();
    let reversal = r
        .reverse_sale(
            &d.0,
            ReverseSaleRequest {
                employee_id: None,
                request_id: "reverse-terminal".into(),
                sale_id: sale.sale_id,
                reason: "Test".into(),
            },
        )
        .unwrap();
    assert!(r.refund(&d.0, reversal.sale_id).is_err());
    let target = Target::Refund(reversal.sale_id);
    r.simulate(&d.0, target, Action::Refund, |_, cents, config| {
        assert_eq!(cents, 150);
        assert_eq!(config.provider, "stripe");
        Err("Timeout".into())
    })
    .unwrap();
    drop(r);
    let r = Register::default();
    r.recover(&d.0).unwrap();
    let no_retry = |_, _, _: &Config| panic!("duplicate refund");
    assert_eq!(
        r.simulate(&d.0, target, Action::Refund, no_retry)
            .unwrap()
            .status,
        Status::Refunding
    );
    r.simulate(&d.0, target, Action::PollRefund, |_, _, _| {
        response(Status::Refunded)
    })
    .unwrap();
    r.simulate(&d.0, target, Action::Refund, no_retry).unwrap();
    let original = r.get_receipt(&d.0, sale.sale_id).unwrap();
    assert!(original.reversal.unwrap().card_refund_confirmed);
    let report = r
        .daily_report(&d.0, "2020-01-01T00:00:00Z", "2099-01-01T00:00:00Z")
        .unwrap();
    assert_eq!(report.card_refunds_confirmed_cents, 150);
    assert_eq!(report.receipts.len(), 2);
    assert!(report
        .receipts
        .iter()
        .all(|row| row.terminal.as_ref().unwrap().provider == "stripe"));
}

#[test]
fn lost_zvt_result_requires_evidence_and_cannot_restart() {
    let (d, r, req) = setup("hobex", false);
    let id = &req.request_id;
    let target = Target::Payment(id);
    let status = r
        .simulate(&d.0, target, Action::Start, |_, _, _| Err("Timeout".into()))
        .unwrap();
    assert_eq!(status.status, Status::Unknown);
    assert!(r.release(&d.0, id).is_err());
    assert!(r.reconcile(&d.0, id, "".into(), true).is_err());
    r.simulate(&d.0, target, Action::Start, |_, _, _| {
        panic!("duplicate charge")
    })
    .unwrap();
    assert!(
        r.reconcile(&d.0, id, "Beleg 0012".into(), true)
            .unwrap()
            .manual_refund
    );
    assert!(r.reconcile(&d.0, id, "Beleg 0012".into(), false).is_err());
    r.save(planned(&req), None).unwrap();
}

#[test]
fn approval_racing_cancel_wins_and_decline_allows_release() {
    for status in [Status::Succeeded, Status::Declined, Status::Cancelled] {
        let (d, r, req) = setup("sumup", false);
        let id = &req.request_id;
        let target = Target::Payment(id);
        r.simulate(&d.0, target, Action::Start, |_, _, _| {
            response(Status::Pending)
        })
        .unwrap();
        r.simulate(&d.0, target, Action::Cancel, |_, _, _| response(status))
            .unwrap();
        assert_eq!(r.release(&d.0, id).is_ok(), status != Status::Succeeded);
        assert_eq!(
            r.save(planned(&req), None).is_ok(),
            status == Status::Succeeded
        );
    }
}

#[test]
fn explicit_manual_with_integrated_provider_survives_restart_and_refunds_manually() {
    let (d, r, old) = setup("stripe", false);
    assert!(r
        .reserve_payment(&d.0, old.clone(), None, Some(CardMode::Manual))
        .is_err());
    r.release(&d.0, &old.request_id).unwrap();
    let req = card_request("manual-card");
    r.reserve_payment(&d.0, req.clone(), None, Some(CardMode::Manual))
        .unwrap();
    drop(r);
    let r = Register::default();
    assert!(r.recover(&d.0).unwrap().unwrap().reserved);
    assert!(r
        .reserve_payment(&d.0, req.clone(), None, Some(CardMode::Terminal))
        .is_err());
    let state = r
        .terminal(&d.0, Target::Payment(&req.request_id), Action::Status)
        .unwrap();
    assert_eq!(state.status, Status::Manual);
    r.confirm_card(&d.0, &req.request_id).unwrap();
    let sale = r.save(planned(&req), None).unwrap();
    assert!(r
        .get_receipt(&d.0, sale.sale_id)
        .unwrap()
        .terminal
        .is_none());
    let reversal = r
        .reverse_sale(
            &d.0,
            ReverseSaleRequest {
                employee_id: None,
                request_id: "reverse-manual".into(),
                sale_id: sale.sale_id,
                reason: "Retour".into(),
            },
        )
        .unwrap();
    r.refund(&d.0, reversal.sale_id).unwrap();
}

/// Ausschließlich für trading-day.sh. Der Zielordner muss neu sein.
/// Der Testleser wird niemals in den Release-Build eingebunden.
#[test]
#[ignore = "Erzeugt einen isolierten Datenbestand für den Desktop-Test"]
fn prepare_trading_day_fixture() {
    let dir = PathBuf::from(std::env::var_os("IMBUSS_TRADING_FIXTURE").unwrap());
    std::fs::create_dir(&dir).unwrap();
    let register = Register::default();
    register.recover(&dir).unwrap();
    register
        .store_config(
            &dir,
            &Config {
                provider: "stripe".into(),
                merchant: "acct_test".into(),
                terminal: "tmr_test".into(),
                test: false,
            },
        )
        .unwrap();
    for (name, role) in [("Anton", "leitung"), ("Berta", "mitarbeiter")] {
        let request = serde_json::from_value(
            serde_json::json!({"id":name,"name":name,"requestId":name,"role":role,"active":true}),
        )
        .unwrap();
        register.save_employee(&dir, request).unwrap();
        register.verify_employee_pin(&dir, name, "").unwrap();
    }
    let operator = Some("Berta".to_string());
    register
        .open_shift(
            &dir,
            OpenShiftRequest {
                opening_cents: 10000,
                employee_id: operator.clone(),
                request_id: "open".into(),
                cash_counts: Default::default(),
            },
        )
        .unwrap();
    let mut request = card_request("reader");
    request.employee_id = operator;
    register
        .reserve_payment(&dir, request, None, Some(CardMode::Terminal))
        .unwrap();
    let result = register
        .simulate(
            &dir,
            Target::Payment("reader"),
            Action::Start,
            |op, cents, _| {
                assert_eq!(cents, 490);
                response(if op == Action::Start {
                    Status::Ready
                } else {
                    Status::Succeeded
                })
            },
        )
        .unwrap();
    assert_eq!(result.status, Status::Succeeded);
}
