use super::hub::{
    antigravity_daemon_dir, discover_live_hubs_in_dir, is_pid_running_agy_in_home,
    HubConnectionInfo,
};
use super::parse::{
    parse_antigravity_quota_summary, parse_antigravity_user_status, AntigravityFetchOutcome,
};
use crate::models::AccountQuotaSnapshot;
use crate::net_diag::describe_reqwest_error;
use crate::providers::{
    read_text, send_checked, ProviderFetchError, StatusPolicy, UnauthorizedAction,
};
use chrono::Utc;
use serde_json::json;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

pub const ANTIGRAVITY_NOT_RUNNING_HINT: &str = "Antigravity를 실행하면 갱신됩니다";
pub(super) const GET_USER_STATUS_PATH: &str =
    "/exa.language_server_pb.LanguageServerService/GetUserStatus";
pub(super) const RETRIEVE_USER_QUOTA_SUMMARY_PATH: &str =
    "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";

const ANTIGRAVITY_LOOPBACK_POLICY: StatusPolicy = StatusPolicy {
    unauthorized: UnauthorizedAction::LocalUnauthorized(
        "Antigravity 인증 토큰이 갱신되었습니다. 다음 주기에 다시 조회합니다.",
    ),
    honor_429: false,
    error_prefix: Some("Antigravity"),
    connect_as_not_running: Some(ANTIGRAVITY_NOT_RUNNING_HINT),
};

/// Explicit read-only RPC allowlist. NEVER add state-changing RPCs (such as ClaimBankedQuotaReset).
const ALLOWED_RPC_PATHS: [&str; 2] = [GET_USER_STATUS_PATH, RETRIEVE_USER_QUOTA_SUMMARY_PATH];

static PLAIN_LOOPBACK_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
static HTTPS_LOOPBACK_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();

/// Standard loopback HTTP client (no TLS bypass) preferred for Antigravity `httpPort`.
pub fn build_plain_loopback_client() -> Result<reqwest::Client, ProviderFetchError> {
    reqwest::Client::builder()
        .tls_built_in_root_certs(false)
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))
}

/// Dedicated HTTPS fallback client strictly for loopback (`127.0.0.1`) Antigravity `httpsPort`
/// when `httpPort` is unavailable. Self-signed TLS verification is disabled ONLY here.
pub fn build_https_loopback_client() -> Result<reqwest::Client, ProviderFetchError> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .tls_built_in_root_certs(false)
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))
}

pub(super) fn cached_plain_loopback_client() -> Result<&'static reqwest::Client, ProviderFetchError>
{
    PLAIN_LOOPBACK_CLIENT
        .get_or_init(|| build_plain_loopback_client().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|msg| ProviderFetchError::Network(msg.clone()))
}

pub(super) fn cached_https_loopback_client() -> Result<&'static reqwest::Client, ProviderFetchError>
{
    HTTPS_LOOPBACK_CLIENT
        .get_or_init(|| build_https_loopback_client().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|msg| ProviderFetchError::Network(msg.clone()))
}

pub(super) fn validate_allowed_rpc_path(path: &str) -> Result<&'static str, ProviderFetchError> {
    ALLOWED_RPC_PATHS
        .iter()
        .copied()
        .find(|&allowed| allowed == path)
        .ok_or_else(|| {
            ProviderFetchError::Network(format!("허용되지 않은 Antigravity RPC 경로 차단: {path}"))
        })
}

/// Single loopback RPC helper enforcing the strict two-method read-only allowlist.
async fn post_allowed_loopback_rpc(
    client: &reqwest::Client,
    base_origin: &str,
    rpc_path: &str,
    csrf_token: &str,
    body: &serde_json::Value,
) -> Result<String, ProviderFetchError> {
    let allowed_path = validate_allowed_rpc_path(rpc_path)?;
    let endpoint_url = format!("{base_origin}{allowed_path}");
    let req = client
        .post(&endpoint_url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("Connect-Protocol-Version", "1")
        .header("X-Codeium-Csrf-Token", csrf_token)
        .json(body);
    let resp = send_checked(req, &ANTIGRAVITY_LOOPBACK_POLICY, Some(csrf_token)).await?;
    read_text(resp, Some(csrf_token)).await
}

/// True when this Antigravity build does not offer the RPC at all (Connect `unimplemented` is sent
/// as `501`, older servers answer `404`). Timeouts and other failures are temporary.
fn is_rpc_unavailable(err: &ProviderFetchError) -> bool {
    matches!(
        err,
        ProviderFetchError::ServerError(501)
            | ProviderFetchError::UnexpectedStatus { code: 404, .. }
    )
}

pub(super) async fn fetch_antigravity_from_origin(
    client: &reqwest::Client,
    account_id: &str,
    base_origin: &str,
    csrf_token: &str,
    ls_version: Option<&str>,
) -> Result<AntigravityFetchOutcome, ProviderFetchError> {
    let status_body = json!({
        "metadata": {
            "ideName": "antigravity",
            "extensionName": "antigravity",
            "locale": "en"
        }
    });
    let raw_status = post_allowed_loopback_rpc(
        client,
        base_origin,
        GET_USER_STATUS_PATH,
        csrf_token,
        &status_body,
    )
    .await?;
    let now_iso = Utc::now().to_rfc3339();
    let mut outcome =
        parse_antigravity_user_status(account_id, &raw_status, &now_iso, ls_version)?;

    // Second read-only call: RetrieveUserQuotaSummary (body `{}`, never forceRefresh).
    // If the RPC does not exist, cannot be parsed, or has no Gemini group, fall back cleanly to the
    // GetUserStatus pools. A temporary failure is an error instead: the pools cover fewer limits
    // under other window ids, so falling back would drop the 5h/weekly bars and fire alerts again.
    let summary_body = json!({});
    let raw_summary = match post_allowed_loopback_rpc(
        client,
        base_origin,
        RETRIEVE_USER_QUOTA_SUMMARY_PATH,
        csrf_token,
        &summary_body,
    )
    .await
    {
        Ok(raw) => raw,
        Err(err) if is_rpc_unavailable(&err) => return Ok(outcome),
        Err(err) => return Err(err),
    };
    if let Ok(summary_windows) = parse_antigravity_quota_summary(&raw_summary, &now_iso, ls_version)
    {
        if !summary_windows.is_empty() {
            outcome.snapshot.peak_used_percent =
                AccountQuotaSnapshot::compute_peak_used(&summary_windows);
            outcome.snapshot.windows = summary_windows;
        }
    }

    Ok(outcome)
}

fn error_specificity(err: &ProviderFetchError) -> u8 {
    match err {
        ProviderFetchError::SourceNotRunning(_) => 0,
        ProviderFetchError::Network(_) | ProviderFetchError::UnexpectedStatus { .. } => 1,
        ProviderFetchError::ServerError(_) | ProviderFetchError::TemporarilyBlocked => 2,
        ProviderFetchError::RateLimited { .. } => 3,
        ProviderFetchError::AuthExpired(_) | ProviderFetchError::LocalUnauthorized(_) => 4,
        ProviderFetchError::Parse(_)
        | ProviderFetchError::NoOrganization
        | ProviderFetchError::LoginMissing(_)
        | ProviderFetchError::VaultUnavailable(_) => 5,
    }
}

fn keep_more_specific_error(
    best: &mut Option<ProviderFetchError>,
    candidate: ProviderFetchError,
) {
    let replace = match best {
        None => true,
        Some(existing) => error_specificity(&candidate) > error_specificity(existing),
    };
    if replace {
        *best = Some(candidate);
    }
}

async fn try_hub_endpoint(
    client: &reqwest::Client,
    scheme: &str,
    port: u16,
    account_id: &str,
    hub: &HubConnectionInfo,
) -> Result<AntigravityFetchOutcome, ProviderFetchError> {
    let origin = format!("{scheme}://127.0.0.1:{port}");
    fetch_antigravity_from_origin(
        client,
        account_id,
        &origin,
        &hub.csrf_token,
        hub.ls_version.as_deref(),
    )
    .await
}

pub(super) async fn fetch_antigravity_quota_from_hubs(
    account_id: &str,
    hubs: &[HubConnectionInfo],
) -> Result<AntigravityFetchOutcome, ProviderFetchError> {
    if hubs.is_empty() {
        return Err(ProviderFetchError::antigravity_not_running());
    }

    let plain_client = cached_plain_loopback_client()?;
    let mut best_err: Option<ProviderFetchError> = None;

    for hub in hubs {
        if let Some(http_port) = hub.http_port {
            match try_hub_endpoint(plain_client, "http", http_port, account_id, hub).await {
                Ok(outcome) => return Ok(outcome),
                Err(err) => keep_more_specific_error(&mut best_err, err),
            }
        }

        if let Some(https_port) = hub.https_port {
            let https_client = cached_https_loopback_client()?;
            match try_hub_endpoint(https_client, "https", https_port, account_id, hub).await {
                Ok(outcome) => return Ok(outcome),
                Err(err) => keep_more_specific_error(&mut best_err, err),
            }
        }
    }

    Err(best_err.unwrap_or_else(ProviderFetchError::antigravity_not_running))
}

/// Discovers live Antigravity hubs and queries `GetUserStatus` + `RetrieveUserQuotaSummary` over
/// loopback (`127.0.0.1`), preferring plain HTTP on `httpPort` (no TLS bypass) with fallback to
/// `httpsPort`, trying the newest live hub first and falling back to older live hubs if needed.
pub async fn fetch_antigravity_quota_from_home(
    account_id: &str,
    home_dir: &Path,
) -> Result<AntigravityFetchOutcome, ProviderFetchError> {
    let daemon_dir = antigravity_daemon_dir(home_dir);
    let hubs = discover_live_hubs_in_dir(&daemon_dir, |pid| {
        is_pid_running_agy_in_home(pid, home_dir)
    });
    fetch_antigravity_quota_from_hubs(account_id, &hubs).await
}
