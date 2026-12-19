#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod store;

use store::{SaleRequest, SaleResult, Store};
use tauri::{Manager, State};

#[tauri::command(async)]
fn save_demo_sale(store: State<'_, Store>, request: SaleRequest) -> Result<SaleResult, String> {
    catalog::check_lines(&request.lines)?;
    store.save_demo_sale(request).map_err(|error| {
        eprintln!("Barverkauf fehlgeschlagen: {error}");
        "Die lokale Datenbank konnte den Verkauf nicht speichern.".to_owned()
    })
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let path = app.path().app_local_data_dir()?.join("demo.sqlite3");
            let store = Store::open(&path).map_err(std::io::Error::other)?;
            app.manage(store);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![save_demo_sale])
        .run(tauri::generate_context!())
        .expect("Die Kasse konnte nicht gestartet werden");
}
