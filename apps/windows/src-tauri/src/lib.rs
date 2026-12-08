pub mod auth;
pub mod models;
pub mod net_diag;
pub mod providers;
pub mod storage;
pub mod tokens;
pub mod tray;
pub mod vault;
pub mod widget;

use auth::{
    detect_cli_credentials_in, import_claude_cli_from_home, import_gemini_cli_from_home,
    launch_claude_webview_login, resolve_user_home_dir, DetectedCliCredentials,
};
use chrono::{Local, NaiveDate, Utc};
use models::{
    AccountQuotaSnapshot, AppSettings, AuthMethod, AuthStatus, PersistedState, ProviderAccount,
    ProviderType,
};
use providers::antigravity::{detect_antigravity_in_home, AntigravityDetection};
use providers::scheduler::{spawn_background_polling_loop, QuotaScheduler};
use serde::Deserialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use storage::AppStorage;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tokens::parser::{scan_and_aggregate_local_tokens, AggregatedTokenUsage};
use tokens::pricing::{
    build_local_token_analytics, load_embedded_pricing_catalog, LocalTokenAnalytics, PricingCatalog,
};
use tray::{refresh_tray_from_state, setup_system_tray};
use uuid::Uuid;
use vault::{AccountCredentials, CredentialVault, OsKeyringVault};
use widget::{
    apply_widget_window_state, register_click_through_hotkey, set_click_through_state,
    set_expanded_state, show_and_focus_dashboard,
};

const TOKEN_SCAN_CACHE_TTL: Duration = Duration::from_secs(5);

pub struct CachedTokenScan {
    pub scanned_at: Instant,
    pub today_local: NaiveDate,
    pub usage: AggregatedTokenUsage,
}

pub struct AppServices {
    pub storage: Arc<AppStorage>,
    pub vault: Arc<dyn CredentialVault>,
    pub scheduler: Arc<QuotaScheduler>,
    pub pricing_catalog: Arc<PricingCatalog>,
    pub token_scan_lock: Arc<Mutex<Option<CachedTokenScan>>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddClaudeSessionInput {
    pub alias: String,
    pub session_key: String,
    pub email_or_identifier: Option<String>,
    pub organization_id: Option<String>,
    pub plan_label: Option<String>,
    pub monthly_subscription_usd: Option<f64>,
}

#[derive(Debug, Deserialize)]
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
fn get_pricing_catalog(services: State<'_, AppServices>) -> PricingCatalog {
    (*services.pricing_catalog).clone()
}

#[tauri::command]
async fn get_local_token_analytics(
    services: State<'_, AppServices>,
    month_key: Option<String>,
) -> Result<LocalTokenAnalytics, String> {
    let home = resolve_user_home_dir().map_err(|e| e.to_string())?;
    let storage = Arc::clone(&services.storage);
    let catalog = Arc::clone(&services.pricing_catalog);
    let scan_lock = Arc::clone(&services.token_scan_lock);

    tokio::task::spawn_blocking(move || {
        let today_local = Local::now().date_naive();
        let usage = {
            let mut cache_guard = scan_lock
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(cached) = cache_guard.as_ref() {
                if cached.today_local == today_local
                    && cached.scanned_at.elapsed() < TOKEN_SCAN_CACHE_TTL
                {
                    cached.usage.clone()
                } else {
                    let fresh =
                        scan_and_aggregate_local_tokens(&home, storage.base_dir(), today_local)
                            .map_err(|e| e.to_string())?;
                    *cache_guard = Some(CachedTokenScan {
                        scanned_at: Instant::now(),
                        today_local,
                        usage: fresh.clone(),
                    });
                    fresh
                }
            } else {
                let fresh =
                    scan_and_aggregate_local_tokens(&home, storage.base_dir(), today_local)
                        .map_err(|e| e.to_string())?;
                *cache_guard = Some(CachedTokenScan {
                    scanned_at: Instant::now(),
                    today_local,
                    usage: fresh.clone(),
                });
                fresh
            }
        };
        let state = storage.get_state_snapshot();
        Ok(build_local_token_analytics(
            usage,
            &state.accounts,
            &state.settings,
            &catalog,
            month_key.as_deref(),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn list_accounts(services: State<'_, AppServices>) -> Vec<ProviderAccount> {
    services.storage.list_accounts()
}

#[tauri::command]
fn detect_local_cli_credentials() -> Result<DetectedCliCredentials, String> {
    let home = resolve_user_home_dir().map_err(|e| e.to_string())?;
    Ok(detect_cli_credentials_in(&home))
}

#[tauri::command]
fn detect_antigravity() -> Result<AntigravityDetection, String> {
    let home = resolve_user_home_dir().map_err(|e| e.to_string())?;
    Ok(detect_antigravity_in_home(&home))
}

#[tauri::command]
async fn connect_antigravity_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    alias: Option<String>,
) -> Result<ProviderAccount, String> {
    let chosen_alias = alias
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Antigravity")
        .to_string();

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
            acct.alias = chosen_alias;
            acct.enabled = true;
            acct.auth_status = AuthStatus::Active;
            acct.backoff_until = None;
            acct
        }
        None => ProviderAccount {
            account_id: Uuid::new_v4().to_string(),
            provider: ProviderType::Gemini,
            alias: chosen_alias,
            email_or_identifier: None,
            organization_id: None,
            auth_method: AuthMethod::AntigravityLocal,
            plan_label: Some("Google AI Pro".to_string()),
            monthly_subscription_usd: 20.0,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: Utc::now().to_rfc3339(),
            last_success_at: None,
            backoff_until: None,
        },
    };

    let saved = services
        .storage
        .upsert_account(account)
        .map_err(|e| e.to_string())?;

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

    refresh_tray_from_state(&app, &refreshed_state);
    let _ = app.emit("usagepulse://accounts-updated", &final_acct);
    let _ = app.emit("usagepulse://quotas-updated", &refreshed_state);
    Ok(final_acct)
}

#[tauri::command]
fn import_claude_cli_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    alias: String,
) -> Result<ProviderAccount, String> {
    let home = resolve_user_home_dir().map_err(|e| e.to_string())?;
    let acct =
        import_claude_cli_from_home(&home, &alias, &services.storage, services.vault.as_ref())
            .map_err(|e| e.to_string())?;
    let _ = app.emit("usagepulse://accounts-updated", &acct);
    Ok(acct)
}

#[tauri::command]
fn import_gemini_cli_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    alias: String,
) -> Result<ProviderAccount, String> {
    let home = resolve_user_home_dir().map_err(|e| e.to_string())?;
    let acct =
        import_gemini_cli_from_home(&home, &alias, &services.storage).map_err(|e| e.to_string())?;
    let _ = app.emit("usagepulse://accounts-updated", &acct);
    Ok(acct)
}

#[tauri::command]
fn open_claude_webview_login(
    app: AppHandle,
    services: State<'_, AppServices>,
    alias: String,
) -> Result<(), String> {
    launch_claude_webview_login(
        app,
        alias,
        Arc::clone(&services.storage),
        Arc::clone(&services.vault),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn refresh_all_quotas(
    app: AppHandle,
    services: State<'_, AppServices>,
) -> Result<PersistedState, String> {
    services
        .scheduler
        .poll_all_due(true, services.storage.as_ref(), services.vault.as_ref())
        .await;
    let state = services.storage.get_state_snapshot();
    refresh_tray_from_state(&app, &state);
    let _ = app.emit("usagepulse://quotas-updated", &state);
    Ok(state)
}

#[tauri::command]
async fn refresh_account_quota(
    app: AppHandle,
    services: State<'_, AppServices>,
    account_id: String,
) -> Result<Option<AccountQuotaSnapshot>, String> {
    let account = services
        .storage
        .list_accounts()
        .into_iter()
        .find(|a| a.account_id == account_id)
        .ok_or_else(|| format!("Account `{account_id}` not found"))?;
    let snap = services
        .scheduler
        .poll_account(
            account,
            true,
            services.storage.as_ref(),
            services.vault.as_ref(),
        )
        .await;
    let next_state = services.storage.get_state_snapshot();
    refresh_tray_from_state(&app, &next_state);
    let _ = app.emit("usagepulse://quotas-updated", next_state);
    Ok(snap)
}

#[tauri::command]
fn add_claude_session_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    input: AddClaudeSessionInput,
) -> Result<ProviderAccount, String> {
    let trimmed_key = input.session_key.trim();
    if trimmed_key.is_empty() {
        return Err("sessionKey cannot be empty".to_string());
    }
    let alias = if input.alias.trim().is_empty() {
        "Personal".to_string()
    } else {
        input.alias.trim().to_string()
    };

    let account_id = Uuid::new_v4().to_string();
    let creds = AccountCredentials::ClaudeWebSession {
        session_key: trimmed_key.to_string(),
    };
    services
        .vault
        .put_credentials(ProviderType::Claude, &account_id, &creds)
        .map_err(|e| e.to_string())?;

    let account = ProviderAccount {
        account_id,
        provider: ProviderType::Claude,
        alias,
        email_or_identifier: input.email_or_identifier,
        organization_id: input.organization_id,
        auth_method: AuthMethod::WebSession,
        plan_label: input.plan_label.or_else(|| Some("Claude Pro".to_string())),
        monthly_subscription_usd: input.monthly_subscription_usd.unwrap_or(20.0),
        enabled: true,
        auth_status: AuthStatus::Active,
        created_at: Utc::now().to_rfc3339(),
        last_success_at: None,
        backoff_until: None,
    };

    let saved = services
        .storage
        .upsert_account(account)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("usagepulse://accounts-updated", &saved);
    Ok(saved)
}

#[tauri::command]
fn update_account_metadata(
    app: AppHandle,
    services: State<'_, AppServices>,
    input: UpdateAccountMetadataInput,
) -> Result<ProviderAccount, String> {
    let existing = services
        .storage
        .list_accounts()
        .into_iter()
        .find(|a| a.account_id == input.account_id)
        .ok_or_else(|| format!("Account `{}` not found", input.account_id))?;

    let updated = ProviderAccount {
        alias: if input.alias.trim().is_empty() {
            existing.alias
        } else {
            input.alias.trim().to_string()
        },
        plan_label: input.plan_label,
        monthly_subscription_usd: input.monthly_subscription_usd.max(0.0),
        enabled: input.enabled,
        organization_id: input.organization_id.or(existing.organization_id),
        ..existing
    };

    let saved = services
        .storage
        .upsert_account(updated)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("usagepulse://accounts-updated", &saved);
    Ok(saved)
}

#[tauri::command]
fn delete_account(
    app: AppHandle,
    services: State<'_, AppServices>,
    account_id: String,
) -> Result<bool, String> {
    if let Some(existing) = services
        .storage
        .list_accounts()
        .into_iter()
        .find(|a| a.account_id == account_id)
    {
        services
            .vault
            .delete_credentials(existing.provider, &account_id)
            .map_err(|e| e.to_string())?;
    }
    let removed = services
        .storage
        .remove_account(&account_id)
        .map_err(|e| e.to_string())?;
    let next_state = services.storage.get_state_snapshot();
    refresh_tray_from_state(&app, &next_state);
    let _ = app.emit("usagepulse://quotas-updated", next_state);
    Ok(removed)
}

#[tauri::command]
fn save_app_settings(
    app: AppHandle,
    services: State<'_, AppServices>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let saved = services
        .storage
        .update_settings(settings)
        .map_err(|e| e.to_string())?;
    apply_widget_window_state(&app, &saved);
    refresh_tray_from_state(&app, &services.storage.get_state_snapshot());
    let _ = app.emit("usagepulse://settings-updated", &saved);
    Ok(saved)
}

#[tauri::command]
fn set_widget_click_through(
    app: AppHandle,
    services: State<'_, AppServices>,
    enabled: bool,
) -> Result<AppSettings, String> {
    set_click_through_state(&app, services.storage.as_ref(), enabled)
}

#[tauri::command]
fn set_widget_expanded(
    app: AppHandle,
    services: State<'_, AppServices>,
    expanded: bool,
) -> Result<AppSettings, String> {
    set_expanded_state(&app, services.storage.as_ref(), expanded)
}

#[tauri::command]
fn save_widget_size(
    app: AppHandle,
    services: State<'_, AppServices>,
    width: f64,
    height: f64,
) -> Result<AppSettings, String> {
    let saved = services
        .storage
        .update_widget_size(width, height)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("usagepulse://settings-updated", &saved);
    Ok(saved)
}

#[tauri::command]
fn open_dashboard_window(app: AppHandle) {
    show_and_focus_dashboard(&app);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let storage = Arc::new(
        AppStorage::from_default_appdata().expect("failed to initialize %APPDATA% storage"),
    );
    let vault: Arc<dyn CredentialVault> = Arc::new(OsKeyringVault::new());
    let scheduler = Arc::new(QuotaScheduler::new());
    let pricing_catalog = Arc::new(load_embedded_pricing_catalog());

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppServices {
            storage: Arc::clone(&storage),
            vault: Arc::clone(&vault),
            scheduler: Arc::clone(&scheduler),
            pricing_catalog,
            token_scan_lock: Arc::new(Mutex::new(None)),
        })
        .on_window_event(|window, event| {
            if window.label() == "dashboard" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let svc = app.state::<AppServices>();
            let initial_settings = svc.storage.get_state_snapshot().settings;
            apply_widget_window_state(&handle, &initial_settings);
            register_click_through_hotkey(&handle, Arc::clone(&svc.storage));
            setup_system_tray(
                &handle,
                Arc::clone(&svc.storage),
                Arc::clone(&svc.vault),
                Arc::clone(&svc.scheduler),
            )?;
            spawn_background_polling_loop(
                handle,
                Arc::clone(&svc.scheduler),
                Arc::clone(&svc.storage),
                Arc::clone(&svc.vault),
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_persisted_state,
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
            delete_account,
            save_app_settings,
            set_widget_click_through,
            set_widget_expanded,
            save_widget_size,
            open_dashboard_window
        ])
        .run(tauri::generate_context!())
        .expect("error while running UsagePulse Windows application");
}
