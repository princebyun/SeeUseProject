pub mod auth;
pub mod models;
pub mod storage;
pub mod vault;

use auth::{
    detect_cli_credentials_in, import_claude_cli_from_home, import_gemini_cli_from_home,
    launch_claude_webview_login, resolve_user_home_dir, run_gemini_loopback_pkce_login,
    DetectedCliCredentials,
};
use chrono::Utc;
use models::{
    AppSettings, AuthMethod, AuthStatus, PersistedState, ProviderAccount, ProviderType,
};
use serde::Deserialize;
use std::sync::Arc;
use storage::AppStorage;
use tauri::{AppHandle, State};
use uuid::Uuid;
use vault::{AccountCredentials, CredentialVault, OsKeyringVault};

pub struct AppServices {
    pub storage: Arc<AppStorage>,
    pub vault: Arc<dyn CredentialVault>,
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
fn list_accounts(services: State<'_, AppServices>) -> Vec<ProviderAccount> {
    services.storage.list_accounts()
}

#[tauri::command]
fn detect_local_cli_credentials() -> Result<DetectedCliCredentials, String> {
    let home = resolve_user_home_dir().map_err(|e| e.to_string())?;
    Ok(detect_cli_credentials_in(&home))
}

#[tauri::command]
fn import_claude_cli_account(
    services: State<'_, AppServices>,
    alias: String,
) -> Result<ProviderAccount, String> {
    let home = resolve_user_home_dir().map_err(|e| e.to_string())?;
    import_claude_cli_from_home(&home, &alias, &services.storage, services.vault.as_ref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn import_gemini_cli_account(
    services: State<'_, AppServices>,
    alias: String,
) -> Result<ProviderAccount, String> {
    let home = resolve_user_home_dir().map_err(|e| e.to_string())?;
    import_gemini_cli_from_home(&home, &alias, &services.storage, services.vault.as_ref())
        .map_err(|e| e.to_string())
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
async fn start_gemini_pkce_login(
    services: State<'_, AppServices>,
    alias: String,
    client_id: Option<String>,
    client_secret: Option<String>,
) -> Result<ProviderAccount, String> {
    run_gemini_loopback_pkce_login(
        alias,
        client_id,
        client_secret,
        Arc::clone(&services.storage),
        Arc::clone(&services.vault),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn add_claude_session_account(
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

    services
        .storage
        .upsert_account(account)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_account_metadata(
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

    services
        .storage
        .upsert_account(updated)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_account(services: State<'_, AppServices>, account_id: String) -> Result<bool, String> {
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
    services
        .storage
        .remove_account(&account_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_app_settings(
    services: State<'_, AppServices>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    services
        .storage
        .update_settings(settings)
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let storage = Arc::new(
        AppStorage::from_default_appdata().expect("failed to initialize %APPDATA% storage"),
    );
    let vault: Arc<dyn CredentialVault> = Arc::new(OsKeyringVault::new());

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppServices { storage, vault })
        .invoke_handler(tauri::generate_handler![
            get_persisted_state,
            list_accounts,
            detect_local_cli_credentials,
            import_claude_cli_account,
            import_gemini_cli_account,
            open_claude_webview_login,
            start_gemini_pkce_login,
            add_claude_session_account,
            update_account_metadata,
            delete_account,
            save_app_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running UsagePulse Windows application");
}
