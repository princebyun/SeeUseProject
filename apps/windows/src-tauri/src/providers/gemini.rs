use crate::models::{AccountQuotaSnapshot, ProviderAccount, ProviderType, QuotaWindow, WindowKind};
use crate::providers::cli_creds::load_gemini_cli;
use crate::providers::{
    read_text, resolve_remaining_fraction, seconds_until, send_checked, ProviderFetchError,
    StatusPolicy, UnauthorizedAction,
};
use crate::vault::CredentialVault;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

pub const GEMINI_CLI_REFRESH_HINT: &str = "Gemini CLI를 실행하면 갱신됩니다";
pub const LEGACY_OAUTH_PKCE_HINT: &str =
    "더 이상 지원하지 않는 연결 방식입니다. 계정을 삭제해 주세요.";

const LOAD_CODE_ASSIST_URL: &str =
    "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist";
const RETRIEVE_USER_QUOTA_URL: &str =
    "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota";

const GEMINI_CLI_POLICY: StatusPolicy = StatusPolicy {
    unauthorized: UnauthorizedAction::SourceNotRunning(GEMINI_CLI_REFRESH_HINT),
    honor_429: true,
    error_prefix: None,
    connect_as_not_running: None,
};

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

/// Plan and project of a Gemini CLI login, as told by `loadCodeAssist`.
#[derive(Debug, Clone, Default)]
struct GeminiPlan {
    companion_project: Option<String>,
    label: Option<String>,
}

/// The last [`GeminiPlan`] with the expiry time of the access token it was asked with. Gemini CLI
/// renews the token about every hour, so another login or plan is noticed by then.
#[derive(Default)]
pub struct GeminiPlanCache(Mutex<Option<(i64, GeminiPlan)>>);

impl GeminiPlanCache {
    fn get(&self, token_expiry_ms: Option<i64>) -> Option<GeminiPlan> {
        let guard = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .as_ref()
            .filter(|(expiry, _)| Some(*expiry) == token_expiry_ms)
            .map(|(_, plan)| plan.clone())
    }

    fn set(&self, entry: Option<(i64, GeminiPlan)>) {
        *self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = entry;
    }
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

        let rem_fraction =
            resolve_remaining_fraction(bucket.remaining_fraction, bucket.reset_time.as_deref());
        let used_percent = (1.0 - rem_fraction) * 100.0;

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

        let window_kind = match bucket
            .reset_time
            .as_deref()
            .and_then(|s| seconds_until(s, now))
        {
            Some(diff_sec) if diff_sec > 86_400 => WindowKind::Weekly7d,
            Some(diff_sec)
                if diff_sec > 0
                    && diff_sec <= 18_000
                    && raw_model_id.to_ascii_lowercase().contains("carbon") =>
            {
                WindowKind::Rolling5h
            }
            _ => WindowKind::Daily24h,
        };

        windows.push(QuotaWindow::from_remaining_fraction(
            format!("gemini_{raw_model_id}"),
            friendly_label,
            short_label.clone(),
            window_kind,
            rem_fraction,
            bucket.reset_time,
            Some(short_label),
        ));
    }

    Ok(AccountQuotaSnapshot::fresh(
        account_id,
        ProviderType::Gemini,
        fetched_at_iso,
        windows,
    ))
}

/// Reads the access token and its expiry time from `%USERPROFILE%\.gemini\oauth_creds.json`,
/// strictly read-only.
/// Returns `SourceNotRunning(GEMINI_CLI_REFRESH_HINT)` when missing, unreadable, empty, or expired.
fn read_valid_gemini_cli_access_token(
    home_dir: &Path,
    now_ms: i64,
) -> Result<(String, Option<i64>), ProviderFetchError> {
    let parsed = load_gemini_cli(home_dir).map_err(|_| ProviderFetchError::gemini_cli_not_ready())?;
    let token = parsed
        .valid_access_token(now_ms)
        .ok_or_else(ProviderFetchError::gemini_cli_not_ready)?;
    Ok((token, parsed.expiry_date))
}

/// Asks for the plan and project of the login. `None` when that failed: both are optional.
async fn request_gemini_plan(
    http: &reqwest::Client,
    access_token: &str,
    load_code_assist_url: &str,
) -> Option<GeminiPlan> {
    let resp = http
        .post(load_code_assist_url)
        .bearer_auth(access_token)
        .json(&json!({
            "metadata": {
                "ideType": "IDE_UNSPECIFIED",
                "platform": "PLATFORM_UNSPECIFIED",
                "pluginType": "GEMINI"
            }
        }))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let assist: LoadCodeAssistResponse = resp.json().await.ok()?;
    Some(GeminiPlan {
        companion_project: assist
            .cloudaicompanion_project
            .map(|project| project.trim().to_string())
            .filter(|project| !project.is_empty()),
        label: assist.current_tier.and_then(|tier| tier.name),
    })
}

/// Polls Gemini quota by re-reading `%USERPROFILE%\.gemini\oauth_creds.json` directly on every poll.
/// Never copies tokens into the vault and never refreshes OAuth tokens. Any legacy vault copy from
/// earlier versions is removed on first poll.
pub async fn fetch_gemini_cli_quota_from_home(
    http: &reqwest::Client,
    account: &ProviderAccount,
    home_dir: &Path,
    vault: &dyn CredentialVault,
    plan_cache: &GeminiPlanCache,
) -> Result<GeminiFetchOutcome, ProviderFetchError> {
    fetch_gemini_cli_quota_with_endpoints(
        http,
        account,
        home_dir,
        vault,
        plan_cache,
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
    plan_cache: &GeminiPlanCache,
    load_code_assist_url: &str,
    retrieve_user_quota_url: &str,
) -> Result<GeminiFetchOutcome, ProviderFetchError> {
    // Migrate upgraded CLI accounts: remove any legacy copied token from Windows Credential Manager.
    let _ = vault.delete_credentials(ProviderType::Gemini, &account.account_id);

    let now_ms = Utc::now().timestamp_millis();
    let (access_token, token_expiry_ms) = read_valid_gemini_cli_access_token(home_dir, now_ms)?;

    let plan = match plan_cache.get(token_expiry_ms) {
        Some(known) => known,
        None => {
            let asked = request_gemini_plan(http, &access_token, load_code_assist_url).await;
            plan_cache.set(token_expiry_ms.zip(asked.clone()));
            asked.unwrap_or_default()
        }
    };

    let body = match &plan.companion_project {
        Some(proj) => json!({ "project": proj }),
        None => json!({}),
    };

    let req = http
        .post(retrieve_user_quota_url)
        .bearer_auth(&access_token)
        .json(&body);
    let resp = send_checked(req, &GEMINI_CLI_POLICY, None)
        .await
        // The project may be the reason, so it is asked again with the next poll.
        .inspect_err(|_| plan_cache.set(None))?;
    let raw = read_text(resp, None).await?;
    let now = Utc::now();
    let now_iso = now.to_rfc3339();
    let snapshot = parse_gemini_quota_response(&account.account_id, &raw, now, &now_iso)?;

    Ok(GeminiFetchOutcome {
        snapshot,
        discovered_plan_label: plan.label,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AuthMethod;
    use crate::test_support::{sample_account, serve_once, serve_sequence, write_gemini_creds};
    use crate::vault::{AccountCredentials, InMemoryVault, VaultError};
    use tempfile::tempdir;

    fn sample_cli_account() -> ProviderAccount {
        let mut acct = sample_account(
            "acct-g-cli",
            ProviderType::Gemini,
            "Gemini CLI",
            AuthMethod::CliOauth,
        );
        acct.email_or_identifier = Some("~/.gemini/oauth_creds.json".to_string());
        acct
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

    #[tokio::test]
    async fn cli_poll_reads_file_directly_and_deletes_legacy_vault_copy() {
        let fake_home = tempdir().unwrap();
        let future_expiry = Utc::now().timestamp_millis() + 3_600_000;
        write_gemini_creds(fake_home.path(), "file-token-123", future_expiry);

        let acct = sample_cli_account();
        let vault = InMemoryVault::new();
        // Seed a legacy copied token in the vault; first poll must remove it and use the file instead.
        vault
            .put_credentials(
                ProviderType::Gemini,
                &acct.account_id,
                &AccountCredentials::ClaudeWebSession {
                    session_key: "stale-vault-token".to_string(),
                },
            )
            .unwrap();

        let (assist_url, assist_srv) = serve_once(
            "/rpc",
            "HTTP/1.1 200 OK",
            r#"{"cloudaicompanionProject":"proj-xyz","currentTier":{"name":"Google AI Pro"}}"#,
        )
        .await;
        let (quota_url, quota_srv) = serve_once(
            "/rpc",
            "HTTP/1.1 200 OK",
            r#"{"buckets":[{"modelId":"gemini-3.1-pro","remainingFraction":0.8,"resetTime":"2026-12-08T00:00:00Z"}]}"#,
        )
        .await;

        let outcome = fetch_gemini_cli_quota_with_endpoints(
            &reqwest::Client::new(),
            &acct,
            fake_home.path(),
            &vault,
            &GeminiPlanCache::default(),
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
    async fn plan_is_asked_once_per_access_token_and_after_a_refused_poll() {
        const OK: &str = "HTTP/1.1 200 OK";
        const QUOTA: &str = r#"{"buckets":[{"modelId":"gemini-3.1-pro","remainingFraction":0.8}]}"#;
        let (assist_url, assist_srv) = serve_sequence(vec![
            (OK, r#"{"currentTier":{"name":"Pro"}}"#),
            (OK, r#"{"currentTier":{"name":"Ultra"}}"#),
            (OK, r#"{"currentTier":{"name":"Free"}}"#),
        ])
        .await;
        let (quota_url, _quota_srv) = serve_sequence(vec![
            (OK, QUOTA),
            (OK, QUOTA),
            (OK, QUOTA),
            ("HTTP/1.1 500 Internal Server Error", "{}"),
            (OK, QUOTA),
        ])
        .await;
        let (http, home, vault, cache) = (
            reqwest::Client::new(),
            tempdir().unwrap(),
            InMemoryVault::new(),
            GeminiPlanCache::default(),
        );
        let account = sample_cli_account();
        let poll = || async {
            fetch_gemini_cli_quota_with_endpoints(
                &http, &account, home.path(), &vault, &cache, &assist_url, &quota_url,
            )
            .await
            .map(|outcome| outcome.discovered_plan_label.unwrap_or_default())
        };

        let expiry = Utc::now().timestamp_millis() + 3_600_000;
        write_gemini_creds(home.path(), "token-1", expiry);
        assert_eq!(poll().await.unwrap(), "Pro");
        assert_eq!(poll().await.unwrap(), "Pro");

        // Gemini CLI renewed its token.
        write_gemini_creds(home.path(), "token-2", expiry + 1);
        assert_eq!(poll().await.unwrap(), "Ultra");

        assert!(poll().await.is_err());
        assert_eq!(poll().await.unwrap(), "Free");
        assert_eq!(assist_srv.await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn expired_cli_token_returns_source_not_running_hint_without_refresh() {
        let fake_home = tempdir().unwrap();
        let past_expiry = Utc::now().timestamp_millis() - 10_000;
        write_gemini_creds(fake_home.path(), "expired-token", past_expiry);

        let acct = sample_cli_account();
        let vault = InMemoryVault::new();
        let err = fetch_gemini_cli_quota_from_home(
            &reqwest::Client::new(),
            &acct,
            fake_home.path(),
            &vault,
            &GeminiPlanCache::default(),
        )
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
