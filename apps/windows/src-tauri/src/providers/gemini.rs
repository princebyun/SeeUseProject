use crate::auth::DEFAULT_GOOGLE_CLIENT_ID;
use crate::models::{AccountQuotaSnapshot, ProviderAccount, ProviderType, QuotaWindow, WindowKind};
use crate::net_diag::describe_reqwest_error;
use crate::providers::{clamp_pct, parse_retry_after_header, ProviderFetchError};
use crate::vault::{AccountCredentials, CredentialVault};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;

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

#[derive(Debug, Deserialize)]
struct GoogleRefreshResponse {
    access_token: String,
    expires_in: Option<i64>,
}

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
        (model_id.to_string(), model_id.to_string(), model_id.to_string())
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
            cycle_duration_seconds: cycle_sec,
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

async fn refresh_google_access_token(
    http: &reqwest::Client,
    refresh_token: &str,
    client_id: Option<&str>,
    client_secret: Option<&str>,
) -> Result<(String, Option<i64>), ProviderFetchError> {
    let cid = client_id.unwrap_or(DEFAULT_GOOGLE_CLIENT_ID);
    let mut form: Vec<(&str, String)> = vec![
        ("client_id", cid.to_string()),
        ("refresh_token", refresh_token.to_string()),
        ("grant_type", "refresh_token".to_string()),
    ];
    if let Some(secret) = client_secret {
        form.push(("client_secret", secret.to_string()));
    }

    let resp = http
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;

    if !resp.status().is_success() {
        return Err(ProviderFetchError::AuthExpired(format!(
            "Google token refresh failed with HTTP {}",
            resp.status().as_u16()
        )));
    }

    let parsed: GoogleRefreshResponse = resp
        .json()
        .await
        .map_err(|e| ProviderFetchError::Parse(describe_reqwest_error(&e)))?;
    let expiry_ms = parsed
        .expires_in
        .map(|sec| Utc::now().timestamp_millis() + sec * 1000);
    Ok((parsed.access_token, expiry_ms))
}

pub async fn fetch_gemini_quota(
    http: &reqwest::Client,
    account: &ProviderAccount,
    creds: &AccountCredentials,
    vault: &dyn CredentialVault,
) -> Result<GeminiFetchOutcome, ProviderFetchError> {
    let AccountCredentials::GeminiOauth {
        mut access_token,
        refresh_token,
        mut expiry_date_ms,
        client_id,
        client_secret,
        mut companion_project,
    } = creds.clone()
    else {
        return Err(ProviderFetchError::AuthExpired(
            "mismatched credential kind for Gemini account".to_string(),
        ));
    };

    let now_ms = Utc::now().timestamp_millis();
    let needs_proactive_refresh = access_token.trim().is_empty()
        || expiry_date_ms
            .map(|exp| now_ms >= exp - 60_000)
            .unwrap_or(false);

    if needs_proactive_refresh {
        if let Some(rt) = refresh_token.as_deref() {
            let (new_token, new_exp) = refresh_google_access_token(
                http,
                rt,
                client_id.as_deref(),
                client_secret.as_deref(),
            )
            .await?;
            access_token = new_token;
            expiry_date_ms = new_exp;
            let _ = vault.put_credentials(
                ProviderType::Gemini,
                &account.account_id,
                &AccountCredentials::GeminiOauth {
                    access_token: access_token.clone(),
                    refresh_token: refresh_token.clone(),
                    expiry_date_ms,
                    client_id: client_id.clone(),
                    client_secret: client_secret.clone(),
                    companion_project: companion_project.clone(),
                },
            );
        }
    }

    let mut discovered_plan_label = None;
    if companion_project.is_none() {
        if let Ok(assist_resp) = http
            .post("https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist")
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
                    let _ = vault.put_credentials(
                        ProviderType::Gemini,
                        &account.account_id,
                        &AccountCredentials::GeminiOauth {
                            access_token: access_token.clone(),
                            refresh_token: refresh_token.clone(),
                            expiry_date_ms,
                            client_id: client_id.clone(),
                            client_secret: client_secret.clone(),
                            companion_project: companion_project.clone(),
                        },
                    );
                }
            }
        }
    }

    let body = match &companion_project {
        Some(proj) => json!({ "project": proj }),
        None => json!({}),
    };

    let mut resp = http
        .post("https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota")
        .bearer_auth(&access_token)
        .json(&body)
        .send()
        .await
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;

    // Reactive 1x refresh on HTTP 401/403 if refresh_token exists
    if (resp.status().as_u16() == 401 || resp.status().as_u16() == 403) && refresh_token.is_some() {
        let rt = refresh_token.as_deref().unwrap();
        let (new_token, new_exp) = refresh_google_access_token(
            http,
            rt,
            client_id.as_deref(),
            client_secret.as_deref(),
        )
        .await?;
        access_token = new_token;
        expiry_date_ms = new_exp;
        let _ = vault.put_credentials(
            ProviderType::Gemini,
            &account.account_id,
            &AccountCredentials::GeminiOauth {
                access_token: access_token.clone(),
                refresh_token: refresh_token.clone(),
                expiry_date_ms,
                client_id: client_id.clone(),
                client_secret: client_secret.clone(),
                companion_project: companion_project.clone(),
            },
        );
        resp = http
            .post("https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota")
            .bearer_auth(&access_token)
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))?;
    }

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        if code == 429 {
            return Err(ProviderFetchError::RateLimited {
                retry_after_seconds: parse_retry_after_header(resp.headers(), Utc::now()),
            });
        }
        if code == 401 || code == 403 {
            return Err(ProviderFetchError::AuthExpired(format!("HTTP {code}")));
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
        // First bucket omitted remainingFraction with active resetTime -> 100% used!
        assert_eq!(snap.windows[0].label, "Gemini 4 Carbon");
        assert_eq!(snap.windows[0].used_percent, 100.0);
        assert_eq!(snap.windows[0].remaining_percent, 0.0);
        assert_eq!(snap.peak_used_percent, 100.0);

        assert_eq!(snap.windows[1].label, "Gemini 3.1 Pro");
        assert!((snap.windows[1].used_percent - 25.0).abs() < 1e-6);
    }
}
