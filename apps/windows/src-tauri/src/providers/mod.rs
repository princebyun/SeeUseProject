pub mod antigravity;
pub mod claude;
pub mod cli_creds;
pub mod gemini;
pub mod scheduler;

use crate::models::AuthStatus;
use crate::net_diag::describe_reqwest_error;
use crate::vault::VaultError;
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
    /// A web firewall in front of the provider refused the request, not the provider itself.
    #[error("blocked by a web firewall (HTTP 403)")]
    TemporarilyBlocked,
    #[error("provider server error (HTTP {0})")]
    ServerError(u16),
    /// Any other unsuccessful status (`4xx`), kept typed so callers can tell `404` apart.
    #[error("network request error: {message}")]
    UnexpectedStatus { code: u16, message: String },
    #[error("network request error: {0}")]
    Network(String),
    #[error("response parse error: {0}")]
    Parse(String),
    #[error("no Claude organization belongs to this login")]
    NoOrganization,
    /// Only a new login helps.
    #[error("no usable saved login: {0}")]
    LoginMissing(VaultError),
    /// The Credential Manager does not answer right now. The saved login is still there.
    #[error("credential store unavailable: {0}")]
    VaultUnavailable(VaultError),
}

impl From<VaultError> for ProviderFetchError {
    fn from(err: VaultError) -> Self {
        match err {
            VaultError::Keyring(_) => Self::VaultUnavailable(err),
            VaultError::NotFound(_) | VaultError::Serialization(_) | VaultError::Damaged => {
                Self::LoginMissing(err)
            }
        }
    }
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

    /// Cause shown to the user (`UI_DATA_SPEC.md` §7.5). `Display` has the technical details.
    pub fn user_message(&self) -> String {
        match self {
            Self::RateLimited { .. } => "요청 제한 (HTTP 429)".to_string(),
            Self::AuthExpired(detail) => format!("로그인 만료 ({detail})"),
            Self::SourceNotRunning(hint) | Self::LocalUnauthorized(hint) => hint.clone(),
            Self::TemporarilyBlocked => "접속이 일시적으로 차단됨 (HTTP 403)".to_string(),
            Self::ServerError(code) => format!("서버 오류 (HTTP {code})"),
            Self::UnexpectedStatus { code, .. } => format!("예상하지 못한 응답 (HTTP {code})"),
            Self::Network(_) => "네트워크 연결 실패".to_string(),
            Self::Parse(_) => "응답 형식을 해석하지 못함".to_string(),
            Self::NoOrganization => "연결된 Claude 조직을 찾을 수 없음".to_string(),
            Self::LoginMissing(_) => "암호화 저장소에 인증 정보가 없습니다.".to_string(),
            Self::VaultUnavailable(_) => "보안 저장소를 일시적으로 사용할 수 없음".to_string(),
        }
    }

    /// Maps a fetch error to its scheduler state transition and [`Self::user_message`].
    pub fn disposition(&self) -> (ErrorDisposition, String) {
        let disposition = match self {
            Self::RateLimited {
                retry_after_seconds,
            } => ErrorDisposition::Backoff {
                status: AuthStatus::RateLimited,
                retry_after_seconds: *retry_after_seconds,
            },
            Self::TemporarilyBlocked
            | Self::ServerError(_)
            | Self::UnexpectedStatus { .. }
            | Self::Network(_)
            | Self::Parse(_)
            | Self::NoOrganization
            | Self::VaultUnavailable(_) => ErrorDisposition::Backoff {
                status: AuthStatus::Error,
                retry_after_seconds: None,
            },
            Self::AuthExpired(_) | Self::LoginMissing(_) => ErrorDisposition::AuthExpired,
            Self::SourceNotRunning(_) | Self::LocalUnauthorized(_) => {
                ErrorDisposition::LocalSourceHint
            }
        };
        (disposition, self.user_message())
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

/// Shortest retry delay after a failed remote poll, in seconds.
pub const MIN_BACKOFF_SECONDS: u64 = 60;

/// Longest retry delay, in seconds. A server that asks for more is asked again after a day, and a
/// stored `backoffUntil` further away than this can only come from a changed computer clock.
pub const MAX_BACKOFF_SECONDS: u64 = 24 * 60 * 60;

/// Retry delay after a remote poll failure (`AGENTS.md` §4, `PROVIDER_SPECS.md` §3):
/// `max(retryAfter ?? 0, max(60, base_seconds)) + jitter(0..=15)`. Fixed by user decision — it
/// does **not** grow with consecutive failures (T15.1 for `429`, T16.1 for `5xx`/network/parse).
/// `429` forwards `Retry-After` (`retry-after: 0` falls back to the floor; longer values are honored
/// up to [`MAX_BACKOFF_SECONDS`]), whereas `5xx`/network/parse pass `None` (fixed `60s` floor + jitter, RP-1 Option A).
pub fn compute_backoff_delay_seconds(retry_after_seconds: Option<u64>, base_seconds: u64) -> u64 {
    let floor = base_seconds.max(MIN_BACKOFF_SECONDS);
    let jitter: u64 = rand::thread_rng().gen_range(0..=15);
    retry_after_seconds
        .unwrap_or(0)
        .max(floor)
        .saturating_add(jitter)
        .min(MAX_BACKOFF_SECONDS)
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

/// The provider APIs explain a refused login in JSON. A web page or a `cf-mitigated` header comes
/// from the firewall in front of them (`PROVIDER_SPECS.md` §3).
fn is_firewall_page(headers: &HeaderMap) -> bool {
    let is_html = headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.trim_start().to_ascii_lowercase().starts_with("text/html"));
    is_html || headers.contains_key("cf-mitigated")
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
    if code == 403 && is_firewall_page(resp.headers()) {
        return Err(ProviderFetchError::TemporarilyBlocked);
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
    let message = match policy.error_prefix {
        Some(prefix) => format!("{prefix} HTTP {code}"),
        None => format!("HTTP {code}"),
    };
    Err(ProviderFetchError::UnexpectedStatus { code, message })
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
    use crate::test_support::serve_once;
    use reqwest::header::{HeaderValue, RETRY_AFTER};

    const REMOTE: StatusPolicy = StatusPolicy {
        unauthorized: UnauthorizedAction::AuthExpired,
        honor_429: true,
        error_prefix: None,
        connect_as_not_running: None,
    };
    const LOCAL: StatusPolicy = StatusPolicy {
        unauthorized: UnauthorizedAction::SourceNotRunning("run the CLI"),
        honor_429: false,
        error_prefix: Some("local"),
        connect_as_not_running: Some("not running"),
    };

    fn no_proxy_client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    /// Error of one request answered with `status_line`, and the state it puts the account in.
    async fn failure(
        policy: &StatusPolicy,
        status_line: &'static str,
    ) -> (ProviderFetchError, ErrorDisposition) {
        let (url, server) = serve_once("/", status_line, "{}").await;
        let err = send_checked(no_proxy_client().get(url), policy, None)
            .await
            .expect_err(status_line);
        server.await.unwrap();
        let disposition = err.disposition().0;
        (err, disposition)
    }

    fn backoff(status: AuthStatus, retry_after_seconds: Option<u64>) -> ErrorDisposition {
        ErrorDisposition::Backoff {
            status,
            retry_after_seconds,
        }
    }

    #[tokio::test]
    async fn every_http_failure_maps_to_one_account_state() {
        let error = backoff(AuthStatus::Error, None);
        let limited = |after| backoff(AuthStatus::RateLimited, after);
        for (status_line, expected) in [
            ("HTTP/1.1 401 Unauthorized", ErrorDisposition::AuthExpired),
            ("HTTP/1.1 403 Forbidden", ErrorDisposition::AuthExpired),
            // A firewall page says nothing about the login: try again later.
            ("HTTP/1.1 403 Forbidden\r\nContent-Type: text/html; charset=UTF-8", error),
            ("HTTP/1.1 403 Forbidden\r\nCf-Mitigated: challenge", error),
            ("HTTP/1.1 404 Not Found", error),
            ("HTTP/1.1 429 Too Many Requests", limited(None)),
            ("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 120", limited(Some(120))),
            // The server's own errors never use `Retry-After`.
            ("HTTP/1.1 500 Internal Server Error", error),
            ("HTTP/1.1 503 Service Unavailable\r\nRetry-After: 900", error),
        ] {
            assert_eq!(failure(&REMOTE, status_line).await.1, expected, "{status_line}");
        }

        // A local source refuses its own token: the user has to start the tool, not log in again.
        let (err, disposition) = failure(&LOCAL, "HTTP/1.1 401 Unauthorized").await;
        assert_eq!(disposition, ErrorDisposition::LocalSourceHint);
        assert_eq!(err.disposition().1, "run the CLI");
        let (err, _) = failure(&LOCAL, "HTTP/1.1 429 Too Many Requests").await;
        assert!(matches!(
            err,
            ProviderFetchError::UnexpectedStatus { code: 429, .. }
        ));
        assert!(err.to_string().contains("local HTTP 429"));
        assert_eq!(err.disposition().1, "예상하지 못한 응답 (HTTP 429)");
        assert_eq!(
            failure(&REMOTE, "HTTP/1.1 503 Service Unavailable").await.0.user_message(),
            "서버 오류 (HTTP 503)"
        );
    }

    #[tokio::test]
    async fn refused_connection_is_a_hint_for_local_sources_and_never_shows_the_secret() {
        // A port that was free a moment ago: nothing listens on it any more.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/?key=top-secret", listener.local_addr().unwrap());
        drop(listener);
        let http = no_proxy_client();

        let err = send_checked(http.get(&url), &LOCAL, None).await.unwrap_err();
        assert_eq!(
            err.disposition(),
            (ErrorDisposition::LocalSourceHint, "not running".to_string())
        );

        let err = send_checked(http.get(&url), &REMOTE, Some("top-secret"))
            .await
            .unwrap_err();
        assert_eq!(err.disposition().0, backoff(AuthStatus::Error, None));
        assert_eq!(err.disposition().1, "네트워크 연결 실패");
        assert!(!err.to_string().contains("top-secret"), "{err}");
    }

    #[test]
    fn parses_retry_after_and_computes_bounded_backoff() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("120"));
        let parsed = parse_retry_after_header(&headers, Utc::now());
        assert_eq!(parsed, Some(120));

        let d0 = compute_backoff_delay_seconds(Some(120), MIN_BACKOFF_SECONDS);
        assert!((120..=135).contains(&d0));
    }

    #[test]
    fn backoff_delay_is_fixed_at_the_floor_unless_retry_after_is_longer() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("0"));
        assert_eq!(parse_retry_after_header(&headers, Utc::now()), Some(0));

        // `delay` within `lo..=lo + 15s jitter`.
        let within = |delay: u64, lo: u64| (lo..=lo + 15).contains(&delay);

        // `retry-after: 0`, a short value or none (5xx / network) fall back to the 60s floor.
        assert!(within(compute_backoff_delay_seconds(Some(0), 60), 60));
        assert!(within(compute_backoff_delay_seconds(Some(5), 60), 60));
        assert!(within(compute_backoff_delay_seconds(None, 60), 60));
        assert!(within(compute_backoff_delay_seconds(None, 5), 60));
        assert!(within(compute_backoff_delay_seconds(None, 180), 180));
        // A longer server `Retry-After` is honored as-is.
        assert!(within(compute_backoff_delay_seconds(Some(3600), 60), 3600));
        // An absurd one neither overflows nor stops polling for good.
        for extreme in [MAX_BACKOFF_SECONDS + 1, u64::MAX] {
            assert_eq!(compute_backoff_delay_seconds(Some(extreme), 60), MAX_BACKOFF_SECONDS);
        }
    }
}
