use crate::models::{AccountQuotaSnapshot, ProviderAccount, ProviderType, QuotaWindow, WindowKind};
use crate::net_diag::describe_reqwest_error;
use crate::providers::{clamp_pct, parse_retry_after_header, ProviderFetchError};
use crate::vault::CredentialVault;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

pub const GEMINI_CLI_REFRESH_HINT: &str = "Gemini CLI를 실행하면 갱신됩니다";
pub const LEGACY_OAUTH_PKCE_HINT: &str =
    "더 이상 지원하지 않는 연결 방식입니다. 계정을 삭제해 주세요.";

const LOAD_CODE_ASSIST_URL: &str =
    "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist";
const RETRIEVE_USER_QUOTA_URL: &str =
    "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota";

#[derive(Debug, Deserialize)]
struct GeminiCliOauthFile {
    access_token: Option<String>,
    expiry_date: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RetrieveUserQuotaResponse {
    #[serde(default)]
    buckets: Vec<GeminiQuotaBucketRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiQuotaBucketRaw {
    model_id: Option<String>,
    #[allow(dead_code)]
    token_type: Option<String>,
    remaining_fraction: Option<f64>,
    reset_time: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoadCodeAssistResponse {
    cloudaicompanion_project: Option<String>,
    current_tier: Option<GeminiTierInfo>,
}

#[derive(Debug, Deserialize)]
struct GeminiTierInfo {
    name: Option<String>,
}

#[derive(Debug)]
pub struct GeminiFetchOutcome {
    pub snapshot: AccountQuotaSnapshot,
    pub discovered_plan_label: Option<String>,
}

fn classify_gemini_tier(model_id: &str) -> (String, String, String) {
    let lower = model_id.to_ascii_lowercase();
    if lower.contains("carbon") {
        (
            "carbon".to_string(),
            "Gemini 4 Carbon".to_string(),
            "Carbon".to_string(),
        )
    } else if lower.contains("ultra") {
        (
            "ultra".to_string(),
            "Gemini Ultra".to_string(),
            "Ultra".to_string(),
        )
    } else if lower.contains("pro") {
        let label = if lower.contains("3.1") {
            "Gemini 3.1 Pro"
        } else if lower.contains("2.5") {
            "Gemini 2.5 Pro"
        } else {
            "Gemini Pro"
        };
        (lower.clone(), label.to_string(), "Pro".to_string())
    } else if lower.contains("flash-lite") || lower.contains("lite") {
        (
            "flash_lite".to_string(),
            "Gemini Flash-Lite".to_string(),
            "Lite".to_string(),
        )
    } else if lower.contains("flash") {
        let label = if lower.contains("3") {
            "Gemini 3 Flash"
        } else {
            "Gemini Flash"
        };
        (lower.clone(), label.to_string(), "Flash".to_string())
    } else {
        (
            model_id.to_string(),
            model_id.to_string(),
            model_id.to_string(),
        )
    }
}

/// Parses `retrieveUserQuota` JSON safely, including the Proto3 zero-value omission rule:
/// When `remainingFraction` is omitted (`None`) AND `resetTime` is present, quota is 0% remaining (100% used).
pub fn parse_gemini_quota_response(
    account_id: &str,
    raw_json: &str,
    now: DateTime<Utc>,
    fetched_at_iso: &str,
) -> Result<AccountQuotaSnapshot, ProviderFetchError> {
    let parsed: RetrieveUserQuotaResponse =
        serde_json::from_str(raw_json).map_err(|e| ProviderFetchError::Parse(e.to_string()))?;

    let mut windows = Vec::new();
    let mut seen_dedup_keys = HashSet::new();

    for (idx, bucket) in parsed.buckets.into_iter().enumerate() {
        let raw_model_id = bucket
            .model_id
            .unwrap_or_else(|| format!("tier_{}", idx + 1));

        let rem_fraction = match (&bucket.remaining_fraction, &bucket.reset_time) {
            (Some(val), _) => val.clamp(0.0, 1.0),
            (None, Some(_)) => 0.0, // Proto3 zero-omitted exhausted bucket
            (None, None) => 1.0,    // Untouched bucket with no active reset timer
        };

        let used_percent = clamp_pct((1.0 - rem_fraction) * 100.0);
        let remaining_percent = clamp_pct(rem_fraction * 100.0);

        let (_group_key, friendly_label, short_label) = classify_gemini_tier(&raw_model_id);
        let dedup_signature = format!(
            "{}|{}|{:.1}",
            friendly_label,
            bucket.reset_time.as_deref().unwrap_or("-"),
            used_percent
        );
        if !seen_dedup_keys.insert(dedup_signature) {
            continue;
        }

        let (window_kind, cycle_sec) = if let Some(reset_str) = &bucket.reset_time {
            if let Ok(reset_dt) = DateTime::parse_from_rfc3339(reset_str) {
                let diff_sec = (reset_dt.with_timezone(&Utc) - now).num_seconds();
                if diff_sec > 86_400 {
                    (WindowKind::Weekly7d, 604_800)
                } else if diff_sec > 0 && diff_sec <= 18_000 && raw_model_id.contains("carbon") {
                    (WindowKind::Rolling5h, 18_000)
                } else {
                    (WindowKind::Daily24h, 86_400)
                }
            } else {
                (WindowKind::Daily24h, 86_400)
            }
        } else {
            (WindowKind::Daily24h, 86_400)
        };

        windows.push(QuotaWindow {
            window_id: format!("gemini_{raw_model_id}"),
            label: friendly_label,
            short_label: short_label.clone(),
            window_kind,
            cycle_duration_seconds: Some(cycle_sec),
            used_percent,
            remaining_percent,
            resets_at: bucket.reset_time,
            model_tag: Some(short_label),
            extra_credits_used_usd: None,
            extra_credits_limit_usd: None,
        });
    }

    let peak_used_percent = windows
        .iter()
        .map(|w| w.used_percent)
        .fold(0.0_f64, f64::max);

    Ok(AccountQuotaSnapshot {
        account_id: account_id.to_string(),
        provider: ProviderType::Gemini,
        fetched_at: fetched_at_iso.to_string(),
        windows,
        peak_used_percent,
        is_stale: false,
        error_message: None,
    })
}

/// Reads `%USERPROFILE%\.gemini\oauth_creds.json` strictly read-only.
/// Returns `SourceNotRunning(GEMINI_CLI_REFRESH_HINT)` when missing, unreadable, empty, or expired.
fn read_valid_gemini_cli_access_token(
    home_dir: &Path,
    now_ms: i64,
) -> Result<String, ProviderFetchError> {
    let path = home_dir.join(".gemini").join("oauth_creds.json");
    let raw = fs::read_to_string(&path)
        .map_err(|_| ProviderFetchError::SourceNotRunning(GEMINI_CLI_REFRESH_HINT.to_string()))?;
    let parsed: GeminiCliOauthFile = serde_json::from_str(&raw)
        .map_err(|_| ProviderFetchError::SourceNotRunning(GEMINI_CLI_REFRESH_HINT.to_string()))?;

    let token = parsed
        .access_token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ProviderFetchError::SourceNotRunning(GEMINI_CLI_REFRESH_HINT.to_string()))?;

    if let Some(expiry_ms) = parsed.expiry_date {
        if now_ms >= expiry_ms {
            return Err(ProviderFetchError::SourceNotRunning(
                GEMINI_CLI_REFRESH_HINT.to_string(),
            ));
        }
    }

    Ok(token)
}

/// Polls Gemini quota by re-reading `%USERPROFILE%\.gemini\oauth_creds.json` directly on every poll.
/// Never copies tokens into the vault and never refreshes OAuth tokens. Any legacy vault copy from
/// earlier versions is removed on first poll.
pub async fn fetch_gemini_cli_quota_from_home(
    http: &reqwest::Client,
    account: &ProviderAccount,
    home_dir: &Path,
    vault: &dyn CredentialVault,
) -> Result<GeminiFetchOutcome, ProviderFetchError> {
    fetch_gemini_cli_quota_with_endpoints(
        http,
        account,
        home_dir,
        vault,
        LOAD_CODE_ASSIST_URL,
        RETRIEVE_USER_QUOTA_URL,
    )
    .await
}

async fn fetch_gemini_cli_quota_with_endpoints(
    http: &reqwest::Client,
    account: &ProviderAccount,
    home_dir: &Path,
    vault: &dyn CredentialVault,
    load_code_assist_url: &str,
    retrieve_user_quota_url: &str,
) -> Result<GeminiFetchOutcome, ProviderFetchError> {
    // Migrate upgraded CLI accounts: remove any legacy copied token from Windows Credential Manager.
    let _ = vault.delete_credentials(ProviderType::Gemini, &account.account_id);

    let now_ms = Utc::now().timestamp_millis();
    let access_token = read_valid_gemini_cli_access_token(home_dir, now_ms)?;

    let mut companion_project: Option<String> = None;
    let mut discovered_plan_label: Option<String> = None;
    if let Ok(assist_resp) = http
        .post(load_code_assist_url)
        .bearer_auth(&access_token)
        .json(&json!({
            "metadata": {
                "ideType": "IDE_UNSPECIFIED",
                "platform": "PLATFORM_UNSPECIFIED",
                "pluginType": "GEMINI"
            }
        }))
        .send()
        .await
    {
        if assist_resp.status().is_success() {
            if let Ok(assist) = assist_resp.json::<LoadCodeAssistResponse>().await {
                if let Some(proj) = assist.cloudaicompanion_project {
                    if !proj.trim().is_empty() {
                        companion_project = Some(proj);
                    }
                }
                discovered_plan_label = assist.current_tier.and_then(|t| t.name);
            }
        }
    }

    let body = match &companion_project {
        Some(proj) => json!({ "project": proj }),
        None => json!({}),
    };

    let resp = http
        .post(retrieve_user_quota_url)
        .bearer_auth(&access_token)
        .json(&body)
        .send()
        .await
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        if code == 429 {
            return Err(ProviderFetchError::RateLimited {
                retry_after_seconds: parse_retry_after_header(resp.headers(), Utc::now()),
            });
        }
        if code == 401 || code == 403 {
            // Read-only CLI source: ask user to run Gemini CLI to renew token, never mark AuthExpired.
            return Err(ProviderFetchError::SourceNotRunning(
                GEMINI_CLI_REFRESH_HINT.to_string(),
            ));
        }
        if code >= 500 {
            return Err(ProviderFetchError::ServerError(code));
        }
        return Err(ProviderFetchError::Network(format!("HTTP {code}")));
    }

    let raw = resp
        .text()
        .await
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;
    let now = Utc::now();
    let now_iso = now.to_rfc3339();
    let snapshot = parse_gemini_quota_response(&account.account_id, &raw, now, &now_iso)?;

    Ok(GeminiFetchOutcome {
        snapshot,
        discovered_plan_label,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthMethod, AuthStatus};
    use crate::vault::{AccountCredentials, InMemoryVault, VaultError};
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn sample_cli_account() -> ProviderAccount {
        ProviderAccount {
            account_id: "acct-g-cli".to_string(),
            provider: ProviderType::Gemini,
            alias: "Gemini CLI".to_string(),
            email_or_identifier: Some("~/.gemini/oauth_creds.json".to_string()),
            organization_id: None,
            auth_method: AuthMethod::CliOauth,
            plan_label: Some("Google AI Pro".to_string()),
            monthly_subscription_usd: 19.99,
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: "2026-12-07T00:00:00Z".to_string(),
            last_success_at: None,
            backoff_until: None,
        }
    }

    #[test]
    fn handles_proto3_omitted_zero_remaining_fraction_and_tiers() {
        let raw = r#"{
          "buckets": [
            {
              "modelId": "gemini-4-carbon",
              "tokenType": "REQUESTS",
              "resetTime": "2026-12-07T07:30:00Z"
            },
            {
              "modelId": "gemini-3.1-pro",
              "tokenType": "REQUESTS",
              "remainingFraction": 0.75,
              "resetTime": "2026-12-08T00:00:00Z"
            },
            {
              "modelId": "gemini-3-flash",
              "tokenType": "REQUESTS",
              "remainingFraction": 0.90,
              "resetTime": "2026-12-08T00:00:00Z"
            }
          ]
        }"#;

        let now = DateTime::parse_from_rfc3339("2026-12-07T03:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let snap = parse_gemini_quota_response("acct-g1", raw, now, "2026-12-07T03:00:00Z").unwrap();

        assert_eq!(snap.windows.len(), 3);
        assert_eq!(snap.windows[0].label, "Gemini 4 Carbon");
        assert_eq!(snap.windows[0].used_percent, 100.0);
        assert_eq!(snap.windows[0].remaining_percent, 0.0);
        assert_eq!(snap.peak_used_percent, 100.0);

        assert_eq!(snap.windows[1].label, "Gemini 3.1 Pro");
        assert!((snap.windows[1].used_percent - 25.0).abs() < 1e-6);
    }

    fn request_complete(raw: &[u8]) -> bool {
        let Some(head_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
            return false;
        };
        let head = String::from_utf8_lossy(&raw[..head_end]).to_ascii_lowercase();
        let content_length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        raw.len() >= head_end + 4 + content_length
    }

    async fn serve_once(
        status_line: &'static str,
        body: &'static str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/rpc", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if request_complete(&raw) {
                    break;
                }
            }
            let response = format!(
                "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&raw).into_owned()
        });
        (url, server)
    }

    #[tokio::test]
    async fn cli_poll_reads_file_directly_and_deletes_legacy_vault_copy() {
        let fake_home = tempdir().unwrap();
        let gemini_dir = fake_home.path().join(".gemini");
        fs::create_dir_all(&gemini_dir).unwrap();
        let future_expiry = Utc::now().timestamp_millis() + 3_600_000;
        fs::write(
            gemini_dir.join("oauth_creds.json"),
            format!(
                r#"{{"access_token":"file-token-123","expiry_date":{future_expiry}}}"#
            ),
        )
        .unwrap();

        let acct = sample_cli_account();
        let vault = InMemoryVault::new();
        // Seed a legacy copied token in the vault; first poll must remove it and use the file instead.
        vault
            .put_credentials(
                ProviderType::Gemini,
                &acct.account_id,
                &AccountCredentials::GeminiOauth {
                    access_token: "stale-vault-token".to_string(),
                    refresh_token: Some("stale-refresh".to_string()),
                    expiry_date_ms: Some(1_000),
                    client_id: None,
                    client_secret: None,
                    companion_project: None,
                },
            )
            .unwrap();

        let (assist_url, assist_srv) = serve_once(
            "HTTP/1.1 200 OK",
            r#"{"cloudaicompanionProject":"proj-xyz","currentTier":{"name":"Google AI Pro"}}"#,
        )
        .await;
        let (quota_url, quota_srv) = serve_once(
            "HTTP/1.1 200 OK",
            r#"{"buckets":[{"modelId":"gemini-3.1-pro","remainingFraction":0.8,"resetTime":"2026-12-08T00:00:00Z"}]}"#,
        )
        .await;

        let outcome = fetch_gemini_cli_quota_with_endpoints(
            &reqwest::Client::new(),
            &acct,
            fake_home.path(),
            &vault,
            &assist_url,
            &quota_url,
        )
        .await
        .unwrap();

        let assist_req = assist_srv.await.unwrap();
        let quota_req = quota_srv.await.unwrap();
        assert!(assist_req.contains("Authorization: Bearer file-token-123") || assist_req.contains("authorization: Bearer file-token-123"));
        assert!(quota_req.contains("Authorization: Bearer file-token-123") || quota_req.contains("authorization: Bearer file-token-123"));
        assert!(quota_req.contains("proj-xyz"));
        assert_eq!(outcome.discovered_plan_label.as_deref(), Some("Google AI Pro"));
        assert_eq!(outcome.snapshot.windows.len(), 1);

        // Legacy vault copy has been purged and NOT re-written.
        assert!(matches!(
            vault.get_credentials(ProviderType::Gemini, &acct.account_id),
            Err(VaultError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn expired_cli_token_returns_source_not_running_hint_without_refresh() {
        let fake_home = tempdir().unwrap();
        let gemini_dir = fake_home.path().join(".gemini");
        fs::create_dir_all(&gemini_dir).unwrap();
        let past_expiry = Utc::now().timestamp_millis() - 10_000;
        fs::write(
            gemini_dir.join("oauth_creds.json"),
            format!(
                r#"{{"access_token":"expired-token","expiry_date":{past_expiry}}}"#
            ),
        )
        .unwrap();

        let acct = sample_cli_account();
        let vault = InMemoryVault::new();
        let err = fetch_gemini_cli_quota_from_home(&reqwest::Client::new(), &acct, fake_home.path(), &vault)
            .await
            .unwrap_err();

        match err {
            ProviderFetchError::SourceNotRunning(msg) => {
                assert_eq!(msg, GEMINI_CLI_REFRESH_HINT);
            }
            other => panic!("expected SourceNotRunning, got {other:?}"),
        }
    }
}
