use super::{Action, Config, State};
use crate::{
    checkout::{Register, Target},
    data_dir,
};
use tauri::{AppHandle, Manager};

async fn worker<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| "Terminalvorgang unterbrochen. Status prüfen.")?
}

#[tauri::command(async)]
pub fn payment_config(app: AppHandle) -> Result<Config, String> {
    app.state::<Register>().payment_config(&data_dir(&app)?)
}

#[tauri::command]
pub async fn payment_test(config: Config) -> Result<String, String> {
    worker(move || config.check()).await
}

#[tauri::command]
pub async fn payment_pair(
    app: AppHandle,
    config: Config,
    code: String,
    location: String,
) -> Result<String, String> {
    worker(move || {
        app.state::<Register>()
            .pair_terminal(&data_dir(&app)?, config, code, location)
    })
    .await
}

#[tauri::command]
pub async fn payment_configure(app: AppHandle, config: Config) -> Result<(), String> {
    worker(move || app.state::<Register>().configure(&data_dir(&app)?, config)).await
}

#[tauri::command]
pub async fn payment_terminal(
    app: AppHandle,
    request_id: String,
    action: Action,
) -> Result<State, String> {
    worker(move || {
        app.state::<Register>()
            .terminal(&data_dir(&app)?, Target::Payment(&request_id), action)
    })
    .await
}

#[tauri::command]
pub async fn payment_refund(
    app: AppHandle,
    reversal_sale_id: i64,
    action: Action,
) -> Result<State, String> {
    worker(move || {
        app.state::<Register>()
            .terminal(&data_dir(&app)?, Target::Refund(reversal_sale_id), action)
    })
    .await
}

#[tauri::command(async)]
pub fn payment_reconcile(
    app: AppHandle,
    request_id: String,
    evidence: String,
    paid: bool,
) -> Result<State, String> {
    app.state::<Register>()
        .reconcile(&data_dir(&app)?, &request_id, evidence, paid)
}
