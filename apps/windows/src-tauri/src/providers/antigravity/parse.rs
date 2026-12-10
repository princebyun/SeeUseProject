use crate::models::{AccountQuotaSnapshot, ProviderType, QuotaWindow, WindowKind};
use crate::providers::{resolve_remaining_fraction, seconds_until, ProviderFetchError};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::HashSet;

const FIVE_HOUR_INFERENCE_MAX_SECS: i64 = 18_300; // 5h 5m
const TWENTY_FOUR_HOUR_SECS: i64 = 86_400;

#[derive(Debug, Clone)]
pub struct AntigravityFetchOutcome {
    pub snapshot: AccountQuotaSnapshot,
    pub discovered_plan_label: Option<String>,
    pub discovered_email: Option<String>,
    pub ls_version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGetUserStatusResponse {
    user_status: Option<RawUserStatus>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawUserStatus {
    email: Option<String>,
    user_tier: Option<RawUserTier>,
    plan_status: Option<RawPlanStatus>,
    cascade_model_config_data: Option<RawCascadeModelConfigData>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawUserTier {
    description: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPlanStatus {
    plan_info: Option<RawPlanInfo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPlanInfo {
    plan_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCascadeModelConfigData {
    #[serde(default)]
    client_model_configs: Vec<RawClientModelConfig>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawClientModelConfig {
    label: Option<String>,
    quota_info: Option<RawQuotaInfo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawQuotaInfo {
    remaining_fraction: Option<f64>,
    reset_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawQuotaSummaryEnvelope {
    response: Option<RawQuotaSummaryResponse>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawQuotaSummaryResponse {
    #[serde(default)]
    groups: Vec<RawQuotaSummaryGroup>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawQuotaSummaryGroup {
    display_name: Option<String>,
    description: Option<String>,
    #[serde(default)]
    buckets: Vec<RawQuotaSummaryBucket>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawQuotaSummaryBucket {
    display_name: Option<String>,
    window: Option<String>,
    remaining_fraction: Option<f64>,
    remaining_amount: Option<serde_json::Value>,
    #[serde(default)]
    disabled: bool,
    reset_time: Option<String>,
}

fn strip_effort_suffix(label: &str) -> String {
    let trimmed = label.trim();
    if let Some(open_idx) = trimmed.rfind('(') {
        if trimmed.ends_with(')') {
            let base = trimmed[..open_idx].trim();
            if !base.is_empty() {
                return base.to_string();
            }
        }
    }
    trimmed.to_string()
}

fn build_gemini_pool_labels(
    gemini_model_labels: &[String],
    pool_index: usize,
    total_gemini_pools: usize,
) -> (String, String) {
    let mut families: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw in gemini_model_labels {
        let base = strip_effort_suffix(raw);
        let key = base.to_ascii_lowercase();
        if seen.insert(key) {
            families.push(base);
        }
    }

    if total_gemini_pools == 1 {
        if families.len() == 1 {
            let full = families[0].clone();
            let short = short_gemini_label(&full);
            return (full, short);
        }
        return ("Gemini 통합 한도".to_string(), "Gemini".to_string());
    }

    if let Some(first) = families.first() {
        if families.len() == 1 {
            return (first.clone(), short_gemini_label(first));
        }
        return (
            format!("Gemini 풀 {}", pool_index + 1),
            format!("Pool {}", pool_index + 1),
        );
    }

    (
        format!("Gemini 풀 {}", pool_index + 1),
        format!("Pool {}", pool_index + 1),
    )
}

fn short_gemini_label(label: &str) -> String {
    let lower = label.to_ascii_lowercase();
    if lower.contains("neon") {
        "Neon".to_string()
    } else if lower.contains("carbon") {
        "Carbon".to_string()
    } else if lower.contains("hydrogen") {
        "Hydrogen".to_string()
    } else if lower.contains("pro") {
        "Pro".to_string()
    } else if lower.contains("flash") {
        "Flash".to_string()
    } else {
        "Gemini".to_string()
    }
}

pub(super) fn infer_cycle_from_reset_delta(
    reset_time_iso: Option<&str>,
    now_iso: &str,
) -> (WindowKind, Option<u64>) {
    let Some(reset_str) = reset_time_iso else {
        return (WindowKind::Unknown, None);
    };
    let Ok(now_dt) = DateTime::parse_from_rfc3339(now_iso) else {
        return (WindowKind::Unknown, None);
    };
    let Some(delta_secs) = seconds_until(reset_str, now_dt.with_timezone(&Utc)) else {
        return (WindowKind::Unknown, None);
    };
    let kind = if (0..=FIVE_HOUR_INFERENCE_MAX_SECS).contains(&delta_secs) {
        WindowKind::Rolling5h
    } else if delta_secs > TWENTY_FOUR_HOUR_SECS {
        WindowKind::Weekly7d
    } else {
        WindowKind::Unknown
    };
    (kind, kind.default_cycle_seconds())
}

fn infer_cycle_from_window_or_delta(
    window_label: Option<&str>,
    reset_time_iso: Option<&str>,
    now_iso: &str,
) -> (WindowKind, Option<u64>) {
    if let Some(raw) = window_label {
        let lower = raw.trim().to_ascii_lowercase();
        if !lower.is_empty() {
            if lower == "5h"
                || lower == "five_hour"
                || lower == "5_hour"
                || lower.contains("5h")
                || lower.contains("5-hour")
                || lower.contains("five hour")
            {
                return (
                    WindowKind::Rolling5h,
                    WindowKind::Rolling5h.default_cycle_seconds(),
                );
            }
            if lower == "weekly"
                || lower == "week"
                || lower == "7d"
                || lower.contains("week")
                || lower.contains("7d")
            {
                return (
                    WindowKind::Weekly7d,
                    WindowKind::Weekly7d.default_cycle_seconds(),
                );
            }
        }
    }
    infer_cycle_from_reset_delta(reset_time_iso, now_iso)
}

fn is_gemini_summary_group(group: &RawQuotaSummaryGroup) -> bool {
    if let Some(name) = group
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return name.to_ascii_lowercase().contains("gemini");
    }
    if let Some(desc) = group.description.as_deref() {
        let lower = desc.to_ascii_lowercase();
        return lower.contains("gemini") && !lower.contains("claude");
    }
    false
}

/// Parses an Antigravity `RetrieveUserQuotaSummary` JSON response into normalized Gemini `QuotaWindow`s.
/// - Includes Gemini groups only (hides Claude and other groups).
/// - Skips `disabled: true` and `remainingAmount`-only buckets.
/// - Applies the Proto3 zero-value omission rule (`remainingFraction` absent with `resetTime` present => 100% used).
/// - Orders `5h` before `weekly` (matching Claude and compact widget layout).
pub fn parse_antigravity_quota_summary(
    raw_json: &str,
    fetched_at_iso: &str,
    ls_version: Option<&str>,
) -> Result<Vec<QuotaWindow>, ProviderFetchError> {
    let ver_label = ls_version.unwrap_or("unknown");
    let envelope: RawQuotaSummaryEnvelope = serde_json::from_str(raw_json).map_err(|e| {
        ProviderFetchError::Parse(format!(
            "지원하지 않는 Antigravity QuotaSummary 응답 형식 (lsVersion: {ver_label}): {e}"
        ))
    })?;
    let Some(response) = envelope.response else {
        return Ok(Vec::new());
    };

    let mut windows: Vec<QuotaWindow> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut unknown_idx: usize = 0;

    for group in response.groups {
        if !is_gemini_summary_group(&group) {
            continue;
        }
        for bucket in group.buckets {
            if bucket.disabled {
                continue;
            }
            // Skip remainingAmount-only buckets because there is no denominator to derive a percent.
            if bucket.remaining_fraction.is_none() && bucket.remaining_amount.is_some() {
                continue;
            }

            let rem_fraction = resolve_remaining_fraction(
                bucket.remaining_fraction,
                bucket.reset_time.as_deref(),
            );

            let (window_kind, _cycle) = infer_cycle_from_window_or_delta(
                bucket.window.as_deref(),
                bucket.reset_time.as_deref(),
                fetched_at_iso,
            );

            let (window_id, label, short_label) = match window_kind {
                WindowKind::Rolling5h => (
                    "antigravity_gemini_5h".to_string(),
                    "Gemini 5h 한도".to_string(),
                    "5h".to_string(),
                ),
                WindowKind::Weekly7d => (
                    "antigravity_gemini_weekly".to_string(),
                    "Gemini 주간 한도".to_string(),
                    "7d".to_string(),
                ),
                _ => {
                    unknown_idx += 1;
                    let fallback_label = bucket
                        .display_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("Gemini 풀 {unknown_idx}"));
                    (
                        format!("antigravity_gemini_pool_{unknown_idx}"),
                        fallback_label,
                        "Gemini".to_string(),
                    )
                }
            };

            if !seen_ids.insert(window_id.clone()) {
                continue;
            }

            windows.push(QuotaWindow::from_remaining_fraction(
                window_id,
                label,
                short_label,
                window_kind,
                rem_fraction,
                bucket.reset_time,
                Some("Gemini".to_string()),
            ));
        }
    }

    windows.sort_by_key(|w| match w.window_kind {
        WindowKind::Rolling5h => 0u8,
        WindowKind::Daily24h => 1u8,
        WindowKind::Weekly7d => 2u8,
        WindowKind::MonthlyExtra => 3u8,
        WindowKind::Unknown => 4u8,
    });

    Ok(windows)
}

/// Parses an Antigravity `GetUserStatus` JSON response into a normalized `AccountQuotaSnapshot`.
/// - Emits one `QuotaWindow` per quota pool containing at least one `Gemini` model.
/// - Hides non-Gemini pools (e.g. Claude models inside Antigravity).
/// - Applies the Proto3 zero-value omission rule (`remainingFraction` absent with `resetTime` present => 100% used).
/// - Infers `5h` / `7d` cycle duration from `resetTime - fetchedAt` so 5h pools render a Pace Marker.
pub fn parse_antigravity_user_status(
    account_id: &str,
    raw_json: &str,
    fetched_at_iso: &str,
    ls_version: Option<&str>,
) -> Result<AntigravityFetchOutcome, ProviderFetchError> {
    let ver_label = ls_version.unwrap_or("unknown");
    let parsed: RawGetUserStatusResponse = serde_json::from_str(raw_json).map_err(|e| {
        ProviderFetchError::Parse(format!(
            "지원하지 않는 Antigravity 응답 형식 (lsVersion: {ver_label}): {e}"
        ))
    })?;

    let user_status = parsed.user_status.ok_or_else(|| {
        ProviderFetchError::Parse(format!(
            "지원하지 않는 Antigravity 응답 형식 (lsVersion: {ver_label}): userStatus 누락"
        ))
    })?;

    let config_data = user_status.cascade_model_config_data.ok_or_else(|| {
        ProviderFetchError::Parse(format!(
            "지원하지 않는 Antigravity 응답 형식 (lsVersion: {ver_label}): cascadeModelConfigData 누락"
        ))
    })?;

    let discovered_plan_label = user_status
        .user_tier
        .as_ref()
        .and_then(|t| t.description.as_deref().or(t.name.as_deref()))
        .or_else(|| {
            user_status
                .plan_status
                .as_ref()
                .and_then(|ps| ps.plan_info.as_ref())
                .and_then(|pi| pi.plan_name.as_deref())
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let discovered_email = user_status
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    struct PoolAccum {
        signature: String,
        remaining_fraction: f64,
        reset_time: Option<String>,
        gemini_labels: Vec<String>,
    }

    let mut pools: Vec<PoolAccum> = Vec::new();
    for cfg in config_data.client_model_configs {
        let Some(quota) = cfg.quota_info else {
            continue;
        };
        let label = cfg.label.unwrap_or_default();
        let rem_fraction =
            resolve_remaining_fraction(quota.remaining_fraction, quota.reset_time.as_deref());

        let signature = format!(
            "{}|{:.6}",
            quota.reset_time.as_deref().unwrap_or("-"),
            rem_fraction
        );

        let is_gemini = label.to_ascii_lowercase().contains("gemini");
        if let Some(existing) = pools.iter_mut().find(|p| p.signature == signature) {
            if is_gemini {
                existing.gemini_labels.push(label);
            }
        } else {
            let mut gemini_labels = Vec::new();
            if is_gemini {
                gemini_labels.push(label);
            }
            pools.push(PoolAccum {
                signature,
                remaining_fraction: rem_fraction,
                reset_time: quota.reset_time,
                gemini_labels,
            });
        }
    }

    // Filter to pools that include at least one Gemini model (hides Claude pools etc.)
    let gemini_pools: Vec<PoolAccum> = pools
        .into_iter()
        .filter(|p| !p.gemini_labels.is_empty())
        .collect();

    let total_gemini_pools = gemini_pools.len();
    let mut windows = Vec::with_capacity(total_gemini_pools);
    for (idx, pool) in gemini_pools.into_iter().enumerate() {
        let (label, short_label) =
            build_gemini_pool_labels(&pool.gemini_labels, idx, total_gemini_pools);

        let (window_kind, _cycle) =
            infer_cycle_from_reset_delta(pool.reset_time.as_deref(), fetched_at_iso);

        windows.push(QuotaWindow::from_remaining_fraction(
            format!("antigravity_gemini_pool_{}", idx + 1),
            label,
            short_label.clone(),
            window_kind,
            pool.remaining_fraction,
            pool.reset_time,
            Some(short_label),
        ));
    }

    Ok(AntigravityFetchOutcome {
        snapshot: AccountQuotaSnapshot::fresh(
            account_id,
            ProviderType::Gemini,
            fetched_at_iso,
            windows,
        ),
        discovered_plan_label,
        discovered_email,
        ls_version: ls_version.map(str::to_string),
    })
}
