#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The desktop window. All behaviour lives in `app-core`; this only passes calls along.

use app_core::Plans;
use serde_json::Value;
use std::sync::{Mutex, PoisonError};
use tauri::{Manager, State};

struct Shared(Mutex<Plans>);

#[tauri::command(async)]
fn call(state: State<'_, Shared>, cmd: String, args: Value, plan: Option<u32>) -> Result<Value, String> {
    let mut plans = state.0.lock().unwrap_or_else(PoisonError::into_inner);
    // Each window says which of the open plans it shows.
    plans.call(plan.unwrap_or(1), &cmd, &args).map_err(|e| e.to_string())
}

/// The file the program was started with, if any (double-click in Explorer).
#[tauri::command]
fn startup_file() -> Option<String> {
    let path = std::env::args().nth(1)?;
    std::path::Path::new(&path).is_file().then_some(path)
}

/// The menu at the top of a Mac's screen: Tauri's own, but for Quit. The usual one ends the program at once, without the
/// question about unsaved changes; this one closes the windows, which ask it.
#[cfg(target_os = "macos")]
fn mac_menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem};
    let menu = Menu::default(app)?;
    if let Some(program) = menu.items()?.first().and_then(|m| m.as_submenu()) {
        program.remove_at(program.items()?.len() - 1)?;
        program.append(&MenuItem::with_id(app, "quit", "Quit Regatta", true, Some("Cmd+Q"))?)?;
    }
    Ok(menu)
}

/// Closes the windows one after the other, so that the last one on a plan knows that it is the last, and asks.
#[cfg(target_os = "macos")]
fn quit(app: tauri::AppHandle) {
    use std::{thread::sleep, time::Duration};
    std::thread::spawn(move || {
        for (label, window) in app.webview_windows() {
            if window.close().is_err() {
                continue;
            }
            for _ in 0..20 {
                sleep(Duration::from_millis(50));
                if app.get_webview_window(&label).is_none() {
                    break;
                }
            }
            // The others hear from it that it has gone.
            sleep(Duration::from_millis(150));
        }
    });
}

fn main() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(mac_menu).on_menu_event(|app, event| {
        if event.id().as_ref() == "quit" {
            quit(app.clone());
        }
    });
    builder
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data = app.path().app_local_data_dir()?;
            app.manage(Shared(Mutex::new(Plans::new(data))));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![call, startup_file])
        .run(tauri::generate_context!())
        .expect("Regatta could not start");
}
