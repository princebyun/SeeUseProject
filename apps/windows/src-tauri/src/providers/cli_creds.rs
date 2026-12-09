use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum CliCredsLoadError {
    NotFound(PathBuf),
    Invalid(String),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawClaudeCliFile {
    claude_ai_oauth: Option<ClaudeCliOauth>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeCliOauth {
    pub access_token: Option<String>,
    #[allow(dead_code)]
    pub refresh_token: Option<String>,
    pub expires_at: Option<i64>,
    pub subscription_type: Option<String>,
    pub rate_limit_tier: Option<String>,
}

impl ClaudeCliOauth {
    pub fn trimmed_access_token(&self) -> Option<String> {
        self.access_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    /// Returns the trimmed `access_token` only if present and not expired (`now_ms < expires_at`).
    pub fn valid_access_token(&self, now_ms: i64) -> Option<String> {
        let token = self.trimmed_access_token()?;
        if let Some(expiry_ms) = self.expires_at {
            if now_ms >= expiry_ms {
                return None;
            }
        }
        Some(token)
    }
}

#[derive(Debug, Deserialize)]
pub struct GeminiCliOauth {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expiry_date: Option<i64>,
}

impl GeminiCliOauth {
    pub fn trimmed_access_token(&self) -> Option<String> {
        self.access_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    pub fn has_any_token(&self) -> bool {
        let has_access = self.trimmed_access_token().is_some();
        let has_refresh = self
            .refresh_token
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        has_access || has_refresh
    }

    /// Returns the trimmed `access_token` only if present and not expired (`now_ms < expiry_date`).
    pub fn valid_access_token(&self, now_ms: i64) -> Option<String> {
        let token = self.trimmed_access_token()?;
        if let Some(expiry_ms) = self.expiry_date {
            if now_ms >= expiry_ms {
                return None;
            }
        }
        Some(token)
    }
}

pub fn claude_cli_credentials_path(home_dir: &Path) -> PathBuf {
    home_dir.join(".claude").join(".credentials.json")
}

pub fn gemini_cli_credentials_path(home_dir: &Path) -> PathBuf {
    home_dir.join(".gemini").join("oauth_creds.json")
}

pub fn load_claude_cli(home_dir: &Path) -> Result<ClaudeCliOauth, CliCredsLoadError> {
    let path = claude_cli_credentials_path(home_dir);
    if !path.exists() {
        return Err(CliCredsLoadError::NotFound(path));
    }
    let raw = fs::read_to_string(&path).map_err(|e| CliCredsLoadError::Invalid(e.to_string()))?;
    let parsed: RawClaudeCliFile =
        serde_json::from_str(&raw).map_err(|e| CliCredsLoadError::Invalid(e.to_string()))?;
    parsed.claude_ai_oauth.ok_or_else(|| {
        CliCredsLoadError::Invalid("missing `claudeAiOauth` section in .credentials.json".into())
    })
}

pub fn load_gemini_cli(home_dir: &Path) -> Result<GeminiCliOauth, CliCredsLoadError> {
    let path = gemini_cli_credentials_path(home_dir);
    if !path.exists() {
        return Err(CliCredsLoadError::NotFound(path));
    }
    let raw = fs::read_to_string(&path).map_err(|e| CliCredsLoadError::Invalid(e.to_string()))?;
    serde_json::from_str::<GeminiCliOauth>(&raw)
        .map_err(|e| CliCredsLoadError::Invalid(e.to_string()))
}
