#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod checkout;
mod store;

use checkout::{Checkout, Register, UNAVAILABLE};
use store::{SaleRequest, SaleResult};
use tauri::{Manager, State};

#[tauri::command(async)]
fn recover_checkout(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<Option<Checkout>, String> {
    let path = app.path().app_local_data_dir().map_err(|_| UNAVAILABLE)?;
    register.recover(&path)
}

#[tauri::command(async)]
fn save_demo_sale(
    register: State<'_, Register>,
    request: SaleRequest,
    previous_id: Option<String>,
) -> Result<SaleResult, String> {
    register.save(request, previous_id)
}

// Bei sehr wenig Speicher kann bereits der WebView selbst nicht starten.
// GTK läuft zu diesem Zeitpunkt schon und braucht dafür keine Web-Daten.
#[cfg(target_os = "linux")]
fn storage_ready(app: &tauri::App) -> bool {
    use gtk::{prelude::*, Dialog, DialogFlags, Label, ResponseType};
    loop {
        let check = app
            .path()
            .app_local_data_dir()
            .map_err(|_| UNAVAILABLE.to_owned())
            .and_then(|dir| app.state::<Register>().recover(&dir));
        let Err(message) = check else { return true };
        // Reiner Text: Das Laden von Theme-Symbolen kann temporäre Dateien erfordern.
        let dialog = Dialog::with_buttons(
            Some("Imbuss-bude – Speicherfehler"),
            None::<&gtk::Window>,
            DialogFlags::MODAL,
            &[
                ("Beenden", ResponseType::Cancel),
                ("Erneut prüfen", ResponseType::Accept),
            ],
        );
        let label = Label::new(Some(&format!("Die Kasse ist nicht bereit.\n\n{message}")));
        label.set_line_wrap(true);
        label.set_max_width_chars(56);
        dialog.content_area().set_border_width(20);
        dialog.content_area().add(&label);
        dialog.show_all();
        dialog.set_default_response(ResponseType::Accept);
        if let Some(retry) = dialog.widget_for_response(ResponseType::Accept) {
            retry.grab_focus();
        }
        let retry = dialog.run() == ResponseType::Accept;
        dialog.close();
        if !retry {
            return false;
        }
    }
}

fn main() {
    // SAFETY: Vor Start der Threads ausschließlich die Systemaktion SIG_IGN setzen.
    // Dadurch wird das Dateigrößenlimit als Schreibfehler an SQLite gemeldet.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
    }
    tauri::Builder::default()
        .manage(Register::default())
        .setup(|app| {
            #[cfg(target_os = "linux")]
            if !storage_ready(app) {
                app.handle().exit(1);
                return Ok(());
            }
            let window =
                tauri::WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?;
            #[cfg(target_os = "windows")]
            let window = window.data_directory(app.path().app_cache_dir()?.join("webview"));
            window.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![recover_checkout, save_demo_sale])
        .run(tauri::generate_context!())
        .expect("Die Kasse konnte nicht gestartet werden");
}
