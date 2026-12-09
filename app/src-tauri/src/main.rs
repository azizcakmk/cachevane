//! Cachevane desktop app: a thin Tauri layer over `cachevane-core`.
//!
//! The web UI calls the commands in `commands.rs` with `invoke(...)`.
//! All scanning, safety checks and deleting happen in the core library.

// In release builds, do not open an extra console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod view;

fn main() {
    tauri::Builder::default()
        // Native "choose folder" dialog. The only plugin the app uses.
        .plugin(tauri_plugin_dialog::init())
        // Shared state: the latest scan results.
        .manage(commands::AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::load_rules,
            commands::history,
            commands::scan,
            commands::preview,
            commands::clean,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Cachevane");
}
