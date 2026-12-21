use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub provider: String,
    pub merchant: String,
    pub terminal: String,
    pub test: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: "manual".into(),
            merchant: String::new(),
            terminal: String::new(),
            test: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Test,
    Start,
    Process,
    Poll,
    Cancel,
    Refund,
    PollRefund,
    Status,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Manual,
    New,
    Pending,
    Ready,
    Succeeded,
    Cancelled,
    Declined,
    Unknown,
    Refunded,
    Refunding,
    RefundFailed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub provider: String,
    pub status: Status,
    pub reference: String,
    pub message: String,
    pub manual_refund: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Outcome {
    pub status: Status,
    pub reference: String,
    pub refund_id: String,
    pub message: String,
}
