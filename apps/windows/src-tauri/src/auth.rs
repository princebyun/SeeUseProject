use crate::models::{AuthMethod, AuthStatus, ProviderAccount, ProviderType};
use crate::net_diag::describe_reqwest_error;
use crate::storage::AppStorage;
use crate::vault::{AccountCredentials, CredentialVault};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, WebviewUrl, WebviewWindowBuilder};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

// Public desktop OAuth client defaults (can be overridden by user or env var): the
// Gemini CLI's installed-app ("Desktop") client from google-gemini/gemini-cli
// `packages/core/src/code_assist/oauth2.ts`.
pub const DEFAULT_GOOGLE_CLIENT_ID: &str =
    "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com";

/// Public client secret paired with [`DEFAULT_GOOGLE_CLIENT_ID`]. Google rejects token
/// requests from Desktop clients without it (`400 invalid_request: client_secret is
/// missing.`), and for installed apps it "is obviously not treated as a secret"
/// (<https://developers.google.com/identity/protocols/oauth2#installed>).
pub const DEFAULT_GOOGLE_CLIENT_SECRET: &str = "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";

pub const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";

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
    #[error("network/OAuth error: {0}")]
    OAuth(String),
    #[error("OAuth state mismatch or cancelled")]
    StateMismatch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedCliCredentials {
    pub claude_cli_found: bool,
    pub claude_subscription_type: Option<String>,
    pub claude_rate_limit_tier: Option<String>,
    pub gemini_cli_found: bool,
    pub gemini_has_refresh_token: bool,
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
    refresh_token: Option<String>,
    expires_at: Option<i64>,
    subscription_type: Option<String>,
    rate_limit_tier: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GeminiCliOauthFile {
    access_token: Option<String>,
    refresh_token: Option<String>,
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
    let mut gemini_has_refresh_token = false;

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
                gemini_has_refresh_token = has_refresh;
            }
        }
    }

    DetectedCliCredentials {
        claude_cli_found,
        claude_subscription_type,
        claude_rate_limit_tier,
        gemini_cli_found,
        gemini_has_refresh_token,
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

pub fn import_claude_cli_from_home(
    home_dir: &Path,
    alias: &str,
    storage: &AppStorage,
    vault: &dyn CredentialVault,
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

    let account_id = Uuid::new_v4().to_string();
    let creds = AccountCredentials::ClaudeOauth {
        access_token: oauth.access_token,
        refresh_token: oauth.refresh_token,
        expires_at_ms: oauth.expires_at,
    };

    vault
        .put_credentials(ProviderType::Claude, &account_id, &creds)
        .map_err(|e| AuthError::Vault(e.to_string()))?;

    let normalized_alias = if alias.trim().is_empty() {
        "Claude CLI".to_string()
    } else {
        alias.trim().to_string()
    };

    let account = ProviderAccount {
        account_id,
        provider: ProviderType::Claude,
        alias: normalized_alias,
        email_or_identifier: Some("~/.claude/.credentials.json".to_string()),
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

pub fn import_gemini_cli_from_home(
    home_dir: &Path,
    alias: &str,
    storage: &AppStorage,
    vault: &dyn CredentialVault,
) -> Result<ProviderAccount, AuthError> {
    let path = home_dir.join(".gemini").join("oauth_creds.json");
    if !path.exists() {
        return Err(AuthError::CliFileNotFound(path.display().to_string()));
    }

    let raw = fs::read_to_string(&path).map_err(|e| AuthError::InvalidFormat(e.to_string()))?;
    let parsed: GeminiCliOauthFile =
        serde_json::from_str(&raw).map_err(|e| AuthError::InvalidFormat(e.to_string()))?;

    let access_token = parsed.access_token.unwrap_or_default();
    if access_token.trim().is_empty() && parsed.refresh_token.is_none() {
        return Err(AuthError::InvalidFormat(
            "oauth_creds.json contains neither access_token nor refresh_token".to_string(),
        ));
    }

    let account_id = Uuid::new_v4().to_string();
    let creds = AccountCredentials::GeminiOauth {
        access_token,
        refresh_token: parsed.refresh_token,
        expiry_date_ms: parsed.expiry_date,
        client_id: None,
        client_secret: None,
        companion_project: None,
    };

    vault
        .put_credentials(ProviderType::Gemini, &account_id, &creds)
        .map_err(|e| AuthError::Vault(e.to_string()))?;

    let normalized_alias = if alias.trim().is_empty() {
        "Gemini CLI".to_string()
    } else {
        alias.trim().to_string()
    };

    let account = ProviderAccount {
        account_id,
        provider: ProviderType::Gemini,
        alias: normalized_alias,
        email_or_identifier: Some("~/.gemini/oauth_creds.json".to_string()),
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

#[derive(Debug, Clone)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

pub fn generate_pkce_pair() -> PkcePair {
    let mut verifier_bytes = [0u8; 32];
    let mut state_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut verifier_bytes);
    rand::thread_rng().fill_bytes(&mut state_bytes);

    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(hasher.finalize());
    let state = URL_SAFE_NO_PAD.encode(state_bytes);

    PkcePair {
        verifier,
        challenge,
        state,
    }
}

pub fn build_google_pkce_auth_url(
    client_id: &str,
    redirect_uri: &str,
    pkce: &PkcePair,
) -> Result<Url, AuthError> {
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
        .map_err(|e| AuthError::OAuth(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair(
            "scope",
            "https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email openid",
        )
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "select_account consent")
        .append_pair("state", &pkce.state);
    Ok(url)
}

/// Chooses the client secret to send with `client_id`. An explicit secret (custom input
/// or `USAGEPULSE_GOOGLE_CLIENT_SECRET`) wins; otherwise only the default client gets its
/// public secret, so a custom client is never paired with another client's secret.
pub fn resolve_google_client_secret(
    client_id: &str,
    explicit_secret: Option<&str>,
) -> Option<String> {
    match explicit_secret.map(str::trim).filter(|s| !s.is_empty()) {
        Some(secret) => Some(secret.to_string()),
        None if client_id == DEFAULT_GOOGLE_CLIENT_ID => {
            Some(DEFAULT_GOOGLE_CLIENT_SECRET.to_string())
        }
        None => None,
    }
}

/// Form body for the loopback PKCE `authorization_code` exchange.
pub fn google_code_exchange_form(
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Vec<(&'static str, String)> {
    let mut form = vec![
        ("client_id", client_id.to_string()),
        ("code", code.to_string()),
        ("code_verifier", code_verifier.to_string()),
        ("grant_type", "authorization_code".to_string()),
        ("redirect_uri", redirect_uri.to_string()),
    ];
    if let Some(secret) = client_secret {
        form.push(("client_secret", secret.to_string()));
    }
    form
}

/// Form body for the `refresh_token` grant.
pub fn google_refresh_form(
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
) -> Vec<(&'static str, String)> {
    let mut form = vec![
        ("client_id", client_id.to_string()),
        ("refresh_token", refresh_token.to_string()),
        ("grant_type", "refresh_token".to_string()),
    ];
    if let Some(secret) = client_secret {
        form.push(("client_secret", secret.to_string()));
    }
    form
}

#[derive(Debug, Deserialize)]
struct GoogleOAuthErrorBody {
    error: Option<String>,
    error_description: Option<String>,
}

/// Summarizes a failed Google token response, e.g.
/// `HTTP 400 Bad Request: invalid_request (client_secret is missing.)`.
/// Only the standard `error` / `error_description` fields are read, never tokens.
pub fn describe_google_oauth_failure(status: reqwest::StatusCode, body: &str) -> String {
    let detail = serde_json::from_str::<GoogleOAuthErrorBody>(body)
        .ok()
        .and_then(|parsed| {
            let error = parsed.error.filter(|s| !s.trim().is_empty());
            let description = parsed.error_description.filter(|s| !s.trim().is_empty());
            match (error, description) {
                (Some(error), Some(description)) => Some(format!("{error} ({description})")),
                (Some(error), None) => Some(error),
                (None, Some(description)) => Some(description),
                (None, None) => None,
            }
        });
    match detail {
        Some(detail) => format!("HTTP {status}: {detail}"),
        None => format!("HTTP {status}"),
    }
}

#[derive(Debug, Deserialize)]
struct GoogleTokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct GoogleUserInfo {
    email: Option<String>,
}

/// Runs a loopback OAuth 2.0 PKCE login in the user's default system browser,
/// allowing independent Google account selection (`Personal`, `Work`, etc.).
pub async fn run_gemini_loopback_pkce_login(
    alias: String,
    custom_client_id: Option<String>,
    custom_client_secret: Option<String>,
    storage: std::sync::Arc<AppStorage>,
    vault: std::sync::Arc<dyn CredentialVault>,
) -> Result<ProviderAccount, AuthError> {
    let client_id = custom_client_id
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("USAGEPULSE_GOOGLE_CLIENT_ID").ok())
        .unwrap_or_else(|| DEFAULT_GOOGLE_CLIENT_ID.to_string());

    // Only an explicitly provided secret is persisted; the default client's public secret
    // is resolved at request time (here and on token refresh).
    let explicit_client_secret = custom_client_secret
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("USAGEPULSE_GOOGLE_CLIENT_SECRET").ok())
        .filter(|s| !s.trim().is_empty());
    let client_secret =
        resolve_google_client_secret(&client_id, explicit_client_secret.as_deref());

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| AuthError::OAuth(format!("failed to bind loopback port: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| AuthError::OAuth(e.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/oauth2callback");

    let pkce = generate_pkce_pair();
    let auth_url = build_google_pkce_auth_url(&client_id, &redirect_uri, &pkce)?;

    open::that(auth_url.as_str())
        .map_err(|e| AuthError::OAuth(format!("failed to launch system browser: {e}")))?;

    // Wait up to 180 seconds for user to select account & complete consent
    let (mut stream, _) = tokio::time::timeout(Duration::from_secs(180), listener.accept())
        .await
        .map_err(|_| AuthError::OAuth("OAuth login timed out after 180s".to_string()))?
        .map_err(|e| AuthError::OAuth(e.to_string()))?;

    let mut buf = vec![0u8; 4096];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| AuthError::OAuth(e.to_string()))?;
    let req_line = String::from_utf8_lossy(&buf[..n])
        .lines()
        .next()
        .unwrap_or_default()
        .to_string();

    let path_part = req_line.split_whitespace().nth(1).unwrap_or("/");
    let callback_url = Url::parse(&format!("http://127.0.0.1:{port}{path_part}"))
        .map_err(|e| AuthError::OAuth(e.to_string()))?;

    let mut code = None;
    let mut returned_state = None;
    for (k, v) in callback_url.query_pairs() {
        if k == "code" {
            code = Some(v.into_owned());
        } else if k == "state" {
            returned_state = Some(v.into_owned());
        }
    }

    let html = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n\
        <!doctype html><html><body style='background:#0f172a;color:#f8fafc;font-family:sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'>\
        <div style='text-align:center;padding:32px;border:1px solid #1e293b;border-radius:16px;background:#1e293b'>\
        <h2 style='color:#10b981;margin-top:0'>UsagePulse 인증 완료</h2>\
        <p>Google 계정 연결이 완료되었습니다. 이 브라우저 탭을 닫으셔도 됩니다.</p></div></body></html>";
    let _ = stream.write_all(html.as_bytes()).await;
    let _ = stream.shutdown().await;

    if returned_state.as_deref() != Some(pkce.state.as_str()) {
        return Err(AuthError::StateMismatch);
    }
    let auth_code = code.ok_or_else(|| AuthError::OAuth("missing authorization code".into()))?;

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| AuthError::OAuth(describe_reqwest_error(&e)))?;

    let form = google_code_exchange_form(
        &client_id,
        client_secret.as_deref(),
        &auth_code,
        &pkce.verifier,
        &redirect_uri,
    );

    let token_resp = http
        .post(GOOGLE_TOKEN_ENDPOINT)
        .form(&form)
        .send()
        .await
        .map_err(|e| AuthError::OAuth(describe_reqwest_error(&e)))?;

    if !token_resp.status().is_success() {
        let status = token_resp.status();
        let body = token_resp.text().await.unwrap_or_default();
        return Err(AuthError::OAuth(format!(
            "Google token exchange failed: {}",
            describe_google_oauth_failure(status, &body)
        )));
    }

    let tokens: GoogleTokenResponse = token_resp
        .json()
        .await
        .map_err(|e| AuthError::OAuth(describe_reqwest_error(&e)))?;

    let email = match http
        .get("https://www.googleapis.com/oauth2/v2/userinfo")
        .bearer_auth(&tokens.access_token)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r
            .json::<GoogleUserInfo>()
            .await
            .ok()
            .and_then(|u| u.email),
        _ => None,
    };

    let expiry_date_ms = tokens
        .expires_in
        .map(|sec| Utc::now().timestamp_millis() + sec * 1000);

    let account_id = Uuid::new_v4().to_string();
    let creds = AccountCredentials::GeminiOauth {
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        expiry_date_ms,
        client_id: Some(client_id),
        client_secret: explicit_client_secret,
        companion_project: None,
    };

    vault
        .put_credentials(ProviderType::Gemini, &account_id, &creds)
        .map_err(|e| AuthError::Vault(e.to_string()))?;

    let normalized_alias = if alias.trim().is_empty() {
        email.clone().unwrap_or_else(|| "Gemini".to_string())
    } else {
        alias.trim().to_string()
    };

    let account = ProviderAccount {
        account_id,
        provider: ProviderType::Gemini,
        alias: normalized_alias,
        email_or_identifier: email,
        organization_id: None,
        auth_method: AuthMethod::OauthPkce,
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
        .map_err(|e: url::ParseError| AuthError::OAuth(e.to_string()))?;

    let login_window = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(target_url))
        .title(format!("Claude 로그인 — {}", if alias.trim().is_empty() { "Personal" } else { alias.trim() }))
        .inner_size(520.0, 720.0)
        .data_directory(isolated_data_dir.clone())
        .center()
        .build()
        .map_err(|e| AuthError::OAuth(e.to_string()))?;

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
    use crate::vault::InMemoryVault;
    use tempfile::tempdir;

    #[test]
    fn detects_and_imports_mock_claude_and_gemini_cli_credentials() {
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
        assert!(detected.gemini_has_refresh_token);

        let appdata = tempdir().expect("appdata");
        let storage = AppStorage::with_base_dir(appdata.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();

        let claude_acct =
            import_claude_cli_from_home(fake_home.path(), "Work Claude", &storage, &vault).unwrap();
        assert_eq!(claude_acct.alias, "Work Claude");
        assert_eq!(claude_acct.plan_label.as_deref(), Some("Claude Max (5x)"));
        assert_eq!(claude_acct.monthly_subscription_usd, 100.0);

        let gemini_acct =
            import_gemini_cli_from_home(fake_home.path(), "Personal Gemini", &storage, &vault)
                .unwrap();
        assert_eq!(gemini_acct.alias, "Personal Gemini");
        assert_eq!(storage.list_accounts().len(), 2);

        // Verify secrets are stored in vault, not leaked in storage JSON
        let accounts_raw = fs::read_to_string(appdata.path().join("accounts.json")).unwrap();
        assert!(!accounts_raw.contains("mock-claude-oat-token"));
        assert!(!accounts_raw.contains("mock-gemini-access"));
    }

    #[test]
    fn generates_valid_s256_pkce_challenge_and_google_auth_url() {
        let pkce = generate_pkce_pair();
        assert!(pkce.verifier.len() >= 43);
        assert!(!pkce.challenge.is_empty());
        assert_ne!(pkce.verifier, pkce.challenge);

        let url = build_google_pkce_auth_url(
            "client-123.apps.googleusercontent.com",
            "http://127.0.0.1:54321/oauth2callback",
            &pkce,
        )
        .unwrap();
        let s = url.as_str();
        assert!(s.contains("code_challenge_method=S256"));
        assert!(s.contains("prompt=select_account+consent"));
        assert!(s.contains(&format!("state={}", pkce.state)));
    }

    #[test]
    fn pairs_default_client_with_its_public_secret_only() {
        assert_eq!(
            resolve_google_client_secret(DEFAULT_GOOGLE_CLIENT_ID, None).as_deref(),
            Some(DEFAULT_GOOGLE_CLIENT_SECRET)
        );
        assert_eq!(
            resolve_google_client_secret(DEFAULT_GOOGLE_CLIENT_ID, Some("   ")).as_deref(),
            Some(DEFAULT_GOOGLE_CLIENT_SECRET)
        );
        assert_eq!(
            resolve_google_client_secret(DEFAULT_GOOGLE_CLIENT_ID, Some("own-secret")).as_deref(),
            Some("own-secret")
        );

        let custom_client = "123-custom.apps.googleusercontent.com";
        assert_eq!(resolve_google_client_secret(custom_client, None), None);
        assert_eq!(
            resolve_google_client_secret(custom_client, Some(" own-secret ")).as_deref(),
            Some("own-secret")
        );
    }

    #[test]
    fn token_request_forms_carry_the_resolved_client_secret() {
        let secret = resolve_google_client_secret(DEFAULT_GOOGLE_CLIENT_ID, None);
        let exchange = google_code_exchange_form(
            DEFAULT_GOOGLE_CLIENT_ID,
            secret.as_deref(),
            "4/0-code",
            "verifier-123",
            "http://127.0.0.1:53682/oauth2callback",
        );
        assert!(exchange.contains(&("client_secret", DEFAULT_GOOGLE_CLIENT_SECRET.to_string())));
        assert!(exchange.contains(&("grant_type", "authorization_code".to_string())));
        assert!(exchange.contains(&("code_verifier", "verifier-123".to_string())));
        assert!(exchange.contains(&(
            "redirect_uri",
            "http://127.0.0.1:53682/oauth2callback".to_string()
        )));

        let refresh = google_refresh_form(DEFAULT_GOOGLE_CLIENT_ID, secret.as_deref(), "refresh-xyz");
        assert!(refresh.contains(&("client_secret", DEFAULT_GOOGLE_CLIENT_SECRET.to_string())));
        assert!(refresh.contains(&("grant_type", "refresh_token".to_string())));

        let custom = google_code_exchange_form(
            "123-custom.apps.googleusercontent.com",
            None,
            "code",
            "verifier",
            "http://127.0.0.1:1/oauth2callback",
        );
        assert!(custom.iter().all(|(key, _)| *key != "client_secret"));
    }

    #[test]
    fn describes_google_oauth_error_responses() {
        use reqwest::StatusCode;
        assert_eq!(
            describe_google_oauth_failure(
                StatusCode::BAD_REQUEST,
                r#"{"error": "invalid_request", "error_description": "client_secret is missing."}"#
            ),
            "HTTP 400 Bad Request: invalid_request (client_secret is missing.)"
        );
        assert_eq!(
            describe_google_oauth_failure(StatusCode::UNAUTHORIZED, r#"{"error":"invalid_client"}"#),
            "HTTP 401 Unauthorized: invalid_client"
        );
        assert_eq!(
            describe_google_oauth_failure(StatusCode::BAD_GATEWAY, "<html>upstream</html>"),
            "HTTP 502 Bad Gateway"
        );
    }
}
