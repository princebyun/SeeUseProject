use crate::models::{AppSettings, PersistedState, ProviderAccount};
use crate::tray::refresh_tray_from_state;
use crate::AppServices;
use tauri::{AppHandle, Emitter, Manager};

pub const EVT_QUOTAS_UPDATED: &str = "usagepulse://quotas-updated";
pub const EVT_ACCOUNTS_UPDATED: &str = "usagepulse://accounts-updated";
pub const EVT_SETTINGS_UPDATED: &str = "usagepulse://settings-updated";

/// Refreshes the system tray badge/tooltip and emits `usagepulse://quotas-updated`
/// to all open windows (dashboard + floating widget).
pub fn broadcast_state(app: &AppHandle, state: &PersistedState) {
    refresh_tray_from_state(app, state);
    let _ = app.emit(EVT_QUOTAS_UPDATED, state);
}

pub fn emit_account_updated(app: &AppHandle, account: &ProviderAccount) {
    let _ = app.emit(EVT_ACCOUNTS_UPDATED, account);
}

pub fn emit_settings_updated(app: &AppHandle, settings: &AppSettings) {
    let _ = app.emit(EVT_SETTINGS_UPDATED, settings);
}

/// Polls all due accounts using managed `AppServices` and broadcasts the resulting state
/// (skipping tray redraw & event emission when `only_when_updated` is true and nothing fetched).
pub async fn poll_and_broadcast(
    app: &AppHandle,
    is_manual: bool,
    only_when_updated: bool,
) -> PersistedState {
    let svc = app.state::<AppServices>();
    let updated = svc
        .scheduler
        .poll_all_due(is_manual, svc.storage.as_ref(), svc.vault.as_ref())
        .await;
    let state = svc.storage.get_state_snapshot();
    if !only_when_updated || !updated.is_empty() {
        broadcast_state(app, &state);
    }
    state
}
