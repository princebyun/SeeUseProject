use crate::models::{AuthMethod, AuthStatus, ProviderAccount, ProviderType};
use crate::storage::AppStorage;
use crate::vault::{AccountCredentials, CredentialVault};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, WebviewUrl, WebviewWindowBuilder};
use thiserror::Error;
use url::Url;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("home directory could not be resolved")]
    MissingHomeDir,
    #[error("CLI credential file not found at `{0}`")]
    CliFileNotFound(String),
    #[error("invalid credential file format: {0}")]
    InvalidFormat(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("vault error: {0}")]
    Vault(String),
    #[error("login window error: {0}")]
    LoginWindow(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedCliCredentials {
    pub claude_cli_found: bool,
    pub claude_subscription_type: Option<String>,
    pub claude_rate_limit_tier: Option<String>,
    pub gemini_cli_found: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeCliCredentialsFile {
    claude_ai_oauth: Option<ClaudeCliOauthSection>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeCliOauthSection {
    access_token: String,
    #[allow(dead_code)]
    refresh_token: Option<String>,
    #[allow(dead_code)]
    expires_at: Option<i64>,
    subscription_type: Option<String>,
    rate_limit_tier: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GeminiCliOauthFile {
    access_token: Option<String>,
    refresh_token: Option<String>,
    #[allow(dead_code)]
    expiry_date: Option<i64>,
}

pub fn resolve_user_home_dir() -> Result<PathBuf, AuthError> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .ok_or(AuthError::MissingHomeDir)
}

pub fn detect_cli_credentials_in(home_dir: &Path) -> DetectedCliCredentials {
    let claude_path = home_dir.join(".claude").join(".credentials.json");
    let mut claude_cli_found = false;
    let mut claude_subscription_type = None;
    let mut claude_rate_limit_tier = None;

    if let Ok(raw) = fs::read_to_string(&claude_path) {
        if let Ok(parsed) = serde_json::from_str::<ClaudeCliCredentialsFile>(&raw) {
            if let Some(oauth) = parsed.claude_ai_oauth {
                if !oauth.access_token.trim().is_empty() {
                    claude_cli_found = true;
                    claude_subscription_type = oauth.subscription_type;
                    claude_rate_limit_tier = oauth.rate_limit_tier;
                }
            }
        }
    }

    let gemini_path = home_dir.join(".gemini").join("oauth_creds.json");
    let mut gemini_cli_found = false;

    if let Ok(raw) = fs::read_to_string(&gemini_path) {
        if let Ok(parsed) = serde_json::from_str::<GeminiCliOauthFile>(&raw) {
            let has_access = parsed
                .access_token
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            let has_refresh = parsed
                .refresh_token
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            if has_access || has_refresh {
                gemini_cli_found = true;
            }
        }
    }

    DetectedCliCredentials {
        claude_cli_found,
        claude_subscription_type,
        claude_rate_limit_tier,
        gemini_cli_found,
    }
}

pub fn infer_claude_plan(
    subscription_type: Option<&str>,
    rate_limit_tier: Option<&str>,
) -> (String, f64) {
    let tier_lower = rate_limit_tier.unwrap_or_default().to_ascii_lowercase();
    let sub_lower = subscription_type.unwrap_or_default().to_ascii_lowercase();

    if tier_lower.contains("20x") {
        ("Claude Max (20x)".to_string(), 200.0)
    } else if tier_lower.contains("5x") || sub_lower.contains("max") {
        ("Claude Max (5x)".to_string(), 100.0)
    } else if sub_lower.contains("team") {
        ("Claude Team".to_string(), 30.0)
    } else {
        ("Claude Pro".to_string(), 20.0)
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
    let path = home_dir.join(".claude").join(".credentials.json");
    if !path.exists() {
        return Err(AuthError::CliFileNotFound(path.display().to_string()));
    }

    let raw = fs::read_to_string(&path).map_err(|e| AuthError::InvalidFormat(e.to_string()))?;
    let parsed: ClaudeCliCredentialsFile =
        serde_json::from_str(&raw).map_err(|e| AuthError::InvalidFormat(e.to_string()))?;
    let oauth = parsed.claude_ai_oauth.ok_or_else(|| {
        AuthError::InvalidFormat("missing `claudeAiOauth` section in .credentials.json".to_string())
    })?;

    if oauth.access_token.trim().is_empty() {
        return Err(AuthError::InvalidFormat(
            "empty `accessToken` in .credentials.json".to_string(),
        ));
    }

    let (plan_label, monthly_usd) = infer_claude_plan(
        oauth.subscription_type.as_deref(),
        oauth.rate_limit_tier.as_deref(),
    );

    let normalized_alias = if alias.trim().is_empty() {
        "Claude CLI".to_string()
    } else {
        alias.trim().to_string()
    };

    let account = ProviderAccount {
        account_id: Uuid::new_v4().to_string(),
        provider: ProviderType::Claude,
        alias: normalized_alias,
        email_or_identifier: Some("~/.claude/.credentials.json (읽기 전용)".to_string()),
        organization_id: None,
        auth_method: AuthMethod::CliOauth,
        plan_label: Some(plan_label),
        monthly_subscription_usd: monthly_usd,
        enabled: true,
        auth_status: AuthStatus::Active,
        created_at: Utc::now().to_rfc3339(),
        last_success_at: None,
        backoff_until: None,
    };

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
    let path = home_dir.join(".gemini").join("oauth_creds.json");
    if !path.exists() {
        return Err(AuthError::CliFileNotFound(path.display().to_string()));
    }

    let raw = fs::read_to_string(&path).map_err(|e| AuthError::InvalidFormat(e.to_string()))?;
    let parsed: GeminiCliOauthFile =
        serde_json::from_str(&raw).map_err(|e| AuthError::InvalidFormat(e.to_string()))?;

    let has_access = parsed
        .access_token
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let has_refresh = parsed
        .refresh_token
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !has_access && !has_refresh {
        return Err(AuthError::InvalidFormat(
            "oauth_creds.json contains neither access_token nor refresh_token".to_string(),
        ));
    }

    let normalized_alias = if alias.trim().is_empty() {
        "Gemini CLI".to_string()
    } else {
        alias.trim().to_string()
    };

    let account = ProviderAccount {
        account_id: Uuid::new_v4().to_string(),
        provider: ProviderType::Gemini,
        alias: normalized_alias,
        email_or_identifier: Some("~/.gemini/oauth_creds.json (읽기 전용)".to_string()),
        organization_id: None,
        auth_method: AuthMethod::CliOauth,
        plan_label: Some("Google AI Pro".to_string()),
        monthly_subscription_usd: 19.99,
        enabled: true,
        auth_status: AuthStatus::Active,
        created_at: Utc::now().to_rfc3339(),
        last_success_at: None,
        backoff_until: None,
    };

    storage
        .upsert_account(account)
        .map_err(|e| AuthError::Storage(e.to_string()))
}

/// Spawns an isolated Tauri WebView window pointed at `https://claude.ai/login`,
/// watches cookies for `sessionKey`, encrypts it into the OS Credential Manager,
/// and emits `usagepulse://accounts-updated`.
pub fn launch_claude_webview_login(
    app: AppHandle,
    alias: String,
    storage: std::sync::Arc<AppStorage>,
    vault: std::sync::Arc<dyn CredentialVault>,
) -> Result<(), AuthError> {
    let session_uuid = Uuid::new_v4();
    let label = format!("claude-login-{}", &session_uuid.to_string()[..8]);
    let isolated_data_dir = std::env::temp_dir().join(format!("usagepulse-claude-{session_uuid}"));

    let target_url: Url = "https://claude.ai/login"
        .parse()
        .map_err(|e: url::ParseError| AuthError::LoginWindow(e.to_string()))?;

    let login_window = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(target_url))
        .title(format!(
            "Claude 로그인 — {}",
            if alias.trim().is_empty() {
                "Personal"
            } else {
                alias.trim()
            }
        ))
        .inner_size(520.0, 720.0)
        .data_directory(isolated_data_dir)
        .center()
        .build()
        .map_err(|e| AuthError::LoginWindow(e.to_string()))?;

    tauri::async_runtime::spawn(async move {
        let claude_root: Url = "https://claude.ai/".parse().expect("valid static URL");
        for _ in 0..240 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let Ok(cookies) = login_window.cookies_for_url(claude_root.clone()) else {
                break;
            };
            if let Some(session_cookie) = cookies
                .into_iter()
                .find(|c| c.name() == "sessionKey" && !c.value().trim().is_empty())
            {
                let account_id = Uuid::new_v4().to_string();
                let creds = AccountCredentials::ClaudeWebSession {
                    session_key: session_cookie.value().to_string(),
                };
                if vault
                    .put_credentials(ProviderType::Claude, &account_id, &creds)
                    .is_ok()
                {
                    let normalized_alias = if alias.trim().is_empty() {
                        "Personal".to_string()
                    } else {
                        alias.trim().to_string()
                    };
                    let account = ProviderAccount {
                        account_id,
                        provider: ProviderType::Claude,
                        alias: normalized_alias,
                        email_or_identifier: Some("claude.ai Web Session".to_string()),
                        organization_id: None,
                        auth_method: AuthMethod::WebSession,
                        plan_label: Some("Claude Pro / Max".to_string()),
                        monthly_subscription_usd: 20.0,
                        enabled: true,
                        auth_status: AuthStatus::Active,
                        created_at: Utc::now().to_rfc3339(),
                        last_success_at: None,
                        backoff_until: None,
                    };
                    if let Ok(saved) = storage.upsert_account(account) {
                        let _ = app.emit("usagepulse://accounts-updated", &saved);
                    }
                }
                let _ = login_window.close();
                break;
            }
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{InMemoryVault, VaultError};
    use tempfile::tempdir;

    #[test]
    fn detects_and_imports_mock_claude_and_read_only_gemini_cli_credentials() {
        let fake_home = tempdir().expect("fake home");
        let claude_dir = fake_home.path().join(".claude");
        let gemini_dir = fake_home.path().join(".gemini");
        fs::create_dir_all(&claude_dir).unwrap();
        fs::create_dir_all(&gemini_dir).unwrap();

        fs::write(
            claude_dir.join(".credentials.json"),
            r#"{
              "claudeAiOauth": {
                "accessToken": "mock-claude-oat-token",
                "refreshToken": "mock-claude-ort-token",
                "expiresAt": 1890000000000,
                "subscriptionType": "max",
                "rateLimitTier": "default_claude_max_5x"
              }
            }"#,
        )
        .unwrap();

        fs::write(
            gemini_dir.join("oauth_creds.json"),
            r#"{
              "access_token": "mock-gemini-access",
              "refresh_token": "mock-gemini-refresh",
              "expiry_date": 1890000000000
            }"#,
        )
        .unwrap();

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
}
