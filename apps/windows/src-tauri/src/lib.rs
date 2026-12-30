pub mod alerts;
pub mod auth;
mod autostart;
mod diagnostics;
pub mod events;
#[cfg(test)]
mod ipc_schema;
pub mod models;
mod native_dialog;
pub mod net_diag;
pub mod providers;
pub mod quota_display;
pub mod reset_time;
pub mod storage;
#[cfg(test)]
pub mod test_support;
pub mod tokens;
pub mod tray;
pub mod vault;
pub mod widget;

use auth::{
    detect_cli_credentials_in, import_claude_cli_from_home, import_gemini_cli_from_home,
    launch_claude_webview_login, parse_typed_session_key, register_claude_web_session, resolve_user_home_dir,
    sweep_leftover_login_profiles, AuthError, DetectedCliCredentials,
};
use autostart::{Autostart, TRAY_ONLY_ARG};
use chrono::Local;
use events::{
    broadcast_state, emit_account_updated, emit_poll_status, emit_settings_updated,
    poll_and_broadcast,
};
use models::{
    normalize_alias, AccountPollStatus, AccountQuotaSnapshot, AppSettings, AppSettingsPatch, AuthMethod,
    AuthStatus, PersistedState, ProviderAccount, ProviderType, RefreshReport, WINDOW_DASHBOARD,
    WINDOW_WIDGET,
};
use providers::antigravity::{detect_antigravity_in_home, AntigravityDetection};
use providers::claude::{list_claude_organizations as fetch_organizations, ClaudeOrganizationOption};
use providers::scheduler::{
    apply_selected_organization, spawn_background_polling_loop, PollRound, QuotaScheduler,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use storage::{AppStorage, StorageError};
use tauri::{plugin::TauriPlugin, AppHandle, Manager, State, WindowEvent, Wry};
use tokens::pricing::{
    build_local_token_analytics, load_embedded_pricing_catalog, LocalTokenAnalytics,
    PricingCatalog, PRESET_GEMINI_AI_PRO,
};
use tokens::scanner::LocalTokenScanner;
use tray::{refresh_tray_from_state, setup_system_tray};
use uuid::Uuid;
use vault::{AccountCredentials, CredentialVault, OsKeyringVault, VaultError};
use widget::{
    apply_widget_window_state, register_click_through_hotkey, restore_widget,
    set_click_through_state, set_expanded_state, set_widget_visible, show_and_focus_dashboard,
    WidgetPositionSaver,
};

/// Uniform Tauri IPC error serialized as its Display string so UI error messages remain identical (C2).
#[derive(Debug)]
pub struct CommandError(String);

impl Serialize for CommandError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl CommandError {
    fn new(message: String) -> Self {
        diagnostics::log(format_args!("command failed: {message}"));
        Self(message)
    }
}

impl From<String> for CommandError {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

impl From<AuthError> for CommandError {
    fn from(e: AuthError) -> Self {
        Self::new(e.to_string())
    }
}

impl From<StorageError> for CommandError {
    fn from(e: StorageError) -> Self {
        Self::new(e.to_string())
    }
}

impl From<VaultError> for CommandError {
    fn from(e: VaultError) -> Self {
        Self::new(e.to_string())
    }
}

impl From<tokio::task::JoinError> for CommandError {
    fn from(e: tokio::task::JoinError) -> Self {
        Self::new(e.to_string())
    }
}

pub struct AppServices {
    pub storage: Arc<AppStorage>,
    pub vault: Arc<dyn CredentialVault>,
    pub scheduler: Arc<QuotaScheduler>,
    pub pricing_catalog: Arc<PricingCatalog>,
    pub token_scanner: Arc<LocalTokenScanner>,
}

impl AppServices {
    /// Announces a new or renewed Claude session and makes the next background tick poll it.
    pub fn on_session_registered(&self, app: &AppHandle, account: &ProviderAccount) {
        self.restart_account(&account.account_id);
        emit_account_updated(app, account);
    }

    /// The account shows other limits from now on: it is due at once, and cycles of the previous
    /// login or organization no longer raise a reset alert.
    fn restart_account(&self, account_id: &str) {
        self.scheduler.remove_account_runtime(account_id);
        let _ = self.storage.mutate_alert_state(|alerts| {
            let changed = alerts.disarm_account(account_id);
            ((), changed)
        });
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddClaudeSessionInput {
    /// Existing web-session account whose session is replaced (`다시 로그인`); `None` adds an account.
    pub account_id: Option<String>,
    pub alias: String,
    pub session_key: String,
    pub email_or_identifier: Option<String>,
    pub organization_id: Option<String>,
    pub plan_label: Option<String>,
    pub monthly_subscription_usd: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAccountMetadataInput {
    pub account_id: String,
    pub alias: String,
    pub plan_label: Option<String>,
    pub monthly_subscription_usd: f64,
    pub enabled: bool,
    pub organization_id: Option<String>,
}

#[tauri::command]
fn get_persisted_state(services: State<'_, AppServices>) -> PersistedState {
    services.storage.get_state_snapshot()
}

#[tauri::command]
fn get_poll_status(services: State<'_, AppServices>) -> Vec<AccountPollStatus> {
    services
        .scheduler
        .poll_statuses(&services.storage.get_state_snapshot())
}

#[tauri::command]
fn get_pricing_catalog(services: State<'_, AppServices>) -> PricingCatalog {
    (*services.pricing_catalog).clone()
}

#[tauri::command]
async fn get_local_token_analytics(
    services: State<'_, AppServices>,
    month_key: Option<String>,
) -> Result<LocalTokenAnalytics, CommandError> {
    let home = resolve_user_home_dir()?;
    let storage = Arc::clone(&services.storage);
    let catalog = Arc::clone(&services.pricing_catalog);
    let scanner = Arc::clone(&services.token_scanner);

    tokio::task::spawn_blocking(move || -> Result<LocalTokenAnalytics, CommandError> {
        let today_local = Local::now().date_naive();
        let usage = scanner.usage(&home, storage.base_dir(), today_local)?;
        let state = storage.get_state_snapshot();
        Ok(build_local_token_analytics(
            usage,
            &state.accounts,
            &state.settings,
            &catalog,
            month_key.as_deref(),
        ))
    })
    .await?
}

#[tauri::command]
fn list_accounts(services: State<'_, AppServices>) -> Vec<ProviderAccount> {
    services.storage.list_accounts()
}

#[tauri::command]
fn detect_local_cli_credentials() -> Result<DetectedCliCredentials, CommandError> {
    let home = resolve_user_home_dir()?;
    Ok(detect_cli_credentials_in(&home))
}

#[tauri::command]
fn detect_antigravity() -> Result<AntigravityDetection, CommandError> {
    let home = resolve_user_home_dir()?;
    Ok(detect_antigravity_in_home(&home))
}

#[tauri::command]
async fn connect_antigravity_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    alias: Option<String>,
) -> Result<ProviderAccount, CommandError> {
    // Maintain a single local Antigravity account (display metadata updates automatically on poll).
    let existing = services
        .storage
        .list_accounts()
        .into_iter()
        .find(|a| {
            a.provider == ProviderType::Gemini && a.auth_method == AuthMethod::AntigravityLocal
        });

    let account = match existing {
        Some(mut acct) => {
            acct.enabled = true;
            acct.auth_status = AuthStatus::Active;
            acct.backoff_until = None;
            acct
        }
        None => {
            let (plan_label, monthly_usd) = services
                .pricing_catalog
                .preset_label_and_usd(PRESET_GEMINI_AI_PRO);
            ProviderAccount::new_active(
                Uuid::new_v4().to_string(),
                ProviderType::Gemini,
                normalize_alias(alias.as_deref().unwrap_or(""), "Antigravity"),
                None,
                None,
                AuthMethod::AntigravityLocal,
                Some(plan_label),
                monthly_usd,
            )
        }
    };

    let saved = services.storage.upsert_account(account)?;

    // Immediately poll so Gemini usage & plan metadata populate right away when Antigravity is running.
    let _ = services
        .scheduler
        .poll_account(
            saved.clone(),
            true,
            services.storage.as_ref(),
            services.vault.as_ref(),
        )
        .await;

    let refreshed_state = services.storage.get_state_snapshot();
    let final_acct = refreshed_state
        .accounts
        .iter()
        .find(|a| a.account_id == saved.account_id)
        .cloned()
        .unwrap_or(saved);

    // Preserve event ordering: accounts-updated before quotas-updated
    emit_account_updated(&app, &final_acct);
    broadcast_state(&app, &refreshed_state);
    Ok(final_acct)
}

#[tauri::command]
fn import_claude_cli_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    alias: String,
) -> Result<ProviderAccount, CommandError> {
    let home = resolve_user_home_dir()?;
    let acct = import_claude_cli_from_home(&home, &alias, &services.storage)?;
    emit_account_updated(&app, &acct);
    Ok(acct)
}

#[tauri::command]
fn import_gemini_cli_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    alias: String,
) -> Result<ProviderAccount, CommandError> {
    let home = resolve_user_home_dir()?;
    let acct = import_gemini_cli_from_home(&home, &alias, &services.storage)?;
    emit_account_updated(&app, &acct);
    Ok(acct)
}

/// Must stay `async`: building a WebView window inside a synchronous command deadlocks WebView2 on
/// Windows (see "Known issues" of `tauri::WebviewWindowBuilder`).
#[tauri::command]
async fn open_claude_webview_login(
    app: AppHandle,
    alias: String,
    plan_preset_id: Option<String>,
    account_id: Option<String>,
) -> Result<(), CommandError> {
    launch_claude_webview_login(app, alias, plan_preset_id, account_id)?;
    Ok(())
}

#[tauri::command]
async fn refresh_all_quotas(app: AppHandle) -> Result<RefreshReport, CommandError> {
    Ok(poll_and_broadcast(&app, true, false).await)
}

#[tauri::command]
async fn refresh_account_quota(
    app: AppHandle,
    services: State<'_, AppServices>,
    account_id: String,
) -> Result<RefreshReport, CommandError> {
    let account = services
        .storage
        .find_account(&account_id)
        .ok_or_else(|| account_not_found(&account_id))?;
    let mut round = PollRound::default();
    round.add(
        services
            .scheduler
            .poll_account(
                account,
                true,
                services.storage.as_ref(),
                services.vault.as_ref(),
            )
            .await,
    );
    let state = services.storage.get_state_snapshot();
    broadcast_state(&app, &state);
    Ok(RefreshReport {
        state,
        skipped: round.postponed,
    })
}

#[tauri::command]
fn add_claude_session_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    mut input: AddClaudeSessionInput,
) -> Result<ProviderAccount, CommandError> {
    input.session_key = parse_typed_session_key(&input.session_key)?;
    let saved = register_claude_web_session(input, &services.storage, services.vault.as_ref())?;
    services.on_session_registered(&app, &saved);
    Ok(saved)
}

#[tauri::command]
fn update_account_metadata(
    app: AppHandle,
    services: State<'_, AppServices>,
    input: UpdateAccountMetadataInput,
) -> Result<ProviderAccount, CommandError> {
    let next_usd = input.monthly_subscription_usd.max(0.0);
    let saved = services
        .storage
        .update_account(&input.account_id, |existing| {
            let plan_changed = input.plan_label != existing.plan_label
                || (next_usd - existing.monthly_subscription_usd).abs() > f64::EPSILON;
            existing.alias = normalize_alias(&input.alias, &existing.alias);
            existing.plan_label = input.plan_label;
            existing.monthly_subscription_usd = next_usd;
            existing.plan_customized = existing.plan_customized || plan_changed;
            existing.enabled = input.enabled;
            existing.organization_id = input.organization_id.or(existing.organization_id.take());
        })?
        .ok_or_else(|| CommandError::from(format!("Account `{}` not found", input.account_id)))?;
    // B9: refresh tray immediately when account metadata/enabled state changes
    let next_state = services.storage.get_state_snapshot();
    refresh_tray_from_state(&app, &next_state);
    emit_account_updated(&app, &saved);
    // T13.1: enabling/disabling an account changes its paused/scheduled poll status.
    emit_poll_status(&app, &next_state);
    Ok(saved)
}

/// Pauses or resumes one account: a paused one is not polled and raises no alerts.
#[tauri::command]
fn set_account_enabled(
    app: AppHandle,
    services: State<'_, AppServices>,
    account_id: String,
    enabled: bool,
) -> Result<ProviderAccount, CommandError> {
    let saved = services
        .storage
        .update_account(&account_id, |existing| existing.enabled = enabled)?
        .ok_or_else(|| account_not_found(&account_id))?;
    // A resumed account is due at the next background tick.
    services.scheduler.remove_account_runtime(&account_id);
    let next_state = services.storage.get_state_snapshot();
    refresh_tray_from_state(&app, &next_state);
    emit_account_updated(&app, &saved);
    emit_poll_status(&app, &next_state);
    Ok(saved)
}

/// Lists the organizations of a claude.ai login for the selection on the account card.
#[tauri::command]
async fn list_claude_organizations(
    services: State<'_, AppServices>,
    account_id: String,
) -> Result<Vec<ClaudeOrganizationOption>, CommandError> {
    let organizations = match services
        .vault
        .get_credentials(ProviderType::Claude, &account_id)
    {
        Ok(AccountCredentials::ClaudeWebSession { session_key }) => {
            fetch_organizations(services.scheduler.http(), &session_key).await
        }
        Err(err) => Err(err.into()),
    };
    organizations
        .map_err(|e| format!("조직 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요. ({})", e.user_message()).into())
}

/// Monitors another organization of the same login. The previous values are dropped at once because
/// they belong to the other organization.
#[tauri::command]
async fn select_claude_organization(
    app: AppHandle,
    services: State<'_, AppServices>,
    account_id: String,
    organization: ClaudeOrganizationOption,
) -> Result<ProviderAccount, CommandError> {
    let saved = services
        .storage
        .update_account(&account_id, |existing| {
            apply_selected_organization(existing, &organization)
        })?
        .ok_or_else(|| account_not_found(&account_id))?;
    services
        .storage
        .record_snapshot(AccountQuotaSnapshot::stale_empty(
            account_id.clone(),
            ProviderType::Claude,
            "선택한 조직의 한도를 불러오는 중입니다.".to_string(),
        ));
    services.restart_account(&account_id);
    let _ = services
        .scheduler
        .poll_account(
            saved.clone(),
            true,
            services.storage.as_ref(),
            services.vault.as_ref(),
        )
        .await;
    emit_account_updated(&app, &saved);
    broadcast_state(&app, &services.storage.get_state_snapshot());
    Ok(saved)
}

fn account_not_found(account_id: &str) -> CommandError {
    format!("Account `{account_id}` not found").into()
}

#[tauri::command]
fn delete_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    account_id: String,
) -> Result<bool, CommandError> {
    if let Some(existing) = services.storage.find_account(&account_id) {
        services
            .vault
            .delete_credentials(existing.provider, &account_id)?;
    }
    let removed = services.storage.remove_account(&account_id)?;
    services.scheduler.remove_account_runtime(&account_id);
    let next_state = services.storage.get_state_snapshot();
    broadcast_state(&app, &next_state);
    Ok(removed)
}

#[tauri::command]
fn patch_app_settings(
    app: AppHandle,
    services: State<'_, AppServices>,
    patch: AppSettingsPatch,
) -> Result<AppSettings, CommandError> {
    let saved = services
        .storage
        .modify_settings(|current| patch.apply_to(current))?;
    apply_widget_window_state(&app, &saved);
    let next_state = services.storage.get_state_snapshot();
    refresh_tray_from_state(&app, &next_state);
    emit_settings_updated(&app, &saved);
    // T13.1: a new polling interval immediately moves every account's next check time.
    emit_poll_status(&app, &next_state);
    Ok(saved)
}

#[tauri::command]
fn set_widget_click_through(
    app: AppHandle,
    services: State<'_, AppServices>,
    enabled: bool,
) -> Result<AppSettings, CommandError> {
    Ok(set_click_through_state(
        &app,
        services.storage.as_ref(),
        enabled,
    )?)
}

#[tauri::command]
fn set_widget_expanded(
    app: AppHandle,
    services: State<'_, AppServices>,
    expanded: bool,
) -> Result<AppSettings, CommandError> {
    Ok(set_expanded_state(
        &app,
        services.storage.as_ref(),
        expanded,
    )?)
}

#[tauri::command]
fn save_widget_size(
    app: AppHandle,
    services: State<'_, AppServices>,
    width: f64,
    height: f64,
) -> Result<AppSettings, CommandError> {
    let saved = services.storage.update_widget_size(width, height)?;
    emit_settings_updated(&app, &saved);
    Ok(saved)
}

/// Whether the app starts with Windows.
#[tauri::command]
fn get_autostart() -> Result<bool, CommandError> {
    Ok(current_autostart()?.is_enabled())
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<bool, CommandError> {
    let autostart = current_autostart()?;
    autostart
        .set_enabled(enabled)
        .map_err(|e| format!("자동 시작 설정을 바꾸지 못했습니다. ({})", e.message()))?;
    Ok(autostart.is_enabled())
}

fn current_autostart() -> Result<Autostart, CommandError> {
    Autostart::for_current_exe()
        .map_err(|e| format!("프로그램 위치를 확인하지 못했습니다. ({e})").into())
}

#[tauri::command]
fn open_dashboard_window(app: AppHandle) {
    show_and_focus_dashboard(&app);
}

/// Opens the local diagnostic log in the program Windows uses for text files.
#[tauri::command]
fn open_diagnostic_log() -> Result<(), CommandError> {
    let path = diagnostics::log_path().ok_or_else(|| "진단 로그가 없습니다.".to_string())?;
    open::that_detached(path).map_err(|e| format!("진단 로그를 열지 못했습니다. ({e})").into())
}

/// Records an error of the web view, whose console does not exist in a release build.
#[tauri::command]
fn report_ui_error(message: String) {
    diagnostics::log(format_args!("window error: {message}"));
}

/// Loads `%APPDATA%` state and registers the shared services.
///
/// This is a plugin rather than code at the top of `run()` because plugins initialize in
/// registration order, before any window exists: a second launch is already ended by the
/// single-instance plugin when this runs, so it never opens the running app's data files.
fn app_services_plugin() -> TauriPlugin<Wry> {
    tauri::plugin::Builder::new("usagepulse-services")
        .setup(|app, _api| {
            let data_dir = AppStorage::default_base_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            diagnostics::init(&data_dir, resolve_user_home_dir().ok().as_deref());
            diagnostics::log(concat!("UsagePulse ", env!("CARGO_PKG_VERSION"), " started"));
            let storage = AppStorage::with_base_dir(data_dir)?;
            if let Some(notice) = storage.recovery_notice() {
                diagnostics::log(notice);
                native_dialog::show_warning_in_background(notice.to_string());
            }
            app.manage(AppServices {
                storage: Arc::new(storage),
                vault: Arc::new(OsKeyringVault::new()),
                scheduler: Arc::new(QuotaScheduler::new()),
                pricing_catalog: Arc::new(load_embedded_pricing_catalog()),
                token_scanner: Arc::new(LocalTokenScanner::default()),
            });
            Ok(())
        })
        .build()
}

/// Argument of the uninstaller (`windows/installer-hooks.nsh`): delete the saved logins, open nothing.
const FORGET_LOGINS_ARG: &str = "--forget-logins";

fn is_tray_only(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().any(|arg| arg == TRAY_ONLY_ARG)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if std::env::args().skip(1).any(|arg| arg == FORGET_LOGINS_ARG) {
        let deleted = OsKeyringVault::new().delete_all();
        std::process::exit(i32::from(deleted.is_err()));
    }
    let result = tauri::Builder::default()
        // Must stay the first plugin: a second process would keep its own copy of accounts.json /
        // settings.json in memory and overwrite this one's changes.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !is_tray_only(args) {
                show_and_focus_dashboard(app);
            }
        }))
        .plugin(app_services_plugin())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .on_window_event(|window, event| match (window.label(), event) {
            (WINDOW_DASHBOARD, WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                let _ = window.hide();
            }
            // Alt+F4 would destroy the widget until the next start.
            (WINDOW_WIDGET, WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                let app = window.app_handle();
                let _ = set_widget_visible(app, &app.state::<AppServices>().storage, false);
            }
            (WINDOW_WIDGET, WindowEvent::Moved(position)) => {
                if let Some(saver) = window.try_state::<WidgetPositionSaver>() {
                    saver.moved_to(*position);
                }
            }
            _ => {}
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let svc = app.state::<AppServices>();
            let initial_settings = svc.storage.get_state_snapshot().settings;
            restore_widget(&handle, &initial_settings);
            // Managed after the widget was placed: only moves by the user are saved.
            app.manage(WidgetPositionSaver::spawn(Arc::clone(&svc.storage)));
            register_click_through_hotkey(&handle, Arc::clone(&svc.storage));
            setup_system_tray(&handle)?;
            if !is_tray_only(std::env::args()) {
                show_and_focus_dashboard(&handle);
            }
            // A development build must not replace the installed app.
            if !cfg!(debug_assertions) {
                if let Ok(Err(err)) = Autostart::for_current_exe().map(|a| a.repair()) {
                    diagnostics::log(format_args!("autostart not repaired: {err}"));
                }
            }
            std::thread::spawn(|| sweep_leftover_login_profiles(&std::env::temp_dir()));
            spawn_background_polling_loop(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_persisted_state,
            get_poll_status,
            get_pricing_catalog,
            get_local_token_analytics,
            list_accounts,
            detect_local_cli_credentials,
            detect_antigravity,
            connect_antigravity_account,
            import_claude_cli_account,
            import_gemini_cli_account,
            open_claude_webview_login,
            refresh_all_quotas,
            refresh_account_quota,
            add_claude_session_account,
            update_account_metadata,
            set_account_enabled,
            list_claude_organizations,
            select_claude_organization,
            delete_account,
            patch_app_settings,
            set_widget_click_through,
            set_widget_expanded,
            save_widget_size,
            get_autostart,
            set_autostart,
            open_dashboard_window,
            open_diagnostic_log,
            report_ui_error
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        let reason = match err {
            tauri::Error::PluginInitialization(_plugin, reason) => reason,
            other => other.to_string(),
        };
        diagnostics::log(format_args!("start failed: {reason}"));
        native_dialog::show_error(&format!("UsagePulse를 시작할 수 없습니다.\n\n{reason}"));
        std::process::exit(1);
    }
}
