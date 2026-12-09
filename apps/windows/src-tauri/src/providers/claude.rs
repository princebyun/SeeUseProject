use crate::models::{AccountQuotaSnapshot, ProviderAccount, ProviderType, QuotaWindow, WindowKind};
use crate::net_diag::describe_reqwest_error;
use crate::providers::{clamp_pct, parse_retry_after_header, ProviderFetchError};
use crate::vault::{AccountCredentials, CredentialVault};
use chrono::Utc;
use serde::Deserialize;
use std::fs;
use std::path::Path;

pub const CLAUDE_CLI_REFRESH_HINT: &str = "Claude Code를 실행하면 갱신됩니다";
const CLAUDE_OAUTH_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

const BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeCliCredentialsFile {
    claude_ai_oauth: Option<ClaudeCliOauthSection>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeCliOauthSection {
    access_token: Option<String>,
    expires_at: Option<i64>,
    subscription_type: Option<String>,
    rate_limit_tier: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClaudeOrganization {
    uuid: String,
    #[allow(dead_code)]
    name: Option<String>,
    rate_limit_tier: Option<String>,
    #[serde(default)]
    capabilities: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ClaudeWindowRaw {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClaudeExtraUsageRaw {
    #[serde(default)]
    is_enabled: bool,
    monthly_limit: Option<f64>,
    used_credits: Option<f64>,
    utilization: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ClaudeUsageResponse {
    five_hour: Option<ClaudeWindowRaw>,
    seven_day: Option<ClaudeWindowRaw>,
    seven_day_opus: Option<ClaudeWindowRaw>,
    seven_day_sonnet: Option<ClaudeWindowRaw>,
    extra_usage: Option<ClaudeExtraUsageRaw>,
}

pub struct ClaudeFetchOutcome {
    pub snapshot: AccountQuotaSnapshot,
    pub discovered_org_id: Option<String>,
    pub discovered_plan_label: Option<String>,
}

pub fn parse_claude_usage_response(
    account_id: &str,
    raw_json: &str,
    fetched_at_iso: &str,
) -> Result<AccountQuotaSnapshot, ProviderFetchError> {
    let parsed: ClaudeUsageResponse =
        serde_json::from_str(raw_json).map_err(|e| ProviderFetchError::Parse(e.to_string()))?;

    let mut windows = Vec::new();

    let mut push_window = |id: &str,
                           label: &str,
                           short_label: &str,
                           kind: WindowKind,
                           cycle_sec: u64,
                           model_tag: Option<&str>,
                           raw: Option<ClaudeWindowRaw>| {
        if let Some(w) = raw {
            if let Some(util) = w.utilization {
                let used = clamp_pct(util);
                windows.push(QuotaWindow {
                    window_id: id.to_string(),
                    label: label.to_string(),
                    short_label: short_label.to_string(),
                    window_kind: kind,
                    cycle_duration_seconds: Some(cycle_sec),
                    used_percent: used,
                    remaining_percent: clamp_pct(100.0 - used),
                    resets_at: w.resets_at,
                    model_tag: model_tag.map(str::to_string),
                    extra_credits_used_usd: None,
                    extra_credits_limit_usd: None,
                });
            }
        }
    };

    push_window(
        "five_hour",
        "5h 세션 한도",
        "5h",
        WindowKind::Rolling5h,
        18_000,
        None,
        parsed.five_hour,
    );
    push_window(
        "seven_day",
        "7d 주간 전체",
        "7d",
        WindowKind::Weekly7d,
        604_800,
        None,
        parsed.seven_day,
    );
    push_window(
        "seven_day_opus",
        "7d Opus",
        "Opus",
        WindowKind::Weekly7d,
        604_800,
        Some("Opus"),
        parsed.seven_day_opus,
    );
    push_window(
        "seven_day_sonnet",
        "7d Sonnet",
        "Sonnet",
        WindowKind::Weekly7d,
        604_800,
        Some("Sonnet"),
        parsed.seven_day_sonnet,
    );

    let peak_used_percent = windows
        .iter()
        .map(|w| w.used_percent)
        .fold(0.0_f64, f64::max);

    if let Some(extra) = parsed.extra_usage {
        if extra.is_enabled {
            let used_cents = extra.used_credits.unwrap_or(0.0);
            let limit_cents = extra.monthly_limit.unwrap_or(0.0);
            let util = extra.utilization.unwrap_or_else(|| {
                if limit_cents > 0.0 {
                    (used_cents / limit_cents) * 100.0
                } else {
                    0.0
                }
            });
            let used = clamp_pct(util);
            windows.push(QuotaWindow {
                window_id: "extra_usage".to_string(),
                label: "추가 사용량 (Extra)".to_string(),
                short_label: "Extra".to_string(),
                window_kind: WindowKind::MonthlyExtra,
                cycle_duration_seconds: Some(2_592_000),
                used_percent: used,
                remaining_percent: clamp_pct(100.0 - used),
                resets_at: None,
                model_tag: None,
                extra_credits_used_usd: Some((used_cents / 100.0).max(0.0)),
                extra_credits_limit_usd: if limit_cents > 0.0 {
                    Some(limit_cents / 100.0)
                } else {
                    None
                },
            });
        }
    }

    Ok(AccountQuotaSnapshot {
        account_id: account_id.to_string(),
        provider: ProviderType::Claude,
        fetched_at: fetched_at_iso.to_string(),
        windows,
        peak_used_percent,
        is_stale: false,
        error_message: None,
    })
}

fn select_best_organization(orgs: &[ClaudeOrganization]) -> Option<&ClaudeOrganization> {
    orgs.iter()
        .max_by_key(|org| {
            let mut score = 0;
            if org.capabilities.iter().any(|c| c.contains("claude_max")) {
                score += 100;
            }
            if org.capabilities.iter().any(|c| c.contains("claude_pro")) {
                score += 60;
            }
            if org.capabilities.iter().any(|c| c == "chat") {
                score += 20;
            }
            score
        })
}

fn map_status_error(resp: &reqwest::Response) -> Option<ProviderFetchError> {
    let status = resp.status();
    if status.is_success() {
        return None;
    }
    let code = status.as_u16();
    if code == 429 {
        return Some(ProviderFetchError::RateLimited {
            retry_after_seconds: parse_retry_after_header(resp.headers(), Utc::now()),
        });
    }
    if code == 401 || code == 403 {
        return Some(ProviderFetchError::AuthExpired(format!("HTTP {code}")));
    }
    if code >= 500 {
        return Some(ProviderFetchError::ServerError(code));
    }
    Some(ProviderFetchError::Network(format!("HTTP {code}")))
}

fn map_cli_status_error(resp: &reqwest::Response) -> Option<ProviderFetchError> {
    let status = resp.status();
    if status.is_success() {
        return None;
    }
    let code = status.as_u16();
    if code == 429 {
        return Some(ProviderFetchError::RateLimited {
            retry_after_seconds: parse_retry_after_header(resp.headers(), Utc::now()),
        });
    }
    if code == 401 || code == 403 {
        // Read-only Claude CLI source: stay active with refresh hint so recovery is automatic
        // when Claude Code rotates ~/.claude/.credentials.json.
        return Some(ProviderFetchError::SourceNotRunning(
            CLAUDE_CLI_REFRESH_HINT.to_string(),
        ));
    }
    if code >= 500 {
        return Some(ProviderFetchError::ServerError(code));
    }
    Some(ProviderFetchError::Network(format!("HTTP {code}")))
}

/// Reads `%USERPROFILE%\.claude\.credentials.json` strictly read-only.
/// Never refreshes tokens (refreshing rotates Claude Code's refresh token and logs the CLI out).
/// Returns `SourceNotRunning(CLAUDE_CLI_REFRESH_HINT)` when missing, unreadable, empty, or expired.
fn read_valid_claude_cli_access_token(
    home_dir: &Path,
    now_ms: i64,
) -> Result<(String, Option<String>), ProviderFetchError> {
    let path = home_dir.join(".claude").join(".credentials.json");
    let raw = fs::read_to_string(&path)
        .map_err(|_| ProviderFetchError::SourceNotRunning(CLAUDE_CLI_REFRESH_HINT.to_string()))?;
    let parsed: ClaudeCliCredentialsFile = serde_json::from_str(&raw)
        .map_err(|_| ProviderFetchError::SourceNotRunning(CLAUDE_CLI_REFRESH_HINT.to_string()))?;
    let oauth = parsed
        .claude_ai_oauth
        .ok_or_else(|| ProviderFetchError::SourceNotRunning(CLAUDE_CLI_REFRESH_HINT.to_string()))?;

    let token = oauth
        .access_token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| {
            ProviderFetchError::SourceNotRunning(CLAUDE_CLI_REFRESH_HINT.to_string())
        })?;

    if let Some(expiry_ms) = oauth.expires_at {
        if now_ms >= expiry_ms {
            return Err(ProviderFetchError::SourceNotRunning(
                CLAUDE_CLI_REFRESH_HINT.to_string(),
            ));
        }
    }

    let discovered_plan_label = if oauth.subscription_type.is_some() || oauth.rate_limit_tier.is_some() {
        let (label, _) = crate::auth::infer_claude_plan(
            oauth.subscription_type.as_deref(),
            oauth.rate_limit_tier.as_deref(),
        );
        Some(label)
    } else {
        None
    };

    Ok((token, discovered_plan_label))
}

/// Polls Claude CLI quota by re-reading `%USERPROFILE%\.claude\.credentials.json` on every poll.
/// Never copies tokens into the vault and never refreshes them. Any legacy vault copy from
/// earlier versions is deleted on first poll.
pub async fn fetch_claude_cli_quota_from_home(
    http: &reqwest::Client,
    account: &ProviderAccount,
    home_dir: &Path,
    vault: &dyn CredentialVault,
) -> Result<ClaudeFetchOutcome, ProviderFetchError> {
    fetch_claude_cli_quota_with_endpoint(http, account, home_dir, vault, CLAUDE_OAUTH_USAGE_URL)
        .await
}

async fn fetch_claude_cli_quota_with_endpoint(
    http: &reqwest::Client,
    account: &ProviderAccount,
    home_dir: &Path,
    vault: &dyn CredentialVault,
    usage_url: &str,
) -> Result<ClaudeFetchOutcome, ProviderFetchError> {
    // Migrate upgraded CLI accounts: remove any legacy copied token from Windows Credential Manager.
    let _ = vault.delete_credentials(ProviderType::Claude, &account.account_id);

    let now_ms = Utc::now().timestamp_millis();
    let (access_token, discovered_plan_label) = read_valid_claude_cli_access_token(home_dir, now_ms)?;

    let resp = http
        .get(usage_url)
        .bearer_auth(access_token.trim())
        .header("anthropic-beta", "oauth-2025-04-20")
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;

    if let Some(err) = map_cli_status_error(&resp) {
        return Err(err);
    }

    let raw = resp
        .text()
        .await
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;
    let now_iso = Utc::now().to_rfc3339();
    let snapshot = parse_claude_usage_response(&account.account_id, &raw, &now_iso)?;

    Ok(ClaudeFetchOutcome {
        snapshot,
        discovered_org_id: None,
        discovered_plan_label,
    })
}

pub async fn fetch_claude_quota(
    http: &reqwest::Client,
    account: &ProviderAccount,
    creds: &AccountCredentials,
) -> Result<ClaudeFetchOutcome, ProviderFetchError> {
    match creds {
        // Strategy A (Primary): claude.ai/api/organizations/{org_id}/usage
        AccountCredentials::ClaudeWebSession { session_key } => {
            let cookie_header = format!("sessionKey={}", session_key.trim());
            let mut discovered_org_id = None;
            let mut discovered_plan_label = None;

            let org_id = if let Some(existing_org) = &account.organization_id {
                existing_org.clone()
            } else {
                let org_resp = http
                    .get("https://claude.ai/api/organizations")
                    .header(reqwest::header::COOKIE, &cookie_header)
                    .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
                    .header(reqwest::header::ACCEPT, "application/json")
                    .send()
                    .await
                    .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;

                if let Some(err) = map_status_error(&org_resp) {
                    return Err(err);
                }

                let orgs: Vec<ClaudeOrganization> = org_resp
                    .json()
                    .await
                    .map_err(|e| ProviderFetchError::Parse(describe_reqwest_error(&e)))?;
                let chosen = select_best_organization(&orgs).ok_or_else(|| {
                    ProviderFetchError::Parse("no Claude organizations found for session".into())
                })?;

                discovered_org_id = Some(chosen.uuid.clone());
                if let Some(tier) = &chosen.rate_limit_tier {
                    let (plan_name, _) = crate::auth::infer_claude_plan(None, Some(tier));
                    discovered_plan_label = Some(plan_name);
                }
                chosen.uuid.clone()
            };

            let usage_url = format!("https://claude.ai/api/organizations/{org_id}/usage");
            let usage_resp = http
                .get(&usage_url)
                .header(reqwest::header::COOKIE, &cookie_header)
                .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
                .header(reqwest::header::ACCEPT, "application/json")
                .send()
                .await
                .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;

            if let Some(err) = map_status_error(&usage_resp) {
                return Err(err);
            }

            let raw = usage_resp
                .text()
                .await
                .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;
            let now_iso = Utc::now().to_rfc3339();
            let snapshot = parse_claude_usage_response(&account.account_id, &raw, &now_iso)?;

            Ok(ClaudeFetchOutcome {
                snapshot,
                discovered_org_id,
                discovered_plan_label,
            })
        }

        // Strategy B (Secondary Fallback): api.anthropic.com/api/oauth/usage
        AccountCredentials::ClaudeOauth { access_token, .. } => {
            let resp = http
                .get("https://api.anthropic.com/api/oauth/usage")
                .bearer_auth(access_token.trim())
                .header("anthropic-beta", "oauth-2025-04-20")
                .header(reqwest::header::ACCEPT, "application/json")
                .send()
                .await
                .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;

            if let Some(err) = map_status_error(&resp) {
                return Err(err);
            }

            let raw = resp
                .text()
                .await
                .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;
            let now_iso = Utc::now().to_rfc3339();
            let snapshot = parse_claude_usage_response(&account.account_id, &raw, &now_iso)?;

            Ok(ClaudeFetchOutcome {
                snapshot,
                discovered_org_id: None,
                discovered_plan_label: None,
            })
        }

        _ => Err(ProviderFetchError::AuthExpired(
            "mismatched credential kind for Claude account".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthMethod, AuthStatus};
    use crate::vault::{InMemoryVault, VaultError};
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn sample_claude_cli_account() -> ProviderAccount {
        ProviderAccount {
            account_id: "acct-claude-cli".to_string(),
            provider: ProviderType::Claude,
            alias: "Claude CLI".to_string(),
            email_or_identifier: Some("~/.claude/.credentials.json (읽기 전용)".to_string()),
            organization_id: None,
            auth_method: AuthMethod::CliOauth,
            plan_label: Some("Claude Max (5x)".to_string()),
            monthly_subscription_usd: 100.0,
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: "2026-12-09T00:00:00Z".to_string(),
            last_success_at: None,
            backoff_until: None,
        }
    }

    async fn serve_once(status_line: &'static str, body: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/api/oauth/usage");
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let response = format!(
                "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&raw).into_owned()
        });
        (url, handle)
    }

    #[test]
    fn parses_claude_usage_with_opus_sonnet_and_extra_usage() {
        let json = r#"{
          "five_hour": {
            "utilization": 64.5,
            "resets_at": "2026-12-07T07:30:00.000000+00:00"
          },
          "seven_day": {
            "utilization": 82.0,
            "resets_at": "2026-12-11T01:00:00.000000+00:00"
          },
          "seven_day_opus": null,
          "seven_day_sonnet": {
            "utilization": 29.0,
            "resets_at": "2026-12-12T04:00:00.000000+00:00"
          },
          "extra_usage": {
            "is_enabled": true,
            "monthly_limit": 5000,
            "used_credits": 1250,
            "utilization": 25.0
          }
        }"#;

        let snap = parse_claude_usage_response("acct-c1", json, "2026-12-07T03:00:00Z").unwrap();
        assert_eq!(snap.windows.len(), 4);
        assert_eq!(snap.peak_used_percent, 82.0);
        assert_eq!(snap.windows[0].window_id, "five_hour");
        assert_eq!(snap.windows[0].remaining_percent, 35.5);
        assert_eq!(snap.windows[2].window_id, "seven_day_sonnet");
        assert_eq!(snap.windows[3].window_id, "extra_usage");
        assert_eq!(snap.windows[3].extra_credits_used_usd, Some(12.5));
        assert_eq!(snap.windows[3].extra_credits_limit_usd, Some(50.0));
    }

    #[tokio::test]
    async fn cli_poll_reads_current_file_token_and_deletes_legacy_vault_copy() {
        let home = tempdir().unwrap();
        let claude_dir = home.path().join(".claude");
        fs::create_dir_all(&claude_dir).unwrap();
        let future_ms = Utc::now().timestamp_millis() + 3_600_000;
        fs::write(
            claude_dir.join(".credentials.json"),
            format!(
                r#"{{
                  "claudeAiOauth": {{
                    "accessToken": "fresh-rotated-cli-token",
                    "refreshToken": "do-not-use-refresh",
                    "expiresAt": {future_ms},
                    "subscriptionType": "max",
                    "rateLimitTier": "default_claude_max_5x"
                  }}
                }}"#
            ),
        )
        .unwrap();

        let acct = sample_claude_cli_account();
        let vault = InMemoryVault::new();
        // Seed a stale legacy vault copy to prove it gets ignored AND purged on poll.
        vault
            .put_credentials(
                ProviderType::Claude,
                &acct.account_id,
                &AccountCredentials::ClaudeOauth {
                    access_token: "stale-vault-token".to_string(),
                    refresh_token: Some("stale-refresh".to_string()),
                    expires_at_ms: Some(1_000),
                },
            )
            .unwrap();

        let (url, server) = serve_once(
            "HTTP/1.1 200 OK",
            r#"{"five_hour":{"utilization":22.0,"resets_at":"2026-12-09T12:00:00+00:00"}}"#,
        )
        .await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let outcome =
            fetch_claude_cli_quota_with_endpoint(&http, &acct, home.path(), &vault, &url)
                .await
                .unwrap();

        let req = server.await.unwrap();
        assert!(req.contains("Authorization: Bearer fresh-rotated-cli-token") || req.to_ascii_lowercase().contains("authorization: bearer fresh-rotated-cli-token"));
        assert!(!req.contains("stale-vault-token"));
        assert_eq!(outcome.snapshot.windows.len(), 1);
        assert_eq!(outcome.snapshot.windows[0].used_percent, 22.0);
        // Legacy vault entry must be deleted.
        assert!(matches!(
            vault.get_credentials(ProviderType::Claude, &acct.account_id),
            Err(VaultError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn expired_cli_token_returns_source_not_running_hint_without_refresh() {
        let home = tempdir().unwrap();
        let claude_dir = home.path().join(".claude");
        fs::create_dir_all(&claude_dir).unwrap();
        let past_ms = Utc::now().timestamp_millis() - 60_000;
        fs::write(
            claude_dir.join(".credentials.json"),
            format!(
                r#"{{
                  "claudeAiOauth": {{
                    "accessToken": "expired-token",
                    "refreshToken": "should-never-be-used",
                    "expiresAt": {past_ms}
                  }}
                }}"#
            ),
        )
        .unwrap();

        let acct = sample_claude_cli_account();
        let vault = InMemoryVault::new();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let err = fetch_claude_cli_quota_with_endpoint(
            &http,
            &acct,
            home.path(),
            &vault,
            "http://127.0.0.1:1/unreachable",
        )
        .await
        .err()
        .expect("expired file token must return SourceNotRunning");

        match err {
            ProviderFetchError::SourceNotRunning(msg) => assert_eq!(msg, CLAUDE_CLI_REFRESH_HINT),
            other => panic!("expected SourceNotRunning, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn cli_401_returns_source_not_running_hint_not_auth_expired() {
        let home = tempdir().unwrap();
        let claude_dir = home.path().join(".claude");
        fs::create_dir_all(&claude_dir).unwrap();
        let future_ms = Utc::now().timestamp_millis() + 3_600_000;
        fs::write(
            claude_dir.join(".credentials.json"),
            format!(
                r#"{{"claudeAiOauth":{{"accessToken":"revoked-token","expiresAt":{future_ms}}}}}"#
            ),
        )
        .unwrap();

        let acct = sample_claude_cli_account();
        let vault = InMemoryVault::new();
        let (url, server) = serve_once("HTTP/1.1 401 Unauthorized", r#"{"error":"unauthorized"}"#).await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let err = fetch_claude_cli_quota_with_endpoint(&http, &acct, home.path(), &vault, &url)
            .await
            .err()
            .expect("401 must return error");
        server.await.unwrap();

        match err {
            ProviderFetchError::SourceNotRunning(msg) => assert_eq!(msg, CLAUDE_CLI_REFRESH_HINT),
            other => panic!("expected SourceNotRunning on CLI 401, got {other:?}"),
        }
    }
}
