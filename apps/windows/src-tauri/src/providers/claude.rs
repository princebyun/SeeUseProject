use crate::models::{AccountQuotaSnapshot, ProviderAccount, ProviderType, QuotaWindow, WindowKind};
use crate::providers::cli_creds::load_claude_cli;
use crate::providers::{
    read_text, send_checked, ProviderFetchError, StatusPolicy, UnauthorizedAction,
};
use crate::reset_time::normalize_reset_iso;
use crate::vault::{AccountCredentials, CredentialVault};
use chrono::Utc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const CLAUDE_CLI_REFRESH_HINT: &str = "Claude Code를 실행하면 갱신됩니다";
const CLAUDE_WEB_ORIGIN: &str = "https://claude.ai";
const CLAUDE_OAUTH_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

/// Honest client identification for `api.anthropic.com` (T14.2). Never send Claude Code's own
/// User-Agent: impersonating the official client to slip past its rate limit is not allowed.
const USAGEPULSE_USER_AGENT: &str = concat!("UsagePulse/", env!("CARGO_PKG_VERSION"));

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

/// One organization of a claude.ai login, offered for selection on the account card (T23.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeOrganizationOption {
    pub id: String,
    pub name: Option<String>,
    /// Plan named by the organization itself, when it is known.
    pub plan_label: Option<String>,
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
                    w.resets_at.as_deref().map(normalize_reset_iso),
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

/// Plan of a claude.ai organization, or `None` when neither its tier nor its capabilities name one:
/// guessing would show a wrong plan and subscription price.
fn infer_organization_plan(org: &ClaudeOrganization) -> Option<String> {
    let tier = org.rate_limit_tier.as_deref().unwrap_or_default().to_ascii_lowercase();
    let has_capability = |name: &str| org.capabilities.iter().any(|c| c.contains(name));
    let subscription = if tier.contains("max") || has_capability("claude_max") {
        "max"
    } else if tier.contains("team") {
        "team"
    } else if tier.contains("pro") || has_capability("claude_pro") {
        "pro"
    } else if tier.contains("5x") || tier.contains("20x") {
        "max"
    } else {
        return None;
    };
    Some(crate::auth::infer_claude_plan(Some(subscription), Some(&tier)).0)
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
        .header(reqwest::header::USER_AGENT, USAGEPULSE_USER_AGENT)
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

async fn claude_web_get(
    http: &reqwest::Client,
    url: &str,
    session_key: &str,
) -> Result<String, ProviderFetchError> {
    let req = http
        .get(url)
        .header(
            reqwest::header::COOKIE,
            format!("sessionKey={}", session_key.trim()),
        )
        .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
        .header(reqwest::header::ACCEPT, "application/json");
    read_text(send_checked(req, &CLAUDE_WEB_POLICY, None).await?, None).await
}

async fn fetch_claude_organizations_at(
    http: &reqwest::Client,
    session_key: &str,
    origin: &str,
) -> Result<Vec<ClaudeOrganization>, ProviderFetchError> {
    let raw = claude_web_get(http, &format!("{origin}/api/organizations"), session_key).await?;
    serde_json::from_str(&raw).map_err(|e| ProviderFetchError::Parse(e.to_string()))
}

/// Lists the organizations of a web session so the user can choose which one to monitor.
pub async fn list_claude_organizations(
    http: &reqwest::Client,
    session_key: &str,
) -> Result<Vec<ClaudeOrganizationOption>, ProviderFetchError> {
    let orgs = fetch_claude_organizations_at(http, session_key, CLAUDE_WEB_ORIGIN).await?;
    Ok(orgs
        .into_iter()
        .map(|org| ClaudeOrganizationOption {
            plan_label: infer_organization_plan(&org),
            id: org.uuid,
            name: org.name,
        })
        .collect())
}

/// Polls the saved organization, or looks it up first. When the saved one is refused (`403`) or gone
/// (`404`), the organizations are listed once more before the poll fails: the user may have left it
/// or signed in with another login (T23.2). While the login still belongs to the saved one, the
/// refusal is reported instead of silently showing the limits of another organization (T23.5).
async fn fetch_claude_web_quota_at(
    http: &reqwest::Client,
    account: &ProviderAccount,
    session_key: &str,
    origin: &str,
) -> Result<ClaudeFetchOutcome, ProviderFetchError> {
    let usage_url = |org_id: &str| format!("{origin}/api/organizations/{org_id}/usage");
    let parse =
        |raw: &str| parse_claude_usage_response(&account.account_id, raw, &Utc::now().to_rfc3339());

    let saved_org = account.organization_id.as_deref().filter(|id| !id.is_empty());
    let mut refusal = None;
    if let Some(org_id) = saved_org {
        match claude_web_get(http, &usage_url(org_id), session_key).await {
            Ok(raw) => {
                return Ok(ClaudeFetchOutcome {
                    snapshot: parse(&raw)?,
                    discovered_org_id: None,
                    discovered_plan_label: None,
                })
            }
            Err(
                err @ (ProviderFetchError::AuthExpired(_)
                | ProviderFetchError::UnexpectedStatus { code: 404, .. }),
            ) => refusal = Some(err),
            Err(err) => return Err(err),
        }
    }

    let orgs = fetch_claude_organizations_at(http, session_key, origin).await?;
    if let Some(err) = refusal {
        if orgs.iter().any(|org| saved_org == Some(org.uuid.as_str())) {
            return Err(err);
        }
    }
    let chosen = select_best_organization(&orgs).ok_or_else(|| {
        ProviderFetchError::Parse("no Claude organizations found for session".into())
    })?;
    let raw = claude_web_get(http, &usage_url(&chosen.uuid), session_key).await?;
    Ok(ClaudeFetchOutcome {
        snapshot: parse(&raw)?,
        discovered_org_id: Some(chosen.uuid.clone()),
        discovered_plan_label: infer_organization_plan(chosen),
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
            fetch_claude_web_quota_at(http, account, session_key, CLAUDE_WEB_ORIGIN).await
        }

        // Strategy B (Secondary Fallback): api.anthropic.com/api/oauth/usage
        AccountCredentials::ClaudeOauth { access_token, .. } => {
            let req = http
                .get(CLAUDE_OAUTH_USAGE_URL)
                .bearer_auth(access_token.trim())
                .header("anthropic-beta", "oauth-2025-04-20")
                .header(reqwest::header::USER_AGENT, USAGEPULSE_USER_AGENT)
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
    use crate::models::AuthMethod;
    use crate::test_support::{sample_account, serve_once, serve_sequence, write_claude_creds};
    use crate::vault::{InMemoryVault, VaultError};
    use tempfile::tempdir;

    fn sample_claude_cli_account() -> ProviderAccount {
        let mut acct = sample_account(
            "acct-claude-cli",
            ProviderType::Claude,
            "Claude CLI",
            AuthMethod::CliOauth,
        );
        acct.email_or_identifier = Some("~/.claude/.credentials.json (읽기 전용)".to_string());
        acct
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

    const USAGE_OK: (&str, &str) = (
        "HTTP/1.1 200 OK",
        r#"{"five_hour":{"utilization":22.0,"resets_at":"2026-12-09T12:00:00+00:00"}}"#,
    );
    const FORBIDDEN: (&str, &str) = ("HTTP/1.1 403 Forbidden", "{}");

    /// Polls a web account saved with `saved_org` and returns the outcome and the requested paths.
    async fn poll_web_account(
        saved_org: Option<&str>,
        responses: Vec<(&'static str, &'static str)>,
    ) -> (Result<ClaudeFetchOutcome, ProviderFetchError>, Vec<String>) {
        let mut acct =
            sample_account("web-1", ProviderType::Claude, "Web", AuthMethod::WebSession);
        acct.organization_id = saved_org.map(str::to_string);
        let (origin, server) = serve_sequence(responses).await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let result = fetch_claude_web_quota_at(&http, &acct, " key ", &origin).await;
        let paths = server
            .await
            .unwrap()
            .iter()
            .map(|raw| raw.split_whitespace().nth(1).unwrap().to_string())
            .collect();
        (result, paths)
    }

    #[tokio::test]
    async fn refused_saved_organization_is_looked_up_again_once() {
        let orgs = (
            "HTTP/1.1 200 OK",
            r#"[{"uuid":"new-org","rate_limit_tier":"default_claude_max_20x","capabilities":["chat","claude_max"]}]"#,
        );
        for refusal in [FORBIDDEN, ("HTTP/1.1 404 Not Found", "{}")] {
            let (result, paths) =
                poll_web_account(Some("old-org"), vec![refusal, orgs, USAGE_OK]).await;
            let outcome = result.unwrap();
            assert_eq!(outcome.discovered_org_id.as_deref(), Some("new-org"));
            assert_eq!(outcome.discovered_plan_label.as_deref(), Some("Claude Max (20x)"));
            assert_eq!(
                paths,
                [
                    "/api/organizations/old-org/usage",
                    "/api/organizations",
                    "/api/organizations/new-org/usage"
                ]
            );
        }

        // Still a member of the saved organization: the refusal stands, even when another
        // organization of the login looks better.
        let two_orgs = (
            "HTTP/1.1 200 OK",
            r#"[{"uuid":"new-org","capabilities":["claude_max"]},{"uuid":"old-org","capabilities":["chat"]}]"#,
        );
        let (result, paths) = poll_web_account(Some("old-org"), vec![FORBIDDEN, two_orgs]).await;
        assert!(matches!(result, Err(ProviderFetchError::AuthExpired(_))));
        assert_eq!(paths.len(), 2);

        // Expired session: the lookup is refused as well.
        let (result, _) = poll_web_account(Some("old-org"), vec![FORBIDDEN, FORBIDDEN]).await;
        assert!(matches!(result, Err(ProviderFetchError::AuthExpired(_))));

        // A working organization is never looked up.
        let (result, paths) = poll_web_account(Some("old-org"), vec![USAGE_OK]).await;
        assert_eq!(result.unwrap().discovered_org_id, None);
        assert_eq!(paths.len(), 1);
    }

    #[test]
    fn organization_plan_is_only_named_when_it_is_known() {
        let plan = |tier: Option<&str>, capabilities: &[&str]| {
            infer_organization_plan(&ClaudeOrganization {
                uuid: "o".to_string(),
                name: None,
                rate_limit_tier: tier.map(str::to_string),
                capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
            })
        };
        assert_eq!(plan(Some("default_claude_max_5x"), &[]).as_deref(), Some("Claude Max (5x)"));
        assert_eq!(plan(None, &["chat", "claude_max"]).as_deref(), Some("Claude Max (5x)"));
        assert_eq!(plan(Some("default"), &["claude_pro"]).as_deref(), Some("Claude Pro"));
        assert_eq!(plan(Some("some_team_tier"), &["chat"]).as_deref(), Some("Claude Team"));
        assert_eq!(plan(Some("unknown_tier"), &["chat"]), None);
        assert_eq!(plan(None, &[]), None);
    }

    #[tokio::test]
    async fn cli_poll_reads_current_file_token_and_deletes_legacy_vault_copy() {
        let home = tempdir().unwrap();
        let future_ms = Utc::now().timestamp_millis() + 3_600_000;
        write_claude_creds(
            home.path(),
            "fresh-rotated-cli-token",
            future_ms,
            Some("max"),
            Some("default_claude_max_5x"),
        );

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
            "/api/oauth/usage",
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
        // T14.2: identifies itself honestly and never impersonates Claude Code.
        let lower = req.to_ascii_lowercase();
        assert!(lower.contains(&format!(
            "user-agent: usagepulse/{}",
            env!("CARGO_PKG_VERSION")
        )));
        assert!(!lower.contains("claude-code"));
        assert!(!lower.contains("claude-cli"));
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
        let past_ms = Utc::now().timestamp_millis() - 60_000;
        write_claude_creds(home.path(), "expired-token", past_ms, None, None);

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
        let future_ms = Utc::now().timestamp_millis() + 3_600_000;
        write_claude_creds(home.path(), "revoked-token", future_ms, None, None);

        let acct = sample_claude_cli_account();
        let vault = InMemoryVault::new();
        let (url, server) = serve_once(
            "/api/oauth/usage",
            "HTTP/1.1 401 Unauthorized",
            r#"{"error":"unauthorized"}"#,
        )
        .await;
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

    #[tokio::test]
    async fn cli_429_with_zero_retry_after_returns_rate_limited() {
        let home = tempdir().unwrap();
        let future_ms = Utc::now().timestamp_millis() + 3_600_000;
        write_claude_creds(home.path(), "limited-token", future_ms, None, None);

        let acct = sample_claude_cli_account();
        let vault = InMemoryVault::new();
        // Field response of `/api/oauth/usage` under rate limiting (header appended to the status line).
        let (url, server) = serve_once(
            "/api/oauth/usage",
            "HTTP/1.1 429 Too Many Requests\r\nretry-after: 0",
            r#"{"error":{"message":"Rate limited. Please try again later.","type":"rate_limit_error"}}"#,
        )
        .await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let err = fetch_claude_cli_quota_with_endpoint(&http, &acct, home.path(), &vault, &url)
            .await
            .err()
            .expect("429 must return error");
        server.await.unwrap();

        match err {
            ProviderFetchError::RateLimited {
                retry_after_seconds,
            } => assert_eq!(retry_after_seconds, Some(0)),
            other => panic!("expected RateLimited on CLI 429, got {other:?}"),
        }
    }
}
