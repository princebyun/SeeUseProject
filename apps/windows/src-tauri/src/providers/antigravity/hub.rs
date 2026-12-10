use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, PartialEq, Eq)]
pub struct HubConnectionInfo {
    pub pid: u32,
    pub http_port: Option<u16>,
    pub https_port: Option<u16>,
    pub ls_version: Option<String>,
    pub(super) csrf_token: String,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AntigravityDetection {
    pub installed: bool,
    pub running: bool,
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

pub fn antigravity_bin_dir(home_dir: &Path) -> PathBuf {
    home_dir.join(".gemini").join("bin")
}

pub fn antigravity_binary_path(home_dir: &Path) -> PathBuf {
    antigravity_bin_dir(home_dir).join("agy.exe")
}

pub fn antigravity_daemon_dir(home_dir: &Path) -> PathBuf {
    home_dir
        .join(".gemini")
        .join("antigravity")
        .join("daemon")
}

pub fn detect_antigravity_in_home(home_dir: &Path) -> AntigravityDetection {
    detect_antigravity_with_checker(home_dir, |pid| is_pid_running_agy_in_home(pid, home_dir))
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

fn normalize_dir_for_compare(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy();
    let without_verbatim = raw
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| raw.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or_else(|| raw.into_owned());
    let unified = without_verbatim.replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    if cfg!(windows) {
        trimmed.to_lowercase()
    } else {
        trimmed.to_string()
    }
}

/// Pure check verifying that `image` resides directly inside `<home_dir>/.gemini/bin`
/// and has file name `agy.exe` or `agy.exe.old.<non-empty-suffix>` (case-insensitive).
/// Requiring the `.gemini/bin` parent directory keeps PID-reuse protection against stale hub files.
pub fn is_agy_image_path(image: &Path, home_dir: &Path) -> bool {
    if image
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }

    let Some(file_name) = image.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower_name = file_name.to_ascii_lowercase();
    let name_matches = lower_name == "agy.exe"
        || lower_name
            .strip_prefix("agy.exe.old.")
            .is_some_and(|suffix| !suffix.is_empty());
    if !name_matches {
        return false;
    }

    let Some(parent) = image.parent() else {
        return false;
    };
    let expected_bin = antigravity_bin_dir(home_dir);
    normalize_dir_for_compare(parent) == normalize_dir_for_compare(&expected_bin)
}

/// Checks via native Win32 APIs (`OpenProcess` + `GetExitCodeProcess` + `QueryFullProcessImageNameW`)
/// whether `pid` is a currently running Antigravity binary (`agy.exe` or updater-renamed
/// `agy.exe.old.<suffix>`) inside `<home_dir>/.gemini/bin`. Never spawns `tasklist`.
#[cfg(windows)]
pub fn is_pid_running_agy_in_home(pid: u32, home_dir: &Path) -> bool {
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
                is_agy = is_agy_image_path(Path::new(&image_path), home_dir);
            }
        }

        CloseHandle(handle);
        is_agy
    }
}

#[cfg(not(windows))]
pub fn is_pid_running_agy_in_home(_pid: u32, _home_dir: &Path) -> bool {
    false
}
