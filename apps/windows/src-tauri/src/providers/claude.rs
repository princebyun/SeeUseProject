use crate::models::{AccountQuotaSnapshot, ProviderAccount, ProviderType, QuotaWindow, WindowKind};
use crate::net_diag::describe_reqwest_error;
use crate::providers::{clamp_pct, parse_retry_after_header, ProviderFetchError};
use crate::vault::AccountCredentials;
use chrono::Utc;
use serde::Deserialize;

const BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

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
}
