use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderType {
    Claude,
    Gemini,
}

impl ProviderType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ProviderType::Claude => "claude",
            ProviderType::Gemini => "gemini",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    WebSession,
    CliOauth,
    AntigravityLocal,
    OauthPkce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthStatus {
    Active,
    RateLimited,
    AuthExpired,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    #[serde(rename = "rolling_5h")]
    Rolling5h,
    #[serde(rename = "daily_24h")]
    Daily24h,
    #[serde(rename = "weekly_7d")]
    Weekly7d,
    #[serde(rename = "monthly_extra")]
    MonthlyExtra,
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaDisplayMode {
    Used,
    Remaining,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactResetMode {
    Datetime,
    Countdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderAccount {
    pub account_id: String,
    pub provider: ProviderType,
    pub alias: String,
    pub email_or_identifier: Option<String>,
    pub organization_id: Option<String>,
    pub auth_method: AuthMethod,
    pub plan_label: Option<String>,
    pub monthly_subscription_usd: f64,
    #[serde(default)]
    pub plan_customized: bool,
    pub enabled: bool,
    pub auth_status: AuthStatus,
    pub created_at: String,
    pub last_success_at: Option<String>,
    pub backoff_until: Option<String>,
}

pub fn normalize_alias(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

impl ProviderAccount {
    #[allow(clippy::too_many_arguments)]
    pub fn new_active(
        account_id: String,
        provider: ProviderType,
        alias: String,
        email_or_identifier: Option<String>,
        organization_id: Option<String>,
        auth_method: AuthMethod,
        plan_label: Option<String>,
        monthly_subscription_usd: f64,
    ) -> Self {
        Self {
            account_id,
            provider,
            alias,
            email_or_identifier,
            organization_id,
            auth_method,
            plan_label,
            monthly_subscription_usd,
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: chrono::Utc::now().to_rfc3339(),
            last_success_at: None,
            backoff_until: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub window_id: String,
    pub label: String,
    pub short_label: String,
    pub window_kind: WindowKind,
    #[serde(default)]
    pub cycle_duration_seconds: Option<u64>,
    pub used_percent: f64,
    pub remaining_percent: f64,
    pub resets_at: Option<String>,
    pub model_tag: Option<String>,
    pub extra_credits_used_usd: Option<f64>,
    pub extra_credits_limit_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountQuotaSnapshot {
    pub account_id: String,
    pub provider: ProviderType,
    pub fetched_at: String,
    pub windows: Vec<QuotaWindow>,
    pub peak_used_percent: f64,
    pub is_stale: bool,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenBucket {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_write_tokens: u64,
    pub cache_read_tokens: u64,
    pub thinking_tokens: u64,
    pub total_tokens: u64,
}

impl TokenBucket {
    pub fn add_assign(&mut self, other: &TokenBucket) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(other.cache_write_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(other.cache_read_tokens);
        self.thinking_tokens = self.thinking_tokens.saturating_add(other.thinking_tokens);
        self.recompute_total();
    }

    pub fn recompute_total(&mut self) {
        self.total_tokens = self
            .input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_write_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.thinking_tokens);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricingOverride {
    pub input_per_million_usd: Option<f64>,
    pub output_per_million_usd: Option<f64>,
    pub cache_write_per_million_usd: Option<f64>,
    pub cache_read_per_million_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub quota_display_mode: QuotaDisplayMode,
    pub compact_reset_mode: CompactResetMode,
    pub polling_interval_seconds: u64,
    #[serde(default)]
    pub polling_interval_customized: bool,
    pub usd_to_krw_rate: f64,
    pub widget_always_on_top: bool,
    pub widget_expanded: bool,
    pub widget_opacity: f64,
    pub widget_click_through: bool,
    #[serde(default = "default_widget_width")]
    pub widget_compact_width: f64,
    #[serde(default = "default_widget_compact_height")]
    pub widget_compact_height: f64,
    #[serde(default = "default_widget_width")]
    pub widget_expanded_width: f64,
    #[serde(default = "default_widget_expanded_height")]
    pub widget_expanded_height: f64,
    /// Global Pace Marker visibility toggle (UI_DATA_SPEC.md §4.3). Legacy
    /// `state.json` files without this key load as `true`.
    #[serde(default = "default_true")]
    pub show_pace_marker: bool,
    #[serde(default)]
    pub custom_model_pricing: HashMap<String, ModelPricingOverride>,
}

pub const DEFAULT_POLLING_INTERVAL_SECONDS: u64 = 30;
pub const MIN_POLLING_INTERVAL_SECONDS: u64 = 15;
pub const MIN_REMOTE_CLAUDE_POLLING_INTERVAL_SECONDS: u64 = 30;
pub const LEGACY_DEFAULT_POLLING_INTERVAL_SECONDS: u64 = 180;

pub const DEFAULT_WIDGET_OPACITY: f64 = 0.92;
pub const MIN_WIDGET_OPACITY: f64 = 0.25;
pub const MAX_WIDGET_OPACITY: f64 = 1.0;

pub const DEFAULT_WIDGET_WIDTH: f64 = 392.0;
pub const DEFAULT_WIDGET_COMPACT_HEIGHT: f64 = 96.0;
pub const DEFAULT_WIDGET_EXPANDED_HEIGHT: f64 = 356.0;

pub const WIDGET_MIN_WIDTH: f64 = 260.0;
pub const WIDGET_MAX_WIDTH: f64 = 1200.0;
pub const WIDGET_COMPACT_MIN_HEIGHT: f64 = 76.0;
pub const WIDGET_COMPACT_MAX_HEIGHT: f64 = 480.0;
pub const WIDGET_EXPANDED_MIN_HEIGHT: f64 = 160.0;
pub const WIDGET_EXPANDED_MAX_HEIGHT: f64 = 900.0;

fn default_true() -> bool {
    true
}

fn default_widget_width() -> f64 {
    DEFAULT_WIDGET_WIDTH
}

fn default_widget_compact_height() -> f64 {
    DEFAULT_WIDGET_COMPACT_HEIGHT
}

fn default_widget_expanded_height() -> f64 {
    DEFAULT_WIDGET_EXPANDED_HEIGHT
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_krw =
            crate::tokens::pricing::embedded_pricing_catalog().currency_defaults.usd_to_krw;
        Self {
            quota_display_mode: QuotaDisplayMode::Used,
            compact_reset_mode: CompactResetMode::Datetime,
            polling_interval_seconds: DEFAULT_POLLING_INTERVAL_SECONDS,
            polling_interval_customized: false,
            usd_to_krw_rate: default_krw,
            widget_always_on_top: true,
            widget_expanded: false,
            widget_opacity: DEFAULT_WIDGET_OPACITY,
            widget_click_through: false,
            widget_compact_width: DEFAULT_WIDGET_WIDTH,
            widget_compact_height: DEFAULT_WIDGET_COMPACT_HEIGHT,
            widget_expanded_width: DEFAULT_WIDGET_WIDTH,
            widget_expanded_height: DEFAULT_WIDGET_EXPANDED_HEIGHT,
            show_pace_marker: true,
            custom_model_pricing: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedState {
    #[serde(default)]
    pub accounts: Vec<ProviderAccount>,
    #[serde(default)]
    pub snapshots: HashMap<String, AccountQuotaSnapshot>,
    #[serde(default)]
    pub settings: AppSettings,
}
