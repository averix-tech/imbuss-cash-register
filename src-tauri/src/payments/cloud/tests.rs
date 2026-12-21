use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

fn fixture(
    provider: &str,
    action: Action,
    reference: &str,
    replies: Vec<(&'static str, &'static str, Value)>,
) -> Result<Outcome> {
    fixture_request(provider, action, reference, replies, |request| {
        request.execute()
    })
}

fn fixture_request<T>(
    provider: &str,
    action: Action,
    reference: &str,
    replies: Vec<(&'static str, &'static str, Value)>,
    run: impl FnOnce(Request<'_>) -> Result<T>,
) -> Result<T> {
    let s = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", s.local_addr().unwrap());
    let wake = s.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        for (route, expected, value) in replies {
            let (mut socket, _) = s.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut header = String::new();
            while !header.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut header).unwrap() > 0)
            }
            assert!(header.starts_with(&format!("{route} HTTP")), "{header}");
            let header = header.to_lowercase();
            assert!(header.contains("authorization: bearer sk_live_dummy"));
            let len = header
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap_or("0")
                .parse()
                .unwrap();
            let mut buf = vec![0; len];
            reader.read_exact(&mut buf).unwrap();
            if route.starts_with("POST /payment")
                || route.starts_with("POST /terminal/readers/")
                || route == "POST /refunds"
            {
                assert!(header.contains("idempotency-key: imbuss-"));
            }
            assert!(String::from_utf8(buf).unwrap().contains(expected));
            let (code, body) = if value.is_null() {
                (202, String::new())
            } else {
                (200, value.to_string())
            };
            write!(socket,"HTTP/1.1 {code} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let config = Config {
        provider: provider.into(),
        merchant: "acct_demo".into(),
        terminal: if provider == "stripe" {
            "tmr_x"
        } else {
            "rdr_x"
        }
        .into(),
        test: false,
    };
    let result = run(Request {
        config: &config,
        secret: "sk_live_dummy",
        action,
        key: "local",
        cents: 1050,
        reference,
        refund_id: "",
        base: &base,
        client: client().unwrap(),
    });
    // Wake a blocked accept if the adapter returned before consuming its fixtures.
    drop(std::net::TcpStream::connect(wake));
    worker.join().unwrap();
    result
}

const READER: &str = "GET /v0.1/merchants/acct_demo/readers/rdr_x";
const TX: &str = "GET /v2.1/merchants/acct_demo/transactions?client_transaction_id=client";
fn transaction(state: &str) -> Value {
    json!({"id":"tx","merchant_code":"acct_demo","client_transaction_id":"client","amount":10.5,"currency":"EUR","status":state})
}

#[test]
fn sumup_start_cancel_and_verify() {
    let out = fixture(
        "sumup",
        Action::Start,
        "",
        vec![
            (READER, "", json!({"id":"rdr_x","status":"paired"})),
            (
                "POST /v0.1/merchants/acct_demo/readers/rdr_x/checkout",
                r#""value":1050"#,
                json!({"data":{"client_transaction_id":"client"}}),
            ),
        ],
    )
    .unwrap();
    assert_eq!(out.status, Status::Pending);
    assert_eq!(out.reference, "client");
    let out = fixture(
        "sumup",
        Action::Cancel,
        "client",
        vec![
            (TX, "", transaction("PENDING")),
            (
                "POST /v0.1/merchants/acct_demo/readers/rdr_x/terminate",
                "",
                Value::Null,
            ),
        ],
    )
    .unwrap();
    assert_eq!(out.status, Status::Pending);
    assert_eq!(
        fixture(
            "sumup",
            Action::Poll,
            "client",
            vec![(TX, "", transaction("SUCCESSFUL"))]
        )
        .unwrap()
        .status,
        Status::Succeeded
    );
    for (field, val) in [
        ("currency", json!("USD")),
        ("amount", json!(10.501)),
        ("merchant_code", json!("other")),
        ("client_transaction_id", json!("other")),
    ] {
        let mut tx = transaction("SUCCESSFUL");
        tx[field] = val;
        assert!(fixture("sumup", Action::Poll, "client", vec![(TX, "", tx)]).is_err());
    }
}

#[test]
fn sumup_refund_requires_full_amount() {
    let out = fixture(
        "sumup",
        Action::Refund,
        "client",
        vec![
            (TX, "", transaction("SUCCESSFUL")),
            (
                "POST /v1.0/merchants/acct_demo/payments/tx/refunds",
                r#""amount":1050"#,
                json!({}),
            ),
        ],
    )
    .unwrap();
    assert_eq!(out.status, Status::Refunding);
    for (amount, status) in [(1.0, Status::Refunding), (10.50, Status::Refunded)] {
        let mut tx = transaction("REFUNDED");
        tx["events"] = json!([{"type":"REFUND","status":"REFUNDED","amount":amount}]);
        assert_eq!(
            fixture("sumup", Action::PollRefund, "client", vec![(TX, "", tx)])
                .unwrap()
                .status,
            status
        );
    }
}

fn account() -> (&'static str, &'static str, Value) {
    ("GET /account", "", json!({"id":"acct_demo"}))
}
fn intent(state: &str) -> Value {
    json!({"id":"pi_x","status":state,"currency":"eur","amount":1050,"amount_received":1050,"livemode":true,"metadata":{"attempt":"local","reader":"tmr_x"}})
}
const PI: &str = "GET /payment_intents/pi_x";

#[test]
fn stripe_create_process_and_verify() {
    let mut reader = json!({"id":"tmr_x","status":"online","livemode":true});
    let out = fixture(
        "stripe",
        Action::Start,
        "",
        vec![
            account(),
            ("GET /terminal/readers/tmr_x", "", reader.clone()),
            (
                "POST /payment_intents",
                "amount=1050",
                intent("requires_payment_method"),
            ),
        ],
    )
    .unwrap();
    assert_eq!(out.status, Status::Ready);
    assert_eq!(out.reference, "pi_x");
    reader["action"] = json!({"process_payment_intent":{"payment_intent":"pi_x"}});
    let out = fixture(
        "stripe",
        Action::Process,
        "pi_x",
        vec![
            account(),
            (PI, "", intent("requires_payment_method")),
            (
                "POST /terminal/readers/tmr_x/process_payment_intent",
                "payment_intent=pi_x",
                reader,
            ),
        ],
    )
    .unwrap();
    assert_eq!(out.status, Status::Pending);
    assert_eq!(
        fixture(
            "stripe",
            Action::Poll,
            "pi_x",
            vec![account(), (PI, "", intent("succeeded"))]
        )
        .unwrap()
        .status,
        Status::Succeeded
    );
    for (field, value) in [
        ("livemode", json!(false)),
        ("amount_received", json!(1049)),
        ("id", json!("pi_y")),
        ("metadata", json!({"reader":"tmr_y","attempt":"local"})),
    ] {
        let mut pi = intent("succeeded");
        pi[field] = value;
        assert!(fixture(
            "stripe",
            Action::Poll,
            "pi_x",
            vec![account(), (PI, "", pi)]
        )
        .is_err())
    }
}

#[test]
fn stripe_recovers_refund_by_attempt() {
    let refund = json!({"payment_intent":"pi_x","id":"re_x","currency":"eur","amount":1050,"metadata":{"attempt":"local"},"status":"succeeded"});
    let out = fixture(
        "stripe",
        Action::PollRefund,
        "pi_x",
        vec![
            account(),
            (PI, "", intent("succeeded")),
            (
                "GET /refunds?payment_intent=pi_x&limit=100",
                "",
                json!({"data":[refund]}),
            ),
        ],
    )
    .unwrap();
    assert_eq!(out.status, Status::Refunded);
    assert_eq!(out.refund_id, "re_x");
}

#[test]
fn pairing_validates_assigned_reader() {
    let reader = fixture_request(
        "stripe",
        Action::Test,
        "",
        vec![
            account(),
            (
                "POST /terminal/readers",
                "registration_code=abc-def-ghi&location=tml_demo",
                json!({"id":"tmr_x","location":"tml_demo","livemode":true}),
            ),
        ],
        |r| r.pair("abc-def-ghi", "tml_demo"),
    )
    .unwrap();
    assert_eq!(reader, "tmr_x");
    let reader = fixture_request(
        "sumup",
        Action::Test,
        "",
        vec![(
            "POST /v0.1/merchants/acct_demo/readers",
            r#""pairing_code":"12345678""#,
            json!({"id":"rdr_x","status":"processing"}),
        )],
        |r| r.pair("12345678", ""),
    )
    .unwrap();
    assert_eq!(reader, "rdr_x");
}

#[test]
fn stripe_cancels_only_its_own_reader_action() {
    for target in ["pi_x", "pi_other"] {
        let reader = json!({"id":"tmr_x","livemode":true,"action":{"status":"in_progress","process_payment_intent":{"payment_intent":target}}});
        let mut replies = vec![
            account(),
            (PI, "", intent("requires_payment_method")),
            ("GET /terminal/readers/tmr_x", "", reader),
        ];
        if target == "pi_x" {
            replies.push(("POST /terminal/readers/tmr_x/cancel_action", "", json!({})));
        }
        replies.push(("POST /payment_intents/pi_x/cancel", "", intent("canceled")));
        let out = fixture("stripe", Action::Cancel, "pi_x", replies).unwrap();
        assert_eq!(out.status, Status::Cancelled)
    }
}

#[test]
fn stripe_refund_waits_for_confirmation() {
    let refund = json!({"payment_intent":"pi_x","id":"re_x","currency":"eur","amount":1050,"metadata":{"attempt":"local"},"status":"pending"});
    let out = fixture(
        "stripe",
        Action::Refund,
        "pi_x",
        vec![
            account(),
            (PI, "", intent("succeeded")),
            ("POST /refunds", "payment_intent=pi_x&amount=1050", refund),
        ],
    )
    .unwrap();
    assert_eq!(out.status, Status::Refunding);
    assert_eq!(out.refund_id, "re_x");
}
