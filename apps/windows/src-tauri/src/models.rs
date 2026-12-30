use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const APP_IDENTIFIER: &str = "com.usagepulse.desktop";
pub const WINDOW_DASHBOARD: &str = "dashboard";
pub const WINDOW_WIDGET: &str = "widget";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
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

    pub fn display_title(&self) -> &'static str {
        match self {
            ProviderType::Claude => "Claude",
            ProviderType::Gemini => "Gemini",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    WebSession,
    CliOauth,
    AntigravityLocal,
    OauthPkce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuthStatus {
    Active,
    RateLimited,
    AuthExpired,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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

impl WindowKind {
    pub fn default_cycle_seconds(self) -> Option<u64> {
        match self {
            WindowKind::Rolling5h => Some(18_000),
            WindowKind::Daily24h => Some(86_400),
            WindowKind::Weekly7d => Some(604_800),
            WindowKind::MonthlyExtra => Some(2_592_000),
            WindowKind::Unknown => None,
        }
    }

    /// Per `UI_DATA_SPEC.md` §1.4, `peakUsedPercent` is the maximum across primary/model windows
    /// (`rolling_5h`, `daily_24h`, `weekly_7d`, `unknown`), explicitly excluding `monthly_extra`.
    pub fn counts_toward_peak(self) -> bool {
        !matches!(self, WindowKind::MonthlyExtra)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuotaDisplayMode {
    Used,
    Remaining,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CompactResetMode {
    Datetime,
    Countdown,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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

impl QuotaWindow {
    fn clamp_pct_local(val: f64) -> f64 {
        if !val.is_finite() {
            0.0
        } else {
            val.clamp(0.0, 100.0)
        }
    }

    pub fn from_used_percent(
        window_id: impl Into<String>,
        label: impl Into<String>,
        short_label: impl Into<String>,
        window_kind: WindowKind,
        used_percent: f64,
        resets_at: Option<String>,
        model_tag: Option<String>,
    ) -> Self {
        let used = Self::clamp_pct_local(used_percent);
        Self {
            window_id: window_id.into(),
            label: label.into(),
            short_label: short_label.into(),
            window_kind,
            cycle_duration_seconds: window_kind.default_cycle_seconds(),
            used_percent: used,
            remaining_percent: Self::clamp_pct_local(100.0 - used),
            resets_at,
            model_tag,
            extra_credits_used_usd: None,
            extra_credits_limit_usd: None,
        }
    }

    pub fn from_remaining_fraction(
        window_id: impl Into<String>,
        label: impl Into<String>,
        short_label: impl Into<String>,
        window_kind: WindowKind,
        remaining_fraction: f64,
        resets_at: Option<String>,
        model_tag: Option<String>,
    ) -> Self {
        let rem = if remaining_fraction.is_finite() {
            remaining_fraction.clamp(0.0, 1.0)
        } else {
            1.0
        };
        Self {
            window_id: window_id.into(),
            label: label.into(),
            short_label: short_label.into(),
            window_kind,
            cycle_duration_seconds: window_kind.default_cycle_seconds(),
            used_percent: Self::clamp_pct_local((1.0 - rem) * 100.0),
            remaining_percent: Self::clamp_pct_local(rem * 100.0),
            resets_at,
            model_tag,
            extra_credits_used_usd: None,
            extra_credits_limit_usd: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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

impl AccountQuotaSnapshot {
    pub fn compute_peak_used(windows: &[QuotaWindow]) -> f64 {
        windows
            .iter()
            .filter(|w| w.window_kind.counts_toward_peak())
            .map(|w| w.used_percent)
            .fold(0.0_f64, f64::max)
    }

    pub fn fresh(
        account_id: impl Into<String>,
        provider: ProviderType,
        fetched_at: impl Into<String>,
        windows: Vec<QuotaWindow>,
    ) -> Self {
        let peak_used_percent = Self::compute_peak_used(&windows);
        Self {
            account_id: account_id.into(),
            provider,
            fetched_at: fetched_at.into(),
            windows,
            peak_used_percent,
            is_stale: false,
            error_message: None,
        }
    }

    /// Creates an empty stale snapshot for an account that has never completed a successful fetch.
    /// Leaves `fetched_at` empty per `UI_DATA_SPEC.md` §7.1 so the UI never displays a false
    /// refresh timestamp before a real fetch succeeds (RS-2).
    pub fn stale_empty(
        account_id: impl Into<String>,
        provider: ProviderType,
        error_message: String,
    ) -> Self {
        Self {
            account_id: account_id.into(),
            provider,
            fetched_at: String::new(),
            windows: Vec::new(),
            peak_used_percent: 0.0,
            is_stale: true,
            error_message: Some(error_message),
        }
    }

    /// `true` only when `fetched_at` records a real successful fetch (excludes never-succeeded
    /// `stale_empty` snapshots, including legacy ones persisted before T17.6).
    pub fn has_successful_fetch(&self) -> bool {
        let is_placeholder = self.is_stale && self.windows.is_empty();
        !self.fetched_at.is_empty() && !is_placeholder
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TokenBucket {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_write_tokens: u64,
    #[serde(default)]
    pub cache_write_1h_tokens: u64,
    pub cache_read_tokens: u64,
    pub thinking_tokens: u64,
    pub total_tokens: u64,
}

impl TokenBucket {
    pub fn new(
        input_tokens: u64,
        output_tokens: u64,
        cache_write_tokens: u64,
        cache_read_tokens: u64,
        thinking_tokens: u64,
    ) -> Self {
        Self::new_with_1h_cache(
            input_tokens,
            output_tokens,
            cache_write_tokens,
            0,
            cache_read_tokens,
            thinking_tokens,
        )
    }

    pub fn new_with_1h_cache(
        input_tokens: u64,
        output_tokens: u64,
        cache_write_tokens: u64,
        cache_write_1h_tokens: u64,
        cache_read_tokens: u64,
        thinking_tokens: u64,
    ) -> Self {
        let mut bucket = Self {
            input_tokens,
            output_tokens,
            cache_write_tokens,
            cache_write_1h_tokens,
            cache_read_tokens,
            thinking_tokens,
            total_tokens: 0,
        };
        bucket.recompute_total();
        bucket
    }

    pub fn add_assign(&mut self, other: &TokenBucket) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(other.cache_write_tokens);
        self.cache_write_1h_tokens = self
            .cache_write_1h_tokens
            .saturating_add(other.cache_write_1h_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(other.cache_read_tokens);
        self.thinking_tokens = self.thinking_tokens.saturating_add(other.thinking_tokens);
        self.recompute_total();
    }

    /// Merges another record of the same message, keeping the larger value of each field.
    ///
    /// The 5-minute and 1-hour cache writes are one quantity split in two: a record without the
    /// split reports everything as 5-minute. They are therefore taken together from the record with
    /// the larger sum, and from the one that knows the 1-hour part when the sums are equal.
    pub fn max_assign(&mut self, other: &TokenBucket) {
        self.input_tokens = self.input_tokens.max(other.input_tokens);
        self.output_tokens = self.output_tokens.max(other.output_tokens);
        let cache_write_rank = |b: &TokenBucket| {
            (
                b.cache_write_tokens.saturating_add(b.cache_write_1h_tokens),
                b.cache_write_1h_tokens,
            )
        };
        if cache_write_rank(other) > cache_write_rank(self) {
            self.cache_write_tokens = other.cache_write_tokens;
            self.cache_write_1h_tokens = other.cache_write_1h_tokens;
        }
        self.cache_read_tokens = self.cache_read_tokens.max(other.cache_read_tokens);
        self.thinking_tokens = self.thinking_tokens.max(other.thinking_tokens);
        self.recompute_total();
    }

    pub fn recompute_total(&mut self) {
        self.total_tokens = self
            .input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_write_tokens)
            .saturating_add(self.cache_write_1h_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.thinking_tokens);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricingOverride {
    pub input_per_million_usd: Option<f64>,
    pub output_per_million_usd: Option<f64>,
    pub cache_write_per_million_usd: Option<f64>,
    pub cache_read_per_million_usd: Option<f64>,
}

/// Top left corner in physical pixels of the virtual desktop (negative left of or above the main
/// monitor).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WidgetPosition {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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
    /// Hidden with the tray menu or by closing the widget; restored at the next start.
    #[serde(default = "default_true")]
    pub widget_visible: bool,
    /// Last place of the widget; `None` until it was moved.
    #[serde(default)]
    pub widget_position: Option<WidgetPosition>,
    /// Global Pace Marker visibility toggle (UI_DATA_SPEC.md §4.3). Legacy
    /// `state.json` files without this key load as `true`.
    #[serde(default = "default_true")]
    pub show_pace_marker: bool,
    /// Desktop 70% Warning / 85% Critical threshold alerts toggle (`UI_DATA_SPEC.md` §8, T19.2).
    #[serde(default = "default_true")]
    pub threshold_alerts_enabled: bool,
    /// Desktop quota reset-completed alerts toggle (`UI_DATA_SPEC.md` §8, T19.2).
    #[serde(default = "default_true")]
    pub reset_completed_alerts_enabled: bool,
    #[serde(default)]
    pub custom_model_pricing: HashMap<String, ModelPricingOverride>,
}

/// Settings the UI may change, one field per edit (absent or `null` = keep the saved value).
/// The UI never sends a whole `AppSettings`: a window that has not finished loading would overwrite
/// every other saved setting with its defaults. Widget size, expansion and position lock have their
/// own commands.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettingsPatch {
    pub quota_display_mode: Option<QuotaDisplayMode>,
    pub compact_reset_mode: Option<CompactResetMode>,
    pub polling_interval_seconds: Option<u64>,
    pub polling_interval_customized: Option<bool>,
    pub usd_to_krw_rate: Option<f64>,
    pub widget_opacity: Option<f64>,
    pub show_pace_marker: Option<bool>,
    pub threshold_alerts_enabled: Option<bool>,
    pub reset_completed_alerts_enabled: Option<bool>,
    pub custom_model_pricing: Option<HashMap<String, ModelPricingOverride>>,
}

impl AppSettingsPatch {
    pub fn apply_to(self, settings: &mut AppSettings) {
        fn set<T>(target: &mut T, value: Option<T>) {
            if let Some(value) = value {
                *target = value;
            }
        }
        set(&mut settings.quota_display_mode, self.quota_display_mode);
        set(&mut settings.compact_reset_mode, self.compact_reset_mode);
        set(&mut settings.polling_interval_seconds, self.polling_interval_seconds);
        set(&mut settings.polling_interval_customized, self.polling_interval_customized);
        set(&mut settings.usd_to_krw_rate, self.usd_to_krw_rate);
        set(&mut settings.widget_opacity, self.widget_opacity);
        set(&mut settings.show_pace_marker, self.show_pace_marker);
        set(&mut settings.threshold_alerts_enabled, self.threshold_alerts_enabled);
        set(&mut settings.reset_completed_alerts_enabled, self.reset_completed_alerts_enabled);
        set(&mut settings.custom_model_pricing, self.custom_model_pricing);
    }
}

pub const DEFAULT_POLLING_INTERVAL_SECONDS: u64 = 30;
/// Lowest selectable interval (T14.1 removed the `15초` option); saved lower values normalize up.
pub const MIN_POLLING_INTERVAL_SECONDS: u64 = 30;
/// Claude Code (`cli_oauth`) polls `api.anthropic.com/api/oauth/usage`, which rate-limits
/// aggressively (Claude Code itself calls it too): poll it at most every minute
/// (T14.2 set 5 minutes; lowered to 1 minute by user decision in T15.1).
pub const MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS: u64 = 60;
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
            widget_visible: true,
            widget_position: None,
            show_pace_marker: true,
            threshold_alerts_enabled: true,
            reset_completed_alerts_enabled: true,
            custom_model_pricing: HashMap::new(),
        }
    }
}

/// Runtime auto-poll state of one account (T13.1, `UI_DATA_SPEC.md` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PollState {
    // Plain comments (not `///`) keep schemars emitting a simple string enum.
    // Next automatic poll runs at `nextPollAt` (normal interval).
    Scheduled,
    // Waiting for `backoffUntil` (429 `Retry-After` / 5xx backoff) before the next poll.
    Backoff,
    // Automatic polling is stopped (account disabled or `auth_expired`).
    Paused,
}

/// Runtime-only (never persisted) per-account polling schedule, so the UI can show
/// when an account was last checked and when the next automatic check happens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountPollStatus {
    pub account_id: String,
    /// Interval chosen in the Dashboard `갱신` selector (`AppSettings.pollingIntervalSeconds`).
    pub configured_interval_seconds: u64,
    /// Interval actually applied to this account after the global and per-source floors.
    pub effective_interval_seconds: u64,
    /// `true` when a per-source floor raised the configured interval.
    pub interval_floor_applied: bool,
    /// Last poll attempt this session (success or failure); `None` before the first poll.
    pub last_attempt_at: Option<String>,
    /// Earliest time of the next automatic poll; `None` when `pollState == "paused"`.
    pub next_poll_at: Option<String>,
    pub poll_state: PollState,
    /// Minimum seconds between manual refreshes of this account (longer for Claude Code).
    pub manual_refresh_cooldown_seconds: u64,
}

/// Why a refresh did not ask the provider (`UI_DATA_SPEC.md` §7.2.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RefreshSkipReason {
    // The provider asked to wait (`429`).
    RateLimited,
    // The account was refreshed by hand a moment ago.
    Cooldown,
    // Another refresh of the account is running.
    InProgress,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkippedRefresh {
    pub account_id: String,
    pub reason: RefreshSkipReason,
    /// When a refresh is possible again; `None` when the running one is about to end.
    pub retry_at: Option<String>,
}

/// Result of a refresh the user asked for.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefreshReport {
    pub state: PersistedState,
    pub skipped: Vec<SkippedRefresh>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersistedState {
    /// Grows with every change while the app runs. A receiver ignores a state that is older than
    /// the one it already has.
    pub revision: u64,
    #[serde(default)]
    pub accounts: Vec<ProviderAccount>,
    #[serde(default)]
    pub snapshots: HashMap<String, AccountQuotaSnapshot>,
    #[serde(default)]
    pub settings: AppSettings,
}
