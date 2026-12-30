use crate::models::{normalize_alias, AuthMethod, AuthStatus, ProviderAccount, ProviderType};
use crate::native_dialog;
use crate::providers::cli_creds::{load_claude_cli, load_gemini_cli, CliCredsLoadError};
use crate::storage::AppStorage;
use crate::tokens::pricing::{
    embedded_pricing_catalog, PRESET_CLAUDE_MAX_20X, PRESET_CLAUDE_MAX_5X, PRESET_CLAUDE_PENDING,
    PRESET_CLAUDE_PRO, PRESET_CLAUDE_TEAM, PRESET_GEMINI_AI_PRO,
};
use crate::vault::{AccountCredentials, CredentialVault};
use crate::{AddClaudeSessionInput, AppServices};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use thiserror::Error;
use url::Url;
use uuid::Uuid;

const MIN_SESSION_KEY_CHARS: usize = 20;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("home directory could not be resolved")]
    MissingHomeDir,
    #[error("CLI credential file not found at `{0}`")]
    CliFileNotFound(String),
    #[error("invalid credential file format: {0}")]
    InvalidFormat(String),
    #[error("sessionKey 형식이 아닙니다. claude.ai 쿠키에서 sk-ant-로 시작하는 값을 붙여 넣어 주세요.")]
    SessionKeyFormat,
    #[error("storage error: {0}")]
    Storage(String),
    #[error("vault error: {0}")]
    Vault(String),
    #[error("login window error: {0}")]
    LoginWindow(String),
    #[error("이미 열려 있는 Claude 로그인 창이 있습니다. 그 창에서 로그인을 마치거나 창을 닫은 뒤 다시 시도해 주세요.")]
    LoginWindowAlreadyOpen,
}

/// Window label prefix of the isolated Claude login WebView (also listed in `capabilities`).
const CLAUDE_LOGIN_LABEL_PREFIX: &str = "claude-login-";
/// Serializes "is a login window open?" + window creation across concurrent commands.
static LOGIN_WINDOW_LOCK: Mutex<()> = Mutex::new(());

/// Directory name prefix (in `%TEMP%`) of the throwaway WebView2 profile of one login window.
const LOGIN_PROFILE_DIR_PREFIX: &str = "usagepulse-claude-";

fn is_login_profile_dir_name(name: &str) -> bool {
    name.strip_prefix(LOGIN_PROFILE_DIR_PREFIX)
        .is_some_and(|id| Uuid::parse_str(id).is_ok())
}

/// Deletes login profiles that an earlier run could not remove (crash, or WebView2 still holding
/// them). Call only at startup, before a login window can exist. Returns how many were deleted.
pub fn sweep_leftover_login_profiles(temp_dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(temp_dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_dir())
                && is_login_profile_dir_name(&entry.file_name().to_string_lossy())
        })
        .filter(|entry| std::fs::remove_dir_all(entry.path()).is_ok())
        .count()
}

/// Deletes the profile of a closed login window. The WebView2 processes keep files open for a
/// moment after the window is gone; whatever still remains is left to the next startup sweep.
async fn remove_login_profile(profile_dir: PathBuf) {
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        match tokio::fs::remove_dir_all(&profile_dir).await {
            Ok(()) => return,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => {}
        }
    }
}

/// Label of the login window that is already open, if any.
fn find_open_login_label<'a>(labels: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    labels
        .into_iter()
        .find(|label| label.starts_with(CLAUDE_LOGIN_LABEL_PREFIX))
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DetectedCliCredentials {
    pub claude_cli_found: bool,
    pub claude_subscription_type: Option<String>,
    pub claude_rate_limit_tier: Option<String>,
    pub gemini_cli_found: bool,
}

pub fn resolve_user_home_dir() -> Result<PathBuf, AuthError> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .ok_or(AuthError::MissingHomeDir)
}

pub fn detect_cli_credentials_in(home_dir: &Path) -> DetectedCliCredentials {
    let mut claude_cli_found = false;
    let mut claude_subscription_type = None;
    let mut claude_rate_limit_tier = None;

    if let Ok(oauth) = load_claude_cli(home_dir) {
        if oauth.trimmed_access_token().is_some() {
            claude_cli_found = true;
            claude_subscription_type = oauth.subscription_type;
            claude_rate_limit_tier = oauth.rate_limit_tier;
        }
    }

    let gemini_cli_found = load_gemini_cli(home_dir)
        .map(|g| g.has_any_token())
        .unwrap_or(false);

    DetectedCliCredentials {
        claude_cli_found,
        claude_subscription_type,
        claude_rate_limit_tier,
        gemini_cli_found,
    }
}

pub fn infer_claude_plan_preset_id(
    subscription_type: Option<&str>,
    rate_limit_tier: Option<&str>,
) -> &'static str {
    let tier_lower = rate_limit_tier.unwrap_or_default().to_ascii_lowercase();
    let sub_lower = subscription_type.unwrap_or_default().to_ascii_lowercase();

    if tier_lower.contains("20x") {
        PRESET_CLAUDE_MAX_20X
    } else if tier_lower.contains("5x") || sub_lower.contains("max") {
        PRESET_CLAUDE_MAX_5X
    } else if sub_lower.contains("team") || tier_lower.contains("team") {
        PRESET_CLAUDE_TEAM
    } else {
        PRESET_CLAUDE_PRO
    }
}

pub fn infer_claude_plan(
    subscription_type: Option<&str>,
    rate_limit_tier: Option<&str>,
) -> (String, f64) {
    let preset_id = infer_claude_plan_preset_id(subscription_type, rate_limit_tier);
    embedded_pricing_catalog().preset_label_and_usd(preset_id)
}

fn map_cli_load_err(err: CliCredsLoadError) -> AuthError {
    match err {
        CliCredsLoadError::NotFound(path) => AuthError::CliFileNotFound(path.display().to_string()),
        CliCredsLoadError::Invalid(msg) => AuthError::InvalidFormat(msg),
    }
}

/// Returns the account already connected to this CLI login file, switched back on. The file holds a
/// single login, so a second account would only poll the same source twice. Alias, plan and a running
/// `429` wait are kept.
fn reuse_cli_account(
    provider: ProviderType,
    storage: &AppStorage,
) -> Result<Option<ProviderAccount>, AuthError> {
    let connected = storage
        .list_accounts()
        .into_iter()
        .find(|a| a.provider == provider && a.auth_method == AuthMethod::CliOauth);
    match connected {
        Some(account) => storage
            .update_account(&account.account_id, |existing| existing.enabled = true)
            .map_err(|e| AuthError::Storage(e.to_string())),
        None => Ok(None),
    }
}

/// Connects a read-only Claude CLI account backed directly by `%USERPROFILE%\.claude\.credentials.json`.
/// Never copies tokens into Windows Credential Manager and never refreshes OAuth tokens
/// (refreshing rotates Claude Code's refresh token and logs the CLI out).
pub fn import_claude_cli_from_home(
    home_dir: &Path,
    alias: &str,
    storage: &AppStorage,
) -> Result<ProviderAccount, AuthError> {
    let oauth = load_claude_cli(home_dir).map_err(map_cli_load_err)?;
    if oauth.trimmed_access_token().is_none() {
        return Err(AuthError::InvalidFormat(
            "empty `accessToken` in .credentials.json".to_string(),
        ));
    }

    if let Some(connected) = reuse_cli_account(ProviderType::Claude, storage)? {
        return Ok(connected);
    }

    let (plan_label, monthly_usd) = infer_claude_plan(
        oauth.subscription_type.as_deref(),
        oauth.rate_limit_tier.as_deref(),
    );

    let normalized_alias = normalize_alias(alias, "Claude CLI");

    let account = ProviderAccount::new_active(
        Uuid::new_v4().to_string(),
        ProviderType::Claude,
        normalized_alias,
        Some("~/.claude/.credentials.json (읽기 전용)".to_string()),
        None,
        AuthMethod::CliOauth,
        Some(plan_label),
        monthly_usd,
    );

    storage
        .upsert_account(account)
        .map_err(|e| AuthError::Storage(e.to_string()))
}

/// Connects a read-only Gemini CLI account backed directly by `%USERPROFILE%\.gemini\oauth_creds.json`.
/// Never copies tokens into Windows Credential Manager and never refreshes OAuth tokens.
pub fn import_gemini_cli_from_home(
    home_dir: &Path,
    alias: &str,
    storage: &AppStorage,
) -> Result<ProviderAccount, AuthError> {
    let parsed = load_gemini_cli(home_dir).map_err(map_cli_load_err)?;
    if !parsed.has_any_token() {
        return Err(AuthError::InvalidFormat(
            "oauth_creds.json contains neither access_token nor refresh_token".to_string(),
        ));
    }

    if let Some(connected) = reuse_cli_account(ProviderType::Gemini, storage)? {
        return Ok(connected);
    }

    let normalized_alias = normalize_alias(alias, "Gemini CLI");
    let (plan_label, monthly_usd) =
        embedded_pricing_catalog().preset_label_and_usd(PRESET_GEMINI_AI_PRO);

    let account = ProviderAccount::new_active(
        Uuid::new_v4().to_string(),
        ProviderType::Gemini,
        normalized_alias,
        Some("~/.gemini/oauth_creds.json (읽기 전용)".to_string()),
        None,
        AuthMethod::CliOauth,
        Some(plan_label),
        monthly_usd,
    );

    storage
        .upsert_account(account)
        .map_err(|e| AuthError::Storage(e.to_string()))
}

/// Reads a `sessionKey` typed or pasted by the user: the value itself or a whole `Cookie` header
/// (`PROVIDER_SPECS.md` §1.1). Refuses anything that could not be sent as this cookie.
pub fn parse_typed_session_key(raw: &str) -> Result<String, AuthError> {
    let value = raw
        .split(';')
        .find_map(|cookie| cookie.trim().strip_prefix("sessionKey="))
        .unwrap_or(raw)
        .trim();
    let is_cookie_value = value
        .bytes()
        .all(|b| b.is_ascii_graphic() && !b"\",;\\".contains(&b));
    if value.starts_with("sk-ant-") && value.len() >= MIN_SESSION_KEY_CHARS && is_cookie_value {
        Ok(value.to_string())
    } else {
        Err(AuthError::SessionKeyFormat)
    }
}

/// Shared registration helper for Claude `web_session` accounts (used by both WebView login and
/// manual `sessionKey` entry). Without a chosen plan the account starts with the placeholder plan,
/// which the first successful poll replaces with the detected one. Stores the secret in the vault and cleans it up if storage upsert fails.
///
/// With `account_id` the session replaces the one of that account (`다시 로그인`): its alias, plan and
/// alert history stay. An unknown id (account deleted meanwhile) registers a new account.
pub fn register_claude_web_session(
    input: AddClaudeSessionInput,
    storage: &AppStorage,
    vault: &dyn CredentialVault,
) -> Result<ProviderAccount, AuthError> {
    let trimmed_key = input.session_key.trim();
    if trimmed_key.is_empty() {
        return Err(AuthError::InvalidFormat(
            "sessionKey cannot be empty".to_string(),
        ));
    }

    let creds = AccountCredentials::ClaudeWebSession {
        session_key: trimmed_key.to_string(),
    };

    let relogin_target = input
        .account_id
        .as_deref()
        .and_then(|id| storage.find_account(id))
        .filter(|a| a.provider == ProviderType::Claude && a.auth_method == AuthMethod::WebSession);
    if let Some(target) = relogin_target {
        vault
            .put_credentials(ProviderType::Claude, &target.account_id, &creds)
            .map_err(|e| AuthError::Vault(e.to_string()))?;
        return storage
            .update_account(&target.account_id, |existing| {
                existing.auth_status = AuthStatus::Active;
                existing.backoff_until = None;
                // The user may have signed in with another login: find the organization again.
                existing.organization_id = None;
            })
            .map_err(|e| AuthError::Storage(e.to_string()))?
            .ok_or_else(|| {
                let _ = vault.delete_credentials(ProviderType::Claude, &target.account_id);
                AuthError::Storage("로그인하는 동안 계정이 삭제되었습니다.".to_string())
            });
    }

    let account_id = Uuid::new_v4().to_string();
    vault
        .put_credentials(ProviderType::Claude, &account_id, &creds)
        .map_err(|e| AuthError::Vault(e.to_string()))?;

    let (default_label, default_usd) =
        embedded_pricing_catalog().preset_label_and_usd(PRESET_CLAUDE_PENDING);
    let account = ProviderAccount::new_active(
        account_id.clone(),
        ProviderType::Claude,
        normalize_alias(&input.alias, "Personal"),
        input.email_or_identifier,
        input.organization_id,
        AuthMethod::WebSession,
        input.plan_label.or(Some(default_label)),
        input.monthly_subscription_usd.unwrap_or(default_usd),
    );

    match storage.upsert_account(account) {
        Ok(saved) => Ok(saved),
        Err(err) => {
            let _ = vault.delete_credentials(ProviderType::Claude, &account_id);
            Err(AuthError::Storage(err.to_string()))
        }
    }
}

/// Resolves an optional user-selected Claude subscription preset id into `(plan_label, monthly_usd)`
/// for WebView login registration (WC-2). Ignores non-Claude, placeholder, or unknown preset ids so
/// `PRESET_CLAUDE_PENDING` still kicks in for auto-discovery.
pub fn resolve_claude_preset_selection(preset_id: Option<&str>) -> (Option<String>, Option<f64>) {
    let Some(id) = preset_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, None);
    };
    let catalog = embedded_pricing_catalog();
    match catalog.preset(id) {
        Some(p) if p.provider == ProviderType::Claude && !p.is_placeholder => {
            (Some(p.label.clone()), Some(p.monthly_usd))
        }
        _ => (None, None),
    }
}

/// Sign-in popups must use an encrypted connection; other schemes could start external programs.
fn is_allowed_login_popup(url: &Url) -> bool {
    url.scheme() == "https"
}

/// Spawns an isolated Tauri WebView window pointed at `https://claude.ai/login`,
/// watches cookies for `sessionKey`, encrypts it into the OS Credential Manager,
/// and emits `usagepulse://accounts-updated`.
///
/// Never call this on the main thread (synchronous command, menu or window event handler): WebView2
/// deadlocks there. Only one login window may be open; a second request focuses it instead.
pub fn launch_claude_webview_login(
    app: AppHandle,
    alias: String,
    plan_preset_id: Option<String>,
    relogin_account_id: Option<String>,
) -> Result<(), AuthError> {
    let _creating = LOGIN_WINDOW_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let open_windows = app.webview_windows();
    if let Some(open_label) = find_open_login_label(open_windows.keys().map(String::as_str)) {
        if let Some(existing) = open_windows.get(open_label) {
            let _ = existing.unminimize();
            let _ = existing.set_focus();
        }
        return Err(AuthError::LoginWindowAlreadyOpen);
    }

    let session_uuid = Uuid::new_v4();
    let label = format!(
        "{CLAUDE_LOGIN_LABEL_PREFIX}{}",
        &session_uuid.to_string()[..8]
    );
    let profile_dir = std::env::temp_dir().join(format!("{LOGIN_PROFILE_DIR_PREFIX}{session_uuid}"));
    let (selected_plan_label, selected_monthly_usd) =
        resolve_claude_preset_selection(plan_preset_id.as_deref());

    let target_url: Url = "https://claude.ai/login"
        .parse()
        .map_err(|e: url::ParseError| AuthError::LoginWindow(e.to_string()))?;

    let login_window = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(target_url))
        .title(format!(
            "Claude 로그인 — {}",
            normalize_alias(&alias, "Personal")
        ))
        .inner_size(520.0, 720.0)
        // InPrivate keeps the session cookie in memory; the own directory isolates it from the
        // app's profile and is deleted when the window closes.
        .incognito(true)
        .data_directory(profile_dir.clone())
        // Without a handler every popup is silently blocked, and with it "Continue with Google".
        // `Allow` keeps the popup in this window's isolated profile, without access to the app.
        .on_new_window(|url, _features| {
            if is_allowed_login_popup(&url) {
                NewWindowResponse::Allow
            } else {
                NewWindowResponse::Deny
            }
        })
        .center()
        .build()
        .map_err(|e| AuthError::LoginWindow(e.to_string()))?;

    tauri::async_runtime::spawn(async move {
        let claude_root: Url = "https://claude.ai/".parse().expect("valid static URL");
        // Watch as long as the window is open: signing in with e-mail codes can take a while.
        while app.get_webview_window(&label).is_some() {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let Ok(cookies) = login_window.cookies_for_url(claude_root.clone()) else {
                continue;
            };
            if let Some(session_cookie) = cookies
                .into_iter()
                .find(|c| c.name() == "sessionKey" && !c.value().trim().is_empty())
            {
                let services = app.state::<AppServices>();
                let input = AddClaudeSessionInput {
                    account_id: relogin_account_id.clone(),
                    alias: alias.clone(),
                    session_key: session_cookie.value().to_string(),
                    email_or_identifier: Some("claude.ai Web Session".to_string()),
                    organization_id: None,
                    plan_label: selected_plan_label.clone(),
                    monthly_subscription_usd: selected_monthly_usd,
                };
                match register_claude_web_session(
                    input,
                    services.storage.as_ref(),
                    services.vault.as_ref(),
                ) {
                    Ok(saved) => services.on_session_registered(&app, &saved),
                    Err(err) => native_dialog::show_warning_in_background(format!(
                        "Claude 계정을 저장하지 못했습니다. 다시 로그인해 주세요.\n\n{err}"
                    )),
                }
                let _ = login_window.close();
                break;
            }
        }
        remove_login_profile(profile_dir).await;
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{write_claude_creds, write_gemini_creds};
    use crate::vault::{InMemoryVault, VaultError};
    use std::fs;
    use tempfile::tempdir;

    /// Same cases as `typedSessionKeyMustLookLikeTheCookie` on Android.
    #[test]
    fn typed_session_key_must_look_like_the_cookie() {
        let key = "sk-ant-sid01-testVALUE_99";
        for raw in [
            key.to_string(),
            format!("  {key}\n"),
            format!("sessionKey={key}"),
            format!("a=1; sessionKey={key}; b=2"),
        ] {
            assert_eq!(parse_typed_session_key(&raw).unwrap(), key, "{raw}");
        }
        for raw in [
            String::new(),
            "sk-ant-".to_string(),
            "user@example.com and more".to_string(),
            format!("\"{key}\""),
            format!("{key} x"),
            format!("{key}가"),
        ] {
            assert!(parse_typed_session_key(&raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn detects_and_imports_mock_claude_and_read_only_gemini_cli_credentials() {
        let fake_home = tempdir().expect("fake home");
        write_claude_creds(
            fake_home.path(),
            "mock-claude-oat-token",
            1_890_000_000_000,
            Some("max"),
            Some("default_claude_max_5x"),
        );
        write_gemini_creds(fake_home.path(), "mock-gemini-access", 1_890_000_000_000);

        let detected = detect_cli_credentials_in(fake_home.path());
        assert!(detected.claude_cli_found);
        assert_eq!(detected.claude_subscription_type.as_deref(), Some("max"));
        assert!(detected.gemini_cli_found);

        let appdata = tempdir().expect("appdata");
        let storage = AppStorage::with_base_dir(appdata.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();

        let claude_acct =
            import_claude_cli_from_home(fake_home.path(), "Work Claude", &storage).unwrap();
        assert_eq!(claude_acct.alias, "Work Claude");
        assert_eq!(claude_acct.plan_label.as_deref(), Some("Claude Max (5x)"));
        assert_eq!(claude_acct.monthly_subscription_usd, 100.0);

        // Claude CLI import is strictly read-only and NEVER copies tokens into the vault (D8).
        assert!(matches!(
            vault.get_credentials(ProviderType::Claude, &claude_acct.account_id),
            Err(VaultError::NotFound(_))
        ));

        let gemini_acct =
            import_gemini_cli_from_home(fake_home.path(), "Personal Gemini", &storage).unwrap();
        assert_eq!(gemini_acct.alias, "Personal Gemini");
        assert_eq!(gemini_acct.auth_method, AuthMethod::CliOauth);
        assert_eq!(storage.list_accounts().len(), 2);

        // Gemini CLI import is strictly read-only and NEVER copies tokens into the vault.
        assert!(matches!(
            vault.get_credentials(ProviderType::Gemini, &gemini_acct.account_id),
            Err(VaultError::NotFound(_))
        ));

        // Verify secrets are not leaked in storage JSON
        let accounts_raw = fs::read_to_string(appdata.path().join("accounts.json")).unwrap();
        assert!(!accounts_raw.contains("mock-claude-oat-token"));
        assert!(!accounts_raw.contains("mock-gemini-access"));
    }

    #[test]
    fn connecting_the_same_cli_login_again_reuses_its_account() {
        let home = tempdir().unwrap();
        write_claude_creds(home.path(), "tok", 1_890_000_000_000, Some("pro"), None);
        write_gemini_creds(home.path(), "tok", 1_890_000_000_000);
        let appdata = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(appdata.path().to_path_buf()).unwrap();

        type Import = fn(&Path, &str, &AppStorage) -> Result<ProviderAccount, AuthError>;
        for import in [
            import_claude_cli_from_home as Import,
            import_gemini_cli_from_home as Import,
        ] {
            let first = import(home.path(), "Mine", &storage).unwrap();
            storage
                .update_account(&first.account_id, |a| {
                    a.enabled = false;
                    a.backoff_until = Some("2030-01-01T00:00:00Z".to_string());
                })
                .unwrap();
            let again = import(home.path(), "CLI", &storage).unwrap();
            assert_eq!(again.account_id, first.account_id);
            assert_eq!(again.alias, "Mine");
            assert!(again.enabled);
            assert!(again.backoff_until.is_some());
        }
        assert_eq!(storage.list_accounts().len(), 2);
    }

    #[test]
    fn relogin_replaces_the_session_of_the_same_account() {
        let appdata = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(appdata.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let register = |account_id: Option<&str>, key: &str| {
            register_claude_web_session(
                AddClaudeSessionInput {
                    account_id: account_id.map(str::to_string),
                    alias: "Typed".to_string(),
                    session_key: key.to_string(),
                    email_or_identifier: None,
                    organization_id: None,
                    plan_label: None,
                    monthly_subscription_usd: None,
                },
                &storage,
                &vault,
            )
        };

        let first = register(None, "old-key").unwrap();
        assert_eq!(first.plan_label.as_deref(), Some("Claude Pro / Max"));
        storage
            .update_account(&first.account_id, |a| {
                a.alias = "Work".to_string();
                a.plan_label = Some("Claude Team".to_string());
                a.organization_id = Some("old-org".to_string());
                a.auth_status = AuthStatus::AuthExpired;
            })
            .unwrap();

        let renewed = register(Some(&first.account_id), " new-key ").unwrap();
        assert_eq!(renewed.account_id, first.account_id);
        assert_eq!(renewed.alias, "Work");
        assert_eq!(renewed.plan_label.as_deref(), Some("Claude Team"));
        assert_eq!(renewed.auth_status, AuthStatus::Active);
        assert_eq!(renewed.organization_id, None);
        assert_eq!(storage.list_accounts().len(), 1);
        match vault
            .get_credentials(ProviderType::Claude, &first.account_id)
            .unwrap()
        {
            AccountCredentials::ClaudeWebSession { session_key } => {
                assert_eq!(session_key, "new-key")
            }
            other => panic!("unexpected credentials: {other:?}"),
        }

        // The account was deleted while the login window was open: registered as a new one.
        let fresh = register(Some("deleted-account"), "key").unwrap();
        assert_ne!(fresh.account_id, "deleted-account");
        assert_eq!(storage.list_accounts().len(), 2);
    }

    #[test]
    fn resolves_only_non_placeholder_claude_presets_for_webview_login() {
        assert_eq!(
            resolve_claude_preset_selection(Some("claude_max_5x")),
            (Some("Claude Max (5x)".to_string()), Some(100.0))
        );
        assert_eq!(
            resolve_claude_preset_selection(Some("claude_team")),
            (Some("Claude Team".to_string()), Some(30.0))
        );
        // Gemini presets, placeholders, and unknown ids fall back to auto-discovery.
        assert_eq!(resolve_claude_preset_selection(Some("gemini_ai_pro")), (None, None));
        assert_eq!(resolve_claude_preset_selection(Some("claude_pending")), (None, None));
        assert_eq!(resolve_claude_preset_selection(Some("unknown")), (None, None));
        assert_eq!(resolve_claude_preset_selection(None), (None, None));
    }

    #[test]
    fn sweep_deletes_only_login_profile_directories() {
        let temp = tempdir().unwrap();
        let profile = temp
            .path()
            .join(format!("{LOGIN_PROFILE_DIR_PREFIX}{}", Uuid::new_v4()));
        fs::create_dir_all(profile.join("EBWebView")).unwrap();
        fs::write(profile.join("EBWebView").join("Local State"), "{}").unwrap();
        let unrelated = ["usagepulse-claude-notes", "usagepulse-backup", "other"];
        for name in unrelated {
            fs::create_dir_all(temp.path().join(name)).unwrap();
        }
        let same_name_file = temp
            .path()
            .join(format!("{LOGIN_PROFILE_DIR_PREFIX}{}", Uuid::new_v4()));
        fs::write(&same_name_file, "file").unwrap();

        assert_eq!(sweep_leftover_login_profiles(temp.path()), 1);
        assert!(!profile.exists());
        assert!(same_name_file.exists());
        for name in unrelated {
            assert!(temp.path().join(name).exists());
        }
        assert_eq!(sweep_leftover_login_profiles(&temp.path().join("missing")), 0);
    }

    #[tokio::test]
    async fn closed_login_profile_is_deleted() {
        let temp = tempdir().unwrap();
        let profile = temp.path().join("profile");
        fs::create_dir_all(profile.join("EBWebView")).unwrap();
        remove_login_profile(profile.clone()).await;
        assert!(!profile.exists());
    }

    #[test]
    fn only_one_login_window_is_detected_by_label_prefix() {
        assert_eq!(
            find_open_login_label(["dashboard", "claude-login-1a2b3c4d", "widget"]),
            Some("claude-login-1a2b3c4d")
        );
        assert_eq!(find_open_login_label(["dashboard", "widget"]), None);
    }

    #[test]
    fn login_popups_are_limited_to_https() {
        let allowed = |raw: &str| is_allowed_login_popup(&raw.parse().unwrap());
        assert!(allowed("https://accounts.google.com/o/oauth2/v2/auth?client_id=x"));
        for blocked in [
            "http://accounts.google.com/",
            "about:blank",
            "file:///C:/Windows/System32/calc.exe",
            "ms-settings:privacy",
            "javascript:alert(1)",
        ] {
            assert!(!allowed(blocked), "{blocked} must stay blocked");
        }
    }

    /// The deadlock itself needs a live WebView2, so guard the rule in source: the command that
    /// creates the login window must be `async`.
    #[test]
    fn login_window_command_is_async() {
        let lib_rs = include_str!("lib.rs");
        assert!(lib_rs.contains("async fn open_claude_webview_login("));
    }
}
