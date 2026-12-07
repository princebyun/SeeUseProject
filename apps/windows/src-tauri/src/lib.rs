pub mod models;
pub mod storage;

use models::{AppSettings, PersistedState};
use std::sync::Arc;
use storage::AppStorage;
use tauri::State;

#[tauri::command]
fn get_persisted_state(storage: State<'_, Arc<AppStorage>>) -> PersistedState {
    storage.get_state_snapshot()
}

#[tauri::command]
fn save_app_settings(
    storage: State<'_, Arc<AppStorage>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    storage
        .update_settings(settings)
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let storage = Arc::new(
        AppStorage::from_default_appdata().expect("failed to initialize %APPDATA% storage"),
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(storage)
        .invoke_handler(tauri::generate_handler![
            get_persisted_state,
            save_app_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running UsagePulse Windows application");
}
