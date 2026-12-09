use crate::models::{AccountQuotaSnapshot, ProviderAccount, ProviderType, QuotaWindow, WindowKind};
use crate::net_diag::describe_reqwest_error;
use crate::providers::cli_creds::load_claude_cli;
use crate::providers::{
    read_text, send_checked, ProviderFetchError, StatusPolicy, UnauthorizedAction,
};
use crate::vault::{AccountCredentials, CredentialVault};
use chrono::Utc;
use serde::Deserialize;
use std::path::Path;

pub const CLAUDE_CLI_REFRESH_HINT: &str = "Claude Code를 실행하면 갱신됩니다";
const CLAUDE_OAUTH_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

const BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

const CLAUDE_WEB_POLICY: StatusPolicy = StatusPolicy {
    unauthorized: UnauthorizedAction::AuthExpired,
    honor_429: true,
    error_prefix: None,
    connect_as_not_running: None,
};

const CLAUDE_CLI_POLICY: StatusPolicy = StatusPolicy {
    unauthorized: UnauthorizedAction::SourceNotRunning(CLAUDE_CLI_REFRESH_HINT),
    honor_429: true,
    error_prefix: None,
    connect_as_not_running: None,
};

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
                           model_tag: Option<&str>,
                           raw: Option<ClaudeWindowRaw>| {
        if let Some(w) = raw {
            if let Some(util) = w.utilization {
                windows.push(QuotaWindow::from_used_percent(
                    id,
                    label,
                    short_label,
                    kind,
                    util,
                    w.resets_at,
                    model_tag.map(str::to_string),
                ));
            }
        }
    };

    push_window(
        "five_hour",
        "5h 세션 한도",
        "5h",
        WindowKind::Rolling5h,
        None,
        parsed.five_hour,
    );
    push_window(
        "seven_day",
        "7d 주간 전체",
        "7d",
        WindowKind::Weekly7d,
        None,
        parsed.seven_day,
    );
    push_window(
        "seven_day_opus",
        "7d Opus",
        "Opus",
        WindowKind::Weekly7d,
        Some("Opus"),
        parsed.seven_day_opus,
    );
    push_window(
        "seven_day_sonnet",
        "7d Sonnet",
        "Sonnet",
        WindowKind::Weekly7d,
        Some("Sonnet"),
        parsed.seven_day_sonnet,
    );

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
            let mut extra_win = QuotaWindow::from_used_percent(
                "extra_usage",
                "추가 사용량 (Extra)",
                "Extra",
                WindowKind::MonthlyExtra,
                util,
                None,
                None,
            );
            extra_win.extra_credits_used_usd = Some((used_cents / 100.0).max(0.0));
            extra_win.extra_credits_limit_usd = if limit_cents > 0.0 {
                Some(limit_cents / 100.0)
            } else {
                None
            };
            windows.push(extra_win);
        }
    }

    // AccountQuotaSnapshot::fresh explicitly excludes MonthlyExtra from peak_used_percent (§1.4).
    Ok(AccountQuotaSnapshot::fresh(
        account_id,
        ProviderType::Claude,
        fetched_at_iso,
        windows,
    ))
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

/// Reads `%USERPROFILE%\.claude\.credentials.json` strictly read-only.
/// Never refreshes tokens (refreshing rotates Claude Code's refresh token and logs the CLI out).
/// Returns `SourceNotRunning(CLAUDE_CLI_REFRESH_HINT)` when missing, unreadable, empty, or expired.
fn read_valid_claude_cli_access_token(
    home_dir: &Path,
    now_ms: i64,
) -> Result<(String, Option<String>), ProviderFetchError> {
    let oauth = load_claude_cli(home_dir).map_err(|_| ProviderFetchError::claude_cli_not_ready())?;
    let token = oauth
        .valid_access_token(now_ms)
        .ok_or_else(ProviderFetchError::claude_cli_not_ready)?;

    let discovered_plan_label =
        if oauth.subscription_type.is_some() || oauth.rate_limit_tier.is_some() {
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
    let (access_token, discovered_plan_label) =
        read_valid_claude_cli_access_token(home_dir, now_ms)?;

    let req = http
        .get(usage_url)
        .bearer_auth(access_token.trim())
        .header("anthropic-beta", "oauth-2025-04-20")
        .header(reqwest::header::ACCEPT, "application/json");
    let resp = send_checked(req, &CLAUDE_CLI_POLICY, None).await?;
    let raw = read_text(resp, None).await?;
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
                let org_req = http
                    .get("https://claude.ai/api/organizations")
                    .header(reqwest::header::COOKIE, &cookie_header)
                    .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
                    .header(reqwest::header::ACCEPT, "application/json");
                let org_resp = send_checked(org_req, &CLAUDE_WEB_POLICY, None).await?;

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
            let usage_req = http
                .get(&usage_url)
                .header(reqwest::header::COOKIE, &cookie_header)
                .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
                .header(reqwest::header::ACCEPT, "application/json");
            let usage_resp = send_checked(usage_req, &CLAUDE_WEB_POLICY, None).await?;
            let raw = read_text(usage_resp, None).await?;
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
            let req = http
                .get(CLAUDE_OAUTH_USAGE_URL)
                .bearer_auth(access_token.trim())
                .header("anthropic-beta", "oauth-2025-04-20")
                .header(reqwest::header::ACCEPT, "application/json");
            let resp = send_checked(req, &CLAUDE_WEB_POLICY, None).await?;
            let raw = read_text(resp, None).await?;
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
    use std::fs;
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

        // Verify MonthlyExtra is explicitly excluded from peak_used_percent even if higher (X6)
        let higher_extra = r#"{
          "five_hour": { "utilization": 30.0, "resets_at": "2026-12-07T07:30:00Z" },
          "extra_usage": { "is_enabled": true, "monthly_limit": 1000, "used_credits": 950, "utilization": 95.0 }
        }"#;
        let snap2 = parse_claude_usage_response("acct-c2", higher_extra, "2026-12-07T03:00:00Z").unwrap();
        assert_eq!(snap2.peak_used_percent, 30.0);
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
