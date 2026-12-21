#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod catalog;
mod checkout;
mod csv_export;
mod devices;
mod payments;
mod recovery;
mod store;

use catalog::Catalog;
use checkout::{Checkout, Register, UNAVAILABLE};
use store::{ParkedOrder, ReverseSaleRequest, SaleRequest, SaleResult, SalesPage};
use tauri::{Manager, State};

fn data_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| UNAVAILABLE.to_string())
        .and_then(recovery::active_dir)
}

#[tauri::command(async)]
fn recover_checkout(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<Option<Checkout>, String> {
    let path = data_dir(&app)?;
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

#[tauri::command(async)]
fn park_order(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    order: ParkedOrder,
) -> Result<ParkedOrder, String> {
    register.park_order(&data_dir(&app)?, order)
}

#[tauri::command(async)]
fn maintain_backup(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<backup::Status, String> {
    backup::maintain(&register, &data_dir(&app)?)
}

#[tauri::command(async)]
fn get_catalog(app: tauri::AppHandle, register: State<'_, Register>) -> Result<Catalog, String> {
    register.get_catalog(&data_dir(&app)?)
}

#[tauri::command(async)]
fn save_catalog(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    catalog: Catalog,
    request_id: String,
) -> Result<Catalog, String> {
    register.save_catalog_once(&data_dir(&app)?, &request_id, catalog)
}

#[tauri::command(async)]
fn list_parked_orders(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<Vec<ParkedOrder>, String> {
    register.list_parked_orders(&data_dir(&app)?)
}

#[tauri::command(async)]
fn get_parked_order(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    id: String,
) -> Result<Option<ParkedOrder>, String> {
    register.get_parked_order(&data_dir(&app)?, &id)
}

#[tauri::command(async)]
fn list_sales(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    before_id: Option<i64>,
) -> Result<SalesPage, String> {
    register.list_sales(&data_dir(&app)?, before_id)
}

#[tauri::command(async)]
fn reserve_payment(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request: SaleRequest,
    previous_id: Option<String>,
    card_mode: Option<checkout::CardMode>,
) -> Result<String, String> {
    register.reserve_payment(&data_dir(&app)?, request, previous_id, card_mode)
}

#[tauri::command(async)]
fn confirm_card(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request_id: String,
) -> Result<(), String> {
    register.confirm_card(&data_dir(&app)?, &request_id)
}

#[tauri::command(async)]
fn release_payment(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request_id: String,
) -> Result<Option<String>, String> {
    register.release(&data_dir(&app)?, &request_id)
}

#[tauri::command(async)]
fn discard_parked_order(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    id: String,
) -> Result<(), String> {
    register.discard(&data_dir(&app)?, &id)
}

#[tauri::command(async)]
fn confirm_card_refund(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    reversal_sale_id: i64,
) -> Result<(), String> {
    register.refund(&data_dir(&app)?, reversal_sale_id)
}

#[tauri::command(async)]
fn reverse_sale(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request_id: String,
    sale_id: i64,
    reason: String,
    employee_id: Option<String>,
) -> Result<SaleResult, String> {
    register.reverse_sale(
        &data_dir(&app)?,
        ReverseSaleRequest {
            employee_id,
            request_id,
            sale_id,
            reason,
        },
    )
}

#[tauri::command(async)]
fn get_shift(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<Option<store::Shift>, String> {
    register.get_shift(&data_dir(&app)?)
}

#[tauri::command(async)]
fn list_shifts(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    before_id: Option<i64>,
) -> Result<store::ShiftsPage, String> {
    register.list_shifts(&data_dir(&app)?, before_id)
}

#[tauri::command(async)]
fn time_entries(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    employee_id: String,
) -> Result<Vec<store::time::Entry>, String> {
    register.time_entries(&data_dir(&app)?, &employee_id)
}
#[tauri::command(async)]
fn record_time(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request: store::time::Request,
) -> Result<(), String> {
    register.record_time(&data_dir(&app)?, request)
}
#[tauri::command(async)]
fn list_employees(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<Vec<store::staff::Employee>, String> {
    register.list_employees(&data_dir(&app)?)
}
#[tauri::command(async)]
fn save_employee(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request: store::staff::EmployeeRequest,
) -> Result<(), String> {
    register.save_employee(&data_dir(&app)?, request)
}
#[tauri::command(async)]
fn verify_employee_pin(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    id: String,
    pin: String,
) -> Result<(), String> {
    register.verify_employee_pin(&data_dir(&app)?, &id, &zeroize::Zeroizing::new(pin))
}
#[tauri::command(async)]
async fn open_drawer(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    test: bool,
    request_id: Option<String>,
    sale_id: Option<i64>,
    employee_id: Option<String>,
) -> Result<(), String> {
    let dir = data_dir(&app)?;
    if test {
        register.require_manager(&dir)?;
        return devices::open_drawer(app, true).await;
    }
    let id = request_id.ok_or("Buchungs-ID fehlt.")?;
    if !register.start_drawer(&dir, &id, sale_id, employee_id.as_deref())? {
        return Err(format!(
            "{}Ladenöffnung bereits angefordert. Bitte prüfen.",
            devices::QUEUE_UNCLEAR
        ));
    }
    let result = devices::open_drawer(app, false).await;
    let outcome = match &result {
        Ok(()) => "sent",
        Err(message) if message.starts_with(devices::QUEUE_UNCLEAR) => "unclear",
        Err(_) => "failed",
    };
    register.finish_drawer(&dir, &id, outcome).map_err(|_| {
        format!(
            "{}Rückmeldung der Lade fehlt. Lade und Warteschlange prüfen.",
            devices::QUEUE_UNCLEAR
        )
    })?;
    result
}

#[tauri::command]
async fn print_report(
    app: tauri::AppHandle,
    rows: Vec<devices::escpos::Row>,
) -> Result<bool, String> {
    if !matches!(rows.first(),Some(devices::escpos::Row::Text{text,..}) if text=="KASSENBERICHT – KEIN BELEG")
    {
        return Err("Berichtskopf fehlt.".into());
    }
    devices::print_document(app, rows, None).await
}

#[tauri::command]
async fn print_receipt(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    sale_id: i64,
    mode: String,
    rows: Vec<devices::escpos::Row>,
) -> Result<bool, String> {
    let sale = register.get_receipt(&data_dir(&app)?, sale_id)?;
    let payload = match mode.as_str() {
        "original" | "copy" => sale
            .fiscal
            .map(|f| {
                f["qrPayload"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or("Fiskalcode fehlt.")
            })
            .transpose()?,
        "kitchen" | "kitchen-copy" => None,
        _ => return Err("Ungültige Belegart.".into()),
    };
    devices::print_document(app, rows, payload).await
}

#[tauri::command(async)]
fn save_device_config(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    config: devices::DeviceConfig,
) -> Result<(), String> {
    register.require_manager(&data_dir(&app)?)?;
    devices::save_device_config(app, config)
}

#[tauri::command(async)]
fn get_settings(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<store::Settings, String> {
    register.get_settings(&data_dir(&app)?)
}

#[tauri::command(async)]
fn save_settings(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request_id: String,
    settings: store::Settings,
) -> Result<(), String> {
    register.save_settings(&data_dir(&app)?, &request_id, settings)
}

#[tauri::command(async)]
fn open_shift(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request: store::OpenShiftRequest,
) -> Result<store::Shift, String> {
    register.open_shift(&data_dir(&app)?, request)
}

#[tauri::command(async)]
fn pending_movement(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<Option<store::CashMovementRequest>, String> {
    register.pending_movement(&data_dir(&app)?)
}

#[tauri::command(async)]
fn prepare_movement(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request: store::CashMovementRequest,
) -> Result<(), String> {
    register.prepare_movement(&data_dir(&app)?, request)
}

#[tauri::command(async)]
fn acknowledge_movement(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request_id: String,
    booked: bool,
) -> Result<(), String> {
    register.acknowledge_movement(&data_dir(&app)?, &request_id, booked)
}

#[tauri::command(async)]
fn cash_movement(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request: store::CashMovementRequest,
) -> Result<store::Shift, String> {
    register.cash_movement(&data_dir(&app)?, request)
}

#[tauri::command(async)]
fn close_shift(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request: store::CloseShiftRequest,
) -> Result<store::Shift, String> {
    register.close_shift(&data_dir(&app)?, request)
}

#[tauri::command(async)]
fn get_receipt(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    sale_id: i64,
) -> Result<store::SaleRecord, String> {
    register.get_receipt(&data_dir(&app)?, sale_id)
}

#[tauri::command(async)]
fn search_sales(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    query: store::SalesQuery,
) -> Result<SalesPage, String> {
    register.search_sales(&data_dir(&app)?, query)
}

#[tauri::command(async)]
fn save_card_pin(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    pin: String,
) -> Result<store::CardPinStatus, String> {
    let pin = zeroize::Zeroizing::new(pin);
    register.save_card_pin(&data_dir(&app)?, pin)
}

#[tauri::command(async)]
fn fiscal(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    request: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let status = request["action"] == "status";
    let result = register.fiscal(&data_dir(&app)?, request)?;
    if status {
        if let Some(window) = app.get_webview_window("main") {
            let mode = if result["mode"] == "closed" {
                "Außer Betrieb"
            } else if !result["outage"].is_null() {
                "Signaturausfall"
            } else if result["mode"] == "production" && result["cardPin"]["configured"] != true {
                "Karten-PIN fehlt"
            } else if result["mode"] == "production" {
                "RKSV aktiv"
            } else if !result["startReceipt"].is_null() {
                "Inbetriebnahme"
            } else {
                "Demomodus"
            };
            let _ = window.set_title(&format!("Imbuss · {mode}"));
        }
    }
    Ok(result)
}

#[tauri::command(async)]
fn business(
    app: tauri::AppHandle,
    register: State<'_, Register>,
) -> Result<store::ReceiptBusiness, String> {
    register.business(&data_dir(&app)?)
}

#[tauri::command(async)]
fn save_business(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    business: store::ReceiptBusiness,
) -> Result<(), String> {
    register.save_business(&data_dir(&app)?, business)
}

#[tauri::command(async)]
fn daily_report(
    app: tauri::AppHandle,
    register: State<'_, Register>,
    date: Option<String>,
    from: Option<String>,
    to: Option<String>,
    employee_id: Option<String>,
    detail: Option<bool>,
) -> Result<store::DailyReport, String> {
    let start = from.or(date).ok_or("Berichtsdatum fehlt.")?;
    let (from, _) = store::vienna_day_bounds(&start)?;
    let (_, to) = store::vienna_day_bounds(to.as_deref().unwrap_or(&start))?;
    if employee_id.is_none() && detail.unwrap_or(true) {
        register.daily_report(&data_dir(&app)?, &from, &to)
    } else {
        register.report_period(
            &data_dir(&app)?,
            &from,
            &to,
            employee_id.as_deref(),
            detail.unwrap_or(true),
        )
    }
}

#[tauri::command(async)]
fn export_csv(app: tauri::AppHandle, filename: String, content: String) -> Result<String, String> {
    let path = csv_export::write_report(&data_dir(&app)?.join("Exporte"), &filename, &content)?;
    Ok(path.display().to_string())
}

// Bei sehr wenig Speicher kann bereits der WebView selbst nicht starten.
// GTK läuft zu diesem Zeitpunkt schon und braucht dafür keine Web-Daten.
#[cfg(target_os = "linux")]
fn storage_ready(app: &tauri::App) -> bool {
    use gtk::{prelude::*, Dialog, DialogFlags, Label, ResponseType};
    loop {
        let check = data_dir(app.handle()).and_then(|dir| app.state::<Register>().recover(&dir));
        let Err(message) = check else { return true };
        // Nur die Altbestandsprüfung benötigt die interaktive WebView.
        // Der Registerzustand bleibt bis zur ausdrücklichen Freigabe gesperrt.
        if message == checkout::LEGACY_REVIEW {
            return true;
        }
        // Reiner Text: Das Laden von Theme-Symbolen kann temporäre Dateien erfordern.
        let dialog = Dialog::with_buttons(
            Some("Imbuss – Speicherfehler"),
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

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "tests/desktop/fiscal-flow.sh mit isoliertem XDG und WebView"]
fn fiscal_desktop() {
    let root = std::path::PathBuf::from(std::env::var("RKSV_DESKTOP_TMP").unwrap());
    assert!(
        root.starts_with("/tmp")
            && root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("imbuss-fiscal-test-")
    );
    assert!(!root.join("data").join("at.imbuss-bude.kasse").exists());
    main()
}

fn main() {
    // SAFETY: Vor Start der Threads ausschließlich die Systemaktion SIG_IGN setzen.
    // Dadurch wird das Dateigrößenlimit als Schreibfehler an SQLite gemeldet.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
    }
    let builder = tauri::Builder::default();
    #[cfg(all(test, target_os = "linux"))]
    let builder = builder.any_thread();
    builder
        .manage(Register::default())
        .setup(|app| {
            #[cfg(all(test, target_os = "linux"))]
            let root = {
                let root = std::path::PathBuf::from(std::env::var("RKSV_DESKTOP_TMP").unwrap());
                assert_eq!(
                    app.path().app_local_data_dir()?,
                    root.join("data/at.imbuss-bude.kasse")
                );
                root
            };
            #[cfg(target_os = "linux")]
            if !storage_ready(app) {
                app.handle().exit(1);
                return Ok(());
            }
            let window =
                tauri::WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?;
            #[cfg(target_os = "windows")]
            let window = window.data_directory(app.path().app_cache_dir()?.join("webview"));
            #[cfg(all(test, target_os = "linux"))]
            let window = window
                .maximized(false)
                .inner_size(940.0, 640.0)
                .initialization_script(format!(
                    "window.testBackup = {};",
                    serde_json::json!({
                        "file": root.join("schicht.imbuss"),
                        "qr": std::fs::read_to_string(root.join("letzter-beleg")).ok()
                    })
                ))
                .initialization_script(include_str!("../../tests/desktop/fiscal-flow.js"))
                .on_document_title_changed(move |window, title| {
                    if title == "PIN-SITZUNGSENDE" {
                        store::test_without_pin();
                        window.eval("document.title='PIN-SITZUNG-OK'").unwrap();
                    }
                    if matches!(title.as_str(), "KARTE-EIN" | "KARTE-AUS") {
                        store::test_card(title == "KARTE-EIN");
                        window.eval("document.title='KARTENWECHSEL-OK'").unwrap();
                    }
                    if matches!(
                        title.as_str(),
                        "PIN-FEHLT-VORSCHAU"
                            | "PIN-VORSCHAU"
                            | "RKSV-VORSCHAU"
                            | "SICHERUNG-VORSCHAU"
                            | "BERICHT-VORSCHAU"
                            | "TERMINAL-VORSCHAU"
                    ) && std::env::var_os("RKSV_SCREENSHOT").is_some()
                    {
                        let file = std::env::temp_dir().join(format!(
                            "imbuss-offline-{}-{}.png",
                            std::process::id(),
                            jiff::Timestamp::now().as_nanosecond()
                        ));
                        if std::process::Command::new("scrot")
                            .arg("-z")
                            .arg(&file)
                            .status()
                            .is_ok_and(|s| s.success())
                        {
                            println!("Vorschau {}", file.display());
                        }
                    }
                    if title.starts_with("RKSV-TEST-") {
                        println!("{title}");
                        let passed = title == "RKSV-TEST-OK";
                        if passed {
                            std::fs::write(root.join("passed"), "ok").unwrap()
                        }
                        window.app_handle().exit(i32::from(!passed));
                    }
                });
            window.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            payments::ipc::payment_config,
            payments::ipc::payment_configure,
            payments::ipc::payment_test,
            payments::ipc::payment_pair,
            payments::ipc::payment_terminal,
            payments::ipc::payment_refund,
            payments::ipc::payment_reconcile,
            devices::list_printers,
            devices::get_device_config,
            devices::get_device_tested,
            devices::set_device_tested,
            print_report,
            print_receipt,
            save_device_config,
            devices::test_printer,
            open_drawer,
            recover_checkout,
            save_demo_sale,
            park_order,
            list_parked_orders,
            get_parked_order,
            list_sales,
            reserve_payment,
            confirm_card,
            release_payment,
            discard_parked_order,
            confirm_card_refund,
            reverse_sale,
            get_shift,
            list_shifts,
            time_entries,
            record_time,
            list_employees,
            save_employee,
            verify_employee_pin,
            get_settings,
            save_settings,
            open_shift,
            pending_movement,
            prepare_movement,
            acknowledge_movement,
            cash_movement,
            close_shift,
            get_receipt,
            search_sales,
            fiscal,
            save_card_pin,
            business,
            save_business,
            daily_report,
            export_csv,
            maintain_backup,
            recovery::export_protected,
            recovery::inspect_protected,
            recovery::restore_protected,
            recovery::continuity,
            recovery::accept_restore,
            recovery::approve_legacy,
            get_catalog,
            save_catalog
        ])
        .run(tauri::generate_context!())
        .expect("Die Kasse konnte nicht gestartet werden");
}
