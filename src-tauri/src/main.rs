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

fn main() {
    tauri::Builder::default()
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
