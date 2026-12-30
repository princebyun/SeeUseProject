use crate::alerts::process_alerts_for_state;
use crate::models::{
    AccountPollStatus, AppSettings, PersistedState, ProviderAccount, RefreshReport,
};
use crate::tray::refresh_tray_from_state;
use crate::AppServices;
use chrono::Utc;
use tauri::{AppHandle, Emitter, Manager};

pub const EVT_QUOTAS_UPDATED: &str = "usagepulse://quotas-updated";
pub const EVT_ACCOUNTS_UPDATED: &str = "usagepulse://accounts-updated";
pub const EVT_SETTINGS_UPDATED: &str = "usagepulse://settings-updated";
pub const EVT_POLL_STATUS_UPDATED: &str = "usagepulse://poll-status-updated";

/// Refreshes the system tray badge/tooltip, evaluates desktop alerts, and emits
/// `usagepulse://quotas-updated` followed by `usagepulse://poll-status-updated` to all open windows.
pub fn broadcast_state(app: &AppHandle, state: &PersistedState) {
    if let Some(svc) = app.try_state::<AppServices>() {
        process_alerts_for_state(svc.storage.as_ref(), state);
    }
    refresh_tray_from_state(app, state);
    let _ = app.emit(EVT_QUOTAS_UPDATED, state);
    emit_poll_status(app, state);
}

pub fn emit_account_updated(app: &AppHandle, account: &ProviderAccount) {
    let _ = app.emit(EVT_ACCOUNTS_UPDATED, account);
}

pub fn emit_settings_updated(app: &AppHandle, settings: &AppSettings) {
    let _ = app.emit(EVT_SETTINGS_UPDATED, settings);
}

/// Current runtime polling schedule for every account (T13.1).
pub fn current_poll_statuses(app: &AppHandle, state: &PersistedState) -> Vec<AccountPollStatus> {
    match app.try_state::<AppServices>() {
        Some(svc) => svc.scheduler.poll_statuses(state, Utc::now()),
        None => Vec::new(),
    }
}

/// Emits `usagepulse://poll-status-updated` so every window can show last/next check times.
pub fn emit_poll_status(app: &AppHandle, state: &PersistedState) {
    let _ = app.emit(EVT_POLL_STATUS_UPDATED, current_poll_statuses(app, state));
}

/// Polls all due accounts using managed `AppServices` and broadcasts the resulting state
/// (skipping tray redraw & event emission when `only_when_updated` is true and nothing fetched,
/// while still firing any wall-clock reset alerts whose `resetsAt` has elapsed).
pub async fn poll_and_broadcast(
    app: &AppHandle,
    is_manual: bool,
    only_when_updated: bool,
) -> RefreshReport {
    let svc = app.state::<AppServices>();
    let round = svc
        .scheduler
        .poll_all_due(is_manual, svc.storage.as_ref(), svc.vault.as_ref())
        .await;
    let state = svc.storage.get_state_snapshot();
    if !only_when_updated || !round.fetched.is_empty() {
        broadcast_state(app, &state);
    } else if svc.storage.has_due_armed_reset(Utc::now()) {
        process_alerts_for_state(svc.storage.as_ref(), &state);
    }
    RefreshReport {
        state,
        skipped: round.postponed,
    }
}
