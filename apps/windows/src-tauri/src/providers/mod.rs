pub mod antigravity;
pub mod claude;
pub mod cli_creds;
pub mod gemini;
pub mod scheduler;

use crate::models::AuthStatus;
use crate::net_diag::describe_reqwest_error;
use chrono::{DateTime, Utc};
use rand::Rng;
use reqwest::header::HeaderMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProviderFetchError {
    #[error("rate limited (HTTP 429)")]
    RateLimited { retry_after_seconds: Option<u64> },
    #[error("authentication expired or unauthorized: {0}")]
    AuthExpired(String),
    #[error("local source not running: {0}")]
    SourceNotRunning(String),
    #[error("local source unauthorized: {0}")]
    LocalUnauthorized(String),
    #[error("provider server error (HTTP {0})")]
    ServerError(u16),
    #[error("network request error: {0}")]
    Network(String),
    #[error("response parse error: {0}")]
    Parse(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorDisposition {
    Backoff {
        status: AuthStatus,
        retry_after_seconds: Option<u64>,
    },
    AuthExpired,
    LocalSourceHint,
}

impl ProviderFetchError {
    pub fn claude_cli_not_ready() -> Self {
        Self::SourceNotRunning(claude::CLAUDE_CLI_REFRESH_HINT.to_string())
    }

    pub fn gemini_cli_not_ready() -> Self {
        Self::SourceNotRunning(gemini::GEMINI_CLI_REFRESH_HINT.to_string())
    }

    pub fn antigravity_not_running() -> Self {
        Self::SourceNotRunning(antigravity::ANTIGRAVITY_NOT_RUNNING_HINT.to_string())
    }

    /// Maps a fetch error to its scheduler state transition and user-facing snapshot message.
    /// Local-source errors emit their raw Korean hint; remote errors emit `Display`.
    pub fn disposition(&self) -> (ErrorDisposition, String) {
        match self {
            ProviderFetchError::RateLimited {
                retry_after_seconds,
            } => (
                ErrorDisposition::Backoff {
                    status: AuthStatus::RateLimited,
                    retry_after_seconds: *retry_after_seconds,
                },
                self.to_string(),
            ),
            ProviderFetchError::ServerError(_)
            | ProviderFetchError::Network(_)
            | ProviderFetchError::Parse(_) => (
                ErrorDisposition::Backoff {
                    status: AuthStatus::Error,
                    retry_after_seconds: None,
                },
                self.to_string(),
            ),
            ProviderFetchError::AuthExpired(_) => {
                (ErrorDisposition::AuthExpired, self.to_string())
            }
            ProviderFetchError::SourceNotRunning(msg)
            | ProviderFetchError::LocalUnauthorized(msg) => {
                (ErrorDisposition::LocalSourceHint, msg.clone())
            }
        }
    }
}

pub fn parse_retry_after_header(headers: &HeaderMap, now: DateTime<Utc>) -> Option<u64> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(seconds) = raw.parse::<u64>() {
        return Some(seconds);
    }
    if let Ok(http_date) = DateTime::parse_from_rfc2822(raw) {
        let diff = http_date.with_timezone(&Utc) - now;
        if diff.num_seconds() > 0 {
            return Some(diff.num_seconds() as u64);
        }
        return Some(0);
    }
    None
}

/// Shortest error backoff in seconds.
pub const MIN_BACKOFF_SECONDS: u64 = 60;
/// Longest escalated error backoff in seconds (a longer server `Retry-After` is still honored).
pub const MAX_BACKOFF_SECONDS: u64 = 1800;

fn backoff_jitter_seconds() -> u64 {
    rand::thread_rng().gen_range(0..=15)
}

/// `429` retry delay in seconds (AGENTS.md §4, PROVIDER_SPECS.md §3, T15.1):
/// `max(retryAfter ?? 0, max(60, base_seconds)) + jitter(0..=15)`, fixed — it does **not** grow
/// with consecutive `429`s (user decision). `retry-after: 0` (Anthropic `/api/oauth/usage`) falls
/// back to the floor; a longer `Retry-After` is honored as-is.
pub fn compute_rate_limit_delay_seconds(retry_after_seconds: Option<u64>, base_seconds: u64) -> u64 {
    let floor = base_seconds.max(MIN_BACKOFF_SECONDS);
    retry_after_seconds
        .unwrap_or(0)
        .max(floor)
        .saturating_add(backoff_jitter_seconds())
}

/// Backoff for `5xx` / network / parse errors: `min(1800, max(60, base) · 2^attempt) + jitter(0..=15)`.
pub fn compute_error_backoff_delay_seconds(attempt: u32, base_seconds: u64) -> u64 {
    base_seconds
        .max(MIN_BACKOFF_SECONDS)
        .saturating_mul(1u64 << attempt.min(5))
        .min(MAX_BACKOFF_SECONDS)
        .saturating_add(backoff_jitter_seconds())
}

pub fn clamp_pct(val: f64) -> f64 {
    if !val.is_finite() {
        return 0.0;
    }
    val.clamp(0.0, 100.0)
}

/// Shared Proto3 zero-value omission rule (`PROVIDER_SPECS.md` §2.1 & §2.2):
/// - Present finite `remainingFraction`: clamp to `[0.0, 1.0]`
/// - Absent `remainingFraction` WITH `resetTime` present: exhausted (`0.0`, i.e., 100% used)
/// - Otherwise: untouched (`1.0`, i.e., 0% used)
pub fn resolve_remaining_fraction(
    remaining_fraction: Option<f64>,
    reset_time: Option<&str>,
) -> f64 {
    match (remaining_fraction, reset_time) {
        (Some(val), _) if val.is_finite() => val.clamp(0.0, 1.0),
        (None, Some(_)) => 0.0,
        _ => 1.0,
    }
}

/// Computes signed seconds from `now` until an RFC3339 `reset_iso` timestamp.
pub fn seconds_until(reset_iso: &str, now: DateTime<Utc>) -> Option<i64> {
    let reset_dt = DateTime::parse_from_rfc3339(reset_iso).ok()?;
    Some((reset_dt.with_timezone(&Utc) - now).num_seconds())
}

#[derive(Debug, Clone, Copy)]
pub enum UnauthorizedAction {
    AuthExpired,
    SourceNotRunning(&'static str),
    LocalUnauthorized(&'static str),
}

#[derive(Debug, Clone, Copy)]
pub struct StatusPolicy {
    pub unauthorized: UnauthorizedAction,
    pub honor_429: bool,
    pub error_prefix: Option<&'static str>,
    pub connect_as_not_running: Option<&'static str>,
}

fn redact_secret_text(text: String, secret: Option<&str>) -> String {
    match secret {
        Some(s) if !s.is_empty() => text.replace(s, "[REDACTED]"),
        _ => text,
    }
}

/// Sends a prepared `reqwest::RequestBuilder` and enforces a uniform HTTP status policy (P1).
pub async fn send_checked(
    builder: reqwest::RequestBuilder,
    policy: &StatusPolicy,
    redact_secret: Option<&str>,
) -> Result<reqwest::Response, ProviderFetchError> {
    let resp = builder.send().await.map_err(|e| {
        if let Some(hint) = policy.connect_as_not_running {
            if e.is_connect() {
                return ProviderFetchError::SourceNotRunning(hint.to_string());
            }
        }
        ProviderFetchError::Network(redact_secret_text(
            describe_reqwest_error(&e),
            redact_secret,
        ))
    })?;

    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }

    let code = status.as_u16();
    if policy.honor_429 && code == 429 {
        return Err(ProviderFetchError::RateLimited {
            retry_after_seconds: parse_retry_after_header(resp.headers(), Utc::now()),
        });
    }
    if code == 401 || code == 403 {
        return Err(match policy.unauthorized {
            UnauthorizedAction::AuthExpired => {
                ProviderFetchError::AuthExpired(format!("HTTP {code}"))
            }
            UnauthorizedAction::SourceNotRunning(hint) => {
                ProviderFetchError::SourceNotRunning(hint.to_string())
            }
            UnauthorizedAction::LocalUnauthorized(msg) => {
                ProviderFetchError::LocalUnauthorized(msg.to_string())
            }
        });
    }
    if code >= 500 {
        return Err(ProviderFetchError::ServerError(code));
    }
    let msg = match policy.error_prefix {
        Some(prefix) => format!("{prefix} HTTP {code}"),
        None => format!("HTTP {code}"),
    };
    Err(ProviderFetchError::Network(msg))
}

/// Reads the response body as text with optional secret redaction on transport errors.
pub async fn read_text(
    resp: reqwest::Response,
    redact_secret: Option<&str>,
) -> Result<String, ProviderFetchError> {
    resp.text().await.map_err(|e| {
        ProviderFetchError::Network(redact_secret_text(
            describe_reqwest_error(&e),
            redact_secret,
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderValue, RETRY_AFTER};

    #[test]
    fn parses_retry_after_and_computes_bounded_backoff() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("120"));
        let parsed = parse_retry_after_header(&headers, Utc::now());
        assert_eq!(parsed, Some(120));

        let d0 = compute_rate_limit_delay_seconds(Some(120), MIN_BACKOFF_SECONDS);
        assert!((120..=135).contains(&d0));

        let d_cap = compute_error_backoff_delay_seconds(9, MIN_BACKOFF_SECONDS);
        assert!((1800..=1815).contains(&d_cap));
    }

    #[test]
    fn rate_limit_delay_is_fixed_while_error_backoff_escalates() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("0"));
        assert_eq!(parse_retry_after_header(&headers, Utc::now()), Some(0));

        // `delay` within `lo..=lo + 15s jitter`.
        let within = |delay: u64, lo: u64| (lo..=lo + 15).contains(&delay);

        // `429`: fixed at the floor; `retry-after: 0`, a short value or none fall back to 60s.
        assert!(within(compute_rate_limit_delay_seconds(Some(0), 60), 60));
        assert!(within(compute_rate_limit_delay_seconds(Some(5), 60), 60));
        assert!(within(compute_rate_limit_delay_seconds(None, 60), 60));
        assert!(within(compute_rate_limit_delay_seconds(None, 5), 60));
        assert!(within(compute_rate_limit_delay_seconds(Some(0), 180), 180));
        // A longer server `Retry-After` is honored as-is.
        assert!(within(compute_rate_limit_delay_seconds(Some(3600), 60), 3600));

        // `5xx` / network errors keep escalating: 60 → 120 → 240 … → 1800 cap.
        assert!(within(compute_error_backoff_delay_seconds(0, 60), 60));
        assert!(within(compute_error_backoff_delay_seconds(1, 60), 120));
        assert!(within(compute_error_backoff_delay_seconds(2, 60), 240));
        assert!(within(compute_error_backoff_delay_seconds(40, 60), 1800));
    }
}
