use crate::models::{AccountQuotaSnapshot, ProviderType, QuotaWindow, WindowKind};
use crate::net_diag::describe_reqwest_error;
use crate::providers::{clamp_pct, ProviderFetchError};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const ANTIGRAVITY_NOT_RUNNING_HINT: &str = "Antigravity를 실행하면 갱신됩니다";
const GET_USER_STATUS_PATH: &str =
    "/exa.language_server_pb.LanguageServerService/GetUserStatus";

#[derive(Clone, PartialEq, Eq)]
pub struct HubConnectionInfo {
    pub pid: u32,
    pub http_port: Option<u16>,
    pub https_port: Option<u16>,
    pub ls_version: Option<String>,
    csrf_token: String,
    pub modified_at: Option<SystemTime>,
    pub file_name: String,
}

// Custom Debug ensures csrf_token is NEVER printed in logs, errors, or panics.
impl fmt::Debug for HubConnectionInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HubConnectionInfo")
            .field("pid", &self.pid)
            .field("http_port", &self.http_port)
            .field("https_port", &self.https_port)
            .field("ls_version", &self.ls_version)
            .field("csrf_token", &"[REDACTED]")
            .field("file_name", &self.file_name)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AntigravityDetection {
    pub installed: bool,
    pub running: bool,
    pub ls_version: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AntigravityFetchOutcome {
    pub snapshot: AccountQuotaSnapshot,
    pub discovered_plan_label: Option<String>,
    pub discovered_email: Option<String>,
    pub ls_version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawHubFile {
    pid: Option<u32>,
    http_port: Option<u16>,
    https_port: Option<u16>,
    ls_version: Option<String>,
    csrf_token: Option<String>,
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

pub fn antigravity_binary_path(home_dir: &Path) -> PathBuf {
    home_dir.join(".gemini").join("bin").join("agy.exe")
}

pub fn antigravity_daemon_dir(home_dir: &Path) -> PathBuf {
    home_dir
        .join(".gemini")
        .join("antigravity")
        .join("daemon")
}

pub fn detect_antigravity_in_home(home_dir: &Path) -> AntigravityDetection {
    detect_antigravity_with_checker(home_dir, is_pid_running_agy)
}

pub fn detect_antigravity_with_checker<F>(
    home_dir: &Path,
    is_live_agy_pid: F,
) -> AntigravityDetection
where
    F: Fn(u32) -> bool,
{
    let daemon_dir = antigravity_daemon_dir(home_dir);
    let installed = antigravity_binary_path(home_dir).exists() || daemon_dir.exists();
    let live_hubs = discover_live_hubs_in_dir(&daemon_dir, is_live_agy_pid);
    let ls_version = live_hubs.first().and_then(|h| h.ls_version.clone());
    AntigravityDetection {
        installed,
        running: !live_hubs.is_empty(),
        ls_version,
    }
}

/// Scans `hub_*.json` inside `daemon_dir`, keeping ONLY files whose PID is a currently
/// running `agy.exe` process. Never deletes any hub file (owned by Antigravity).
/// Results are sorted newest-first by modified timestamp.
pub fn discover_live_hubs_in_dir<F>(daemon_dir: &Path, is_live_agy_pid: F) -> Vec<HubConnectionInfo>
where
    F: Fn(u32) -> bool,
{
    let Ok(entries) = fs::read_dir(daemon_dir) else {
        return Vec::new();
    };

    let mut hubs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !file_name.starts_with("hub_") || !file_name.ends_with(".json") {
            continue;
        }

        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(parsed) = serde_json::from_str::<RawHubFile>(&raw) else {
            continue;
        };

        let Some(pid) = parsed.pid.filter(|&p| p > 0) else {
            continue;
        };
        let http_port = parsed.http_port.filter(|&p| p > 0);
        let https_port = parsed.https_port.filter(|&p| p > 0);
        if http_port.is_none() && https_port.is_none() {
            continue;
        }
        let Some(csrf_token) = parsed
            .csrf_token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
        else {
            continue;
        };

        if !is_live_agy_pid(pid) {
            continue;
        }

        let modified_at = entry.metadata().ok().and_then(|m| m.modified().ok());
        hubs.push(HubConnectionInfo {
            pid,
            http_port,
            https_port,
            ls_version: parsed.ls_version,
            csrf_token,
            modified_at,
            file_name: file_name.to_string(),
        });
    }

    hubs.sort_by(|a, b| {
        b.modified_at
            .cmp(&a.modified_at)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });
    hubs
}

/// Checks via native Win32 APIs (`OpenProcess` + `GetExitCodeProcess` + `QueryFullProcessImageNameW`)
/// whether `pid` is a currently running `agy.exe` process. Never spawns `tasklist`.
#[cfg(windows)]
pub fn is_pid_running_agy(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return false;
    }

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }

        let mut exit_code: u32 = 0;
        let still_running =
            GetExitCodeProcess(handle, &mut exit_code) != 0 && exit_code == STILL_ACTIVE as u32;

        let mut is_agy = false;
        if still_running {
            let mut buf = [0u16; 1024];
            let mut size = buf.len() as u32;
            if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) != 0 && size > 0 {
                let image_path = String::from_utf16_lossy(&buf[..size as usize]);
                if let Some(exe_name) = Path::new(&image_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                {
                    is_agy = exe_name.eq_ignore_ascii_case("agy.exe");
                }
            }
        }

        CloseHandle(handle);
        is_agy
    }
}

#[cfg(not(windows))]
pub fn is_pid_running_agy(_pid: u32) -> bool {
    false
}

/// Standard loopback HTTP client (no TLS bypass) preferred for Antigravity `httpPort`.
pub fn build_plain_loopback_client() -> Result<reqwest::Client, ProviderFetchError> {
    reqwest::Client::builder()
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
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| ProviderFetchError::Network(describe_reqwest_error(&e)))
}

fn sanitize_error_text(text: &str, csrf_token: &str) -> String {
    if csrf_token.is_empty() {
        return text.to_string();
    }
    text.replace(csrf_token, "[REDACTED]")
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

/// Parses an Antigravity `GetUserStatus` JSON response into a normalized `AccountQuotaSnapshot`.
/// - Emits one `QuotaWindow` per quota pool containing at least one `Gemini` model.
/// - Hides non-Gemini pools (e.g. Claude models inside Antigravity).
/// - Applies the Proto3 zero-value omission rule (`remainingFraction` absent with `resetTime` present => 100% used).
/// - Emits `WindowKind::Unknown` with `cycle_duration_seconds: None` until cycle length is confirmed.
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
        let rem_fraction = match (quota.remaining_fraction, &quota.reset_time) {
            (Some(val), _) if val.is_finite() => val.clamp(0.0, 1.0),
            (None, Some(_)) => 0.0, // Proto3 omitted zero remainingFraction => 100% used
            _ => 1.0,
        };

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
        let used_percent = clamp_pct((1.0 - pool.remaining_fraction) * 100.0);
        let remaining_percent = clamp_pct(pool.remaining_fraction * 100.0);
        let (label, short_label) =
            build_gemini_pool_labels(&pool.gemini_labels, idx, total_gemini_pools);

        windows.push(QuotaWindow {
            window_id: format!("antigravity_gemini_pool_{}", idx + 1),
            label,
            short_label: short_label.clone(),
            window_kind: WindowKind::Unknown,
            cycle_duration_seconds: None,
            used_percent,
            remaining_percent,
            resets_at: pool.reset_time,
            model_tag: Some(short_label),
            extra_credits_used_usd: None,
            extra_credits_limit_usd: None,
        });
    }

    let peak_used_percent = windows
        .iter()
        .map(|w| w.used_percent)
        .fold(0.0_f64, f64::max);

    Ok(AntigravityFetchOutcome {
        snapshot: AccountQuotaSnapshot {
            account_id: account_id.to_string(),
            provider: ProviderType::Gemini,
            fetched_at: fetched_at_iso.to_string(),
            windows,
            peak_used_percent,
            is_stale: false,
            error_message: None,
        },
        discovered_plan_label,
        discovered_email,
        ls_version: ls_version.map(str::to_string),
    })
}

async fn fetch_user_status_from_url(
    client: &reqwest::Client,
    account_id: &str,
    endpoint_url: &str,
    csrf_token: &str,
    ls_version: Option<&str>,
) -> Result<AntigravityFetchOutcome, ProviderFetchError> {
    let resp = client
        .post(endpoint_url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("Connect-Protocol-Version", "1")
        .header("X-Codeium-Csrf-Token", csrf_token)
        .json(&json!({
            "metadata": {
                "ideName": "antigravity",
                "extensionName": "antigravity",
                "locale": "en"
            }
        }))
        .send()
        .await
        .map_err(|e| {
            if e.is_connect() {
                ProviderFetchError::SourceNotRunning(ANTIGRAVITY_NOT_RUNNING_HINT.to_string())
            } else {
                let msg = sanitize_error_text(&describe_reqwest_error(&e), csrf_token);
                ProviderFetchError::Network(msg)
            }
        })?;

    let status = resp.status();
    if !status.is_success() {
        let code = status.as_u16();
        if code == 401 || code == 403 {
            return Err(ProviderFetchError::LocalUnauthorized(
                "Antigravity 인증 토큰이 갱신되었습니다. 다음 주기에 다시 조회합니다.".to_string(),
            ));
        }
        if code >= 500 {
            return Err(ProviderFetchError::ServerError(code));
        }
        return Err(ProviderFetchError::Network(format!(
            "Antigravity HTTP {code}"
        )));
    }

    let raw = resp
        .text()
        .await
        .map_err(|e| {
            ProviderFetchError::Network(sanitize_error_text(
                &describe_reqwest_error(&e),
                csrf_token,
            ))
        })?;
    let now_iso = Utc::now().to_rfc3339();
    parse_antigravity_user_status(account_id, &raw, &now_iso, ls_version)
}

/// Discovers live Antigravity hubs and queries `GetUserStatus` over loopback (`127.0.0.1`),
/// preferring plain HTTP on `httpPort` (no TLS bypass) with fallback to `httpsPort`, trying the
/// newest live hub first and falling back to older live hubs if needed.
pub async fn fetch_antigravity_quota_from_home(
    account_id: &str,
    home_dir: &Path,
) -> Result<AntigravityFetchOutcome, ProviderFetchError> {
    let daemon_dir = antigravity_daemon_dir(home_dir);
    let hubs = discover_live_hubs_in_dir(&daemon_dir, is_pid_running_agy);
    if hubs.is_empty() {
        return Err(ProviderFetchError::SourceNotRunning(
            ANTIGRAVITY_NOT_RUNNING_HINT.to_string(),
        ));
    }

    let plain_client = build_plain_loopback_client()?;
    let mut https_client: Option<reqwest::Client> = None;
    let mut last_err: Option<ProviderFetchError> = None;

    for hub in &hubs {
        if let Some(http_port) = hub.http_port {
            let url = format!("http://127.0.0.1:{http_port}{GET_USER_STATUS_PATH}");
            match fetch_user_status_from_url(
                &plain_client,
                account_id,
                &url,
                &hub.csrf_token,
                hub.ls_version.as_deref(),
            )
            .await
            {
                Ok(outcome) => return Ok(outcome),
                Err(err) => {
                    last_err = Some(err);
                }
            }
        }

        if let Some(https_port) = hub.https_port {
            let client = match https_client.as_ref() {
                Some(c) => c,
                None => {
                    let built = build_https_loopback_client()?;
                    https_client.insert(built)
                }
            };
            let url = format!("https://127.0.0.1:{https_port}{GET_USER_STATUS_PATH}");
            match fetch_user_status_from_url(
                client,
                account_id,
                &url,
                &hub.csrf_token,
                hub.ls_version.as_deref(),
            )
            .await
            {
                Ok(outcome) => return Ok(outcome),
                Err(err) => {
                    last_err = Some(err);
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| {
        ProviderFetchError::SourceNotRunning(ANTIGRAVITY_NOT_RUNNING_HINT.to_string())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const REDACTED_USER_STATUS_FIXTURE: &str = r#"{
      "userStatus": {
        "name": "Test User",
        "email": "user@example.com",
        "profilePictureUrl": "https://example.invalid/avatar.png",
        "userTier": {
          "description": "Google AI Pro"
        },
        "planStatus": {
          "planInfo": {
            "planName": "Pro"
          }
        },
        "cascadeModelConfigData": {
          "clientModelConfigs": [
            {
              "label": "Gemini 4 Neon (High)",
              "quotaInfo": {
                "remainingFraction": 0.3254452,
                "resetTime": "2026-12-07T08:53:40Z"
              }
            },
            {
              "label": "Gemini 4 Carbon (High)",
              "quotaInfo": {
                "remainingFraction": 0.3254452,
                "resetTime": "2026-12-07T08:53:40Z"
              }
            },
            {
              "label": "Orchestrator (Neon)",
              "quotaInfo": {
                "remainingFraction": 0.3254452,
                "resetTime": "2026-12-07T08:53:40Z"
              }
            },
            {
              "label": "Claude Opus 5.5 (High)",
              "quotaInfo": {
                "remainingFraction": 1.0,
                "resetTime": "2026-12-07T12:33:51Z"
              }
            },
            {
              "label": "Claude Sonnet 5.5 (High)",
              "quotaInfo": {
                "remainingFraction": 1.0,
                "resetTime": "2026-12-07T12:33:51Z"
              }
            }
          ]
        }
      }
    }"#;

    #[allow(dead_code)]
    const REDACTED_QUOTA_SUMMARY_FIXTURE: &str = r#"{
      "response": {
        "groups": [
          {
            "displayName": "Gemini Models",
            "description": "Models within this group: Gemini 4 Neon, Gemini 4 Carbon, Gemini 4 Hydrogen, Orchestrator (Neon), Orchestrator (Carbon), Orchestrator (Argon)",
            "buckets": [
              {
                "bucketId": "synthetic-bucket-gemini-weekly",
                "displayName": "Weekly Limit Remaining",
                "description": "You have used some of your weekly limit.",
                "window": "weekly",
                "remainingFraction": 0.60,
                "resetTime": "2026-12-11T01:00:00Z"
              },
              {
                "bucketId": "synthetic-bucket-gemini-5h",
                "displayName": "Five Hour Limit Remaining",
                "description": "You have used some of your 5-hour limit.",
                "window": "5h",
                "remainingFraction": 0.35,
                "resetTime": "2026-12-07T08:53:40Z"
              }
            ]
          },
          {
            "displayName": "Claude and GPT models",
            "description": "Models within this group: Claude Opus 5.5, Claude Sonnet 5.5",
            "buckets": [
              {
                "bucketId": "synthetic-bucket-claude-weekly",
                "displayName": "Weekly Limit Remaining",
                "window": "weekly",
                "remainingFraction": 1.0
              },
              {
                "bucketId": "synthetic-bucket-claude-5h",
                "displayName": "Five Hour Limit Remaining",
                "window": "5h",
                "remainingFraction": 1.0
              }
            ]
          }
        ],
        "bankedResets": []
      }
    }"#;

    #[test]
    fn discovers_newest_live_hub_ignores_dead_pids_and_never_deletes_files() {
        let dir = tempdir().unwrap();
        let daemon_dir = antigravity_daemon_dir(dir.path());
        fs::create_dir_all(&daemon_dir).unwrap();

        let dead_path = daemon_dir.join("hub_10001.json");
        let old_live_path = daemon_dir.join("hub_10002.json");
        let new_live_path = daemon_dir.join("hub_10003.json");
        let unrelated_path = daemon_dir.join("other.json");

        fs::write(
            &dead_path,
            r#"{"pid":9999,"httpPort":10001,"httpsPort":20001,"lsVersion":"2.38.0","csrfToken":"tok-dead"}"#,
        )
        .unwrap();
        fs::write(
            &old_live_path,
            r#"{"pid":1111,"httpPort":10002,"httpsPort":20002,"lsVersion":"2.37.0","csrfToken":"tok-old-live"}"#,
        )
        .unwrap();
        // Ensure distinct mtime on Windows filesystem
        thread::sleep(Duration::from_millis(25));
        fs::write(
            &new_live_path,
            r#"{"pid":2222,"httpPort":10003,"httpsPort":20003,"lsVersion":"2.38.0","csrfToken":"tok-new-live"}"#,
        )
        .unwrap();
        fs::write(&unrelated_path, r#"{"pid":2222}"#).unwrap();

        let hubs = discover_live_hubs_in_dir(&daemon_dir, |pid| pid == 1111 || pid == 2222);
        assert_eq!(hubs.len(), 2);
        assert_eq!(hubs[0].pid, 2222);
        assert_eq!(hubs[0].http_port, Some(10003));
        assert_eq!(hubs[0].https_port, Some(20003));
        assert_eq!(hubs[1].pid, 1111);

        // Must never delete stale hub files owned by Antigravity
        assert!(dead_path.exists());
        assert!(old_live_path.exists());
        assert!(new_live_path.exists());
    }

    #[test]
    fn redacts_csrf_token_in_debug_and_error_text() {
        let secret = "csrf-super-secret-0000-1111-2222";
        let hub = HubConnectionInfo {
            pid: 4242,
            http_port: Some(12345),
            https_port: Some(12346),
            ls_version: Some("2.38.0".to_string()),
            csrf_token: secret.to_string(),
            modified_at: None,
            file_name: "hub_12345.json".to_string(),
        };

        let dbg = format!("{hub:?}");
        assert!(!dbg.contains(secret));
        assert!(dbg.contains("[REDACTED]"));

        let scrubbed = sanitize_error_text(&format!("request failed with {secret}"), secret);
        assert!(!scrubbed.contains(secret));
        assert!(scrubbed.contains("[REDACTED]"));
    }

    #[test]
    fn parses_redacted_fixture_extracting_gemini_pool_only_with_unknown_cycle() {
        let outcome = parse_antigravity_user_status(
            "acct-agy-1",
            REDACTED_USER_STATUS_FIXTURE,
            "2026-12-07T07:00:00Z",
            Some("2.38.0"),
        )
        .unwrap();

        assert_eq!(
            outcome.discovered_plan_label.as_deref(),
            Some("Google AI Pro")
        );
        assert_eq!(
            outcome.discovered_email.as_deref(),
            Some("user@example.com")
        );
        // Claude pool hidden; all Gemini + Orchestrator entries sharing quota collapse into 1 window
        assert_eq!(outcome.snapshot.windows.len(), 1);
        let win = &outcome.snapshot.windows[0];
        assert_eq!(win.label, "Gemini 통합 한도");
        assert_eq!(win.short_label, "Gemini");
        assert_eq!(win.window_kind, WindowKind::Unknown);
        assert_eq!(win.cycle_duration_seconds, None);
        assert!((win.remaining_percent - 32.54452).abs() < 1e-4);
        assert!((win.used_percent - 67.45548).abs() < 1e-4);
        assert_eq!(win.resets_at.as_deref(), Some("2026-12-07T08:53:40Z"));
        assert!((outcome.snapshot.peak_used_percent - 67.45548).abs() < 1e-4);
    }

    #[test]
    fn proto3_omitted_remaining_fraction_with_reset_time_means_100_percent_used() {
        let fixture = r#"{
          "userStatus": {
            "cascadeModelConfigData": {
              "clientModelConfigs": [
                {
                  "label": "Gemini 4 Neon (High)",
                  "quotaInfo": {
                    "resetTime": "2026-12-07T08:53:40Z"
                  }
                }
              ]
            }
          }
        }"#;

        let outcome = parse_antigravity_user_status(
            "acct-agy-2",
            fixture,
            "2026-12-07T07:00:00Z",
            Some("2.38.0"),
        )
        .unwrap();

        assert_eq!(outcome.snapshot.windows.len(), 1);
        assert_eq!(outcome.snapshot.windows[0].used_percent, 100.0);
        assert_eq!(outcome.snapshot.windows[0].remaining_percent, 0.0);
    }

    #[test]
    fn parse_error_names_ls_version_on_unexpected_shape() {
        let err = parse_antigravity_user_status(
            "acct-agy-3",
            r#"{"unexpected":true}"#,
            "2026-12-07T07:00:00Z",
            Some("2.99.0"),
        )
        .unwrap_err();

        match err {
            ProviderFetchError::Parse(msg) => {
                assert!(msg.contains("2.99.0"), "expected lsVersion in error: {msg}");
            }
            other => panic!("expected Parse error, got {other:?}"),
        }
    }

    fn request_complete(raw: &[u8]) -> bool {
        let Some(head_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
            return false;
        };
        let head = String::from_utf8_lossy(&raw[..head_end]).to_ascii_lowercase();
        let content_length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(0);
        raw.len() >= head_end + 4 + content_length
    }

    async fn serve_once(
        status_line: &'static str,
        body: &'static str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://{}{}",
            listener.local_addr().unwrap(),
            GET_USER_STATUS_PATH
        );
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if request_complete(&raw) {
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

    #[tokio::test]
    async fn loopback_request_sends_get_user_status_and_handles_200_and_401() {
        let client = build_plain_loopback_client().unwrap();
        let token = "test-csrf-token-redacted";

        let (url_ok, server_ok) = serve_once("HTTP/1.1 200 OK", REDACTED_USER_STATUS_FIXTURE).await;
        let outcome =
            fetch_user_status_from_url(&client, "acct-1", &url_ok, token, Some("2.38.0"))
                .await
                .unwrap();
        let req = server_ok.await.unwrap();
        let req_lower = req.to_ascii_lowercase();
        assert!(req.starts_with(&format!("POST {GET_USER_STATUS_PATH}")));
        assert!(req_lower.contains("connect-protocol-version: 1"));
        assert!(req_lower.contains(&format!("x-codeium-csrf-token: {token}")));
        assert_eq!(outcome.snapshot.windows.len(), 1);

        let (url_401, server_401) = serve_once(
            "HTTP/1.1 401 Unauthorized",
            r#"{"code":"unauthenticated","message":"missing CSRF token"}"#,
        )
        .await;
        let err = fetch_user_status_from_url(&client, "acct-1", &url_401, token, Some("2.38.0"))
            .await
            .unwrap_err();
        server_401.await.unwrap();
        assert!(matches!(err, ProviderFetchError::LocalUnauthorized(_)));
        assert!(!format!("{err:?}").contains(token));
        assert!(!err.to_string().contains(token));
    }

    #[tokio::test]
    async fn no_live_hub_returns_source_not_running_never_auth_expired() {
        let dir = tempdir().unwrap();
        let err = fetch_antigravity_quota_from_home("acct-1", dir.path())
            .await
            .unwrap_err();
        match err {
            ProviderFetchError::SourceNotRunning(msg) => {
                assert_eq!(msg, ANTIGRAVITY_NOT_RUNNING_HINT);
            }
            other => panic!("expected SourceNotRunning, got {other:?}"),
        }
    }

    #[tokio::test]
    #[ignore = "reads live local Antigravity hub file; run only with explicit user permission"]
    async fn live_local_antigravity_get_user_status_smoke() {
        let home = std::env::var("USERPROFILE").expect("USERPROFILE env var");
        let outcome = fetch_antigravity_quota_from_home("live-check", Path::new(&home))
            .await
            .expect("live GetUserStatus failed");
        println!(
            "lsVersion={:?}, plan={:?}, gemini_windows={}",
            outcome.ls_version,
            outcome.discovered_plan_label,
            outcome.snapshot.windows.len()
        );
        for w in &outcome.snapshot.windows {
            println!(
                "  window={} used={:.1}% rem={:.1}% resets_at={:?}",
                w.label, w.used_percent, w.remaining_percent, w.resets_at
            );
        }
    }
}
