// AUTO-GENERATED from Rust IPC types via schemars (`cargo test --offline ipc_typescript_bindings_are_up_to_date`).
// To regenerate after editing Rust IPC models, run:
//   $env:UPDATE_IPC_TYPES='1'; cargo test --offline --manifest-path apps/windows/src-tauri/Cargo.toml ipc_typescript_bindings_are_up_to_date

export type ProviderType = "claude" | "gemini";

export type AuthMethod = "web_session" | "cli_oauth" | "antigravity_local" | "oauth_pkce";

export type AuthStatus = "active" | "rate_limited" | "auth_expired" | "error";

export type WindowKind = "rolling_5h" | "daily_24h" | "weekly_7d" | "monthly_extra" | "unknown";

export type QuotaDisplayMode = "used" | "remaining";

export type CompactResetMode = "datetime" | "countdown";

export interface ProviderAccount {
  accountId: string;
  alias: string;
  authMethod: AuthMethod;
  authStatus: AuthStatus;
  backoffUntil?: string | null;
  createdAt: string;
  emailOrIdentifier?: string | null;
  enabled: boolean;
  lastSuccessAt?: string | null;
  monthlySubscriptionUsd: number;
  organizationId?: string | null;
  planCustomized?: boolean;
  planLabel?: string | null;
  provider: ProviderType;
}

export interface QuotaWindow {
  cycleDurationSeconds?: number | null;
  extraCreditsLimitUsd?: number | null;
  extraCreditsUsedUsd?: number | null;
  label: string;
  modelTag?: string | null;
  remainingPercent: number;
  resetsAt?: string | null;
  shortLabel: string;
  usedPercent: number;
  windowId: string;
  windowKind: WindowKind;
}

export interface AccountQuotaSnapshot {
  accountId: string;
  errorMessage?: string | null;
  fetchedAt: string;
  isStale: boolean;
  peakUsedPercent: number;
  provider: ProviderType;
  windows: QuotaWindow[];
}

export interface TokenBucket {
  cacheReadTokens: number;
  cacheWrite1hTokens?: number;
  cacheWriteTokens: number;
  inputTokens: number;
  outputTokens: number;
  thinkingTokens: number;
  totalTokens: number;
}

export interface ModelPricingOverride {
  cacheReadPerMillionUsd?: number | null;
  cacheWritePerMillionUsd?: number | null;
  inputPerMillionUsd?: number | null;
  outputPerMillionUsd?: number | null;
}

export interface WidgetPosition {
  x: number;
  y: number;
}

export interface AppSettings {
  compactResetMode: CompactResetMode;
  customModelPricing: Record<string, ModelPricingOverride>;
  pollingIntervalCustomized: boolean;
  pollingIntervalSeconds: number;
  quotaDisplayMode: QuotaDisplayMode;
  resetCompletedAlertsEnabled: boolean;
  showPaceMarker: boolean;
  thresholdAlertsEnabled: boolean;
  usdToKrwRate: number;
  widgetAlwaysOnTop: boolean;
  widgetClickThrough: boolean;
  widgetCompactHeight: number;
  widgetCompactWidth: number;
  widgetExpanded: boolean;
  widgetExpandedHeight: number;
  widgetExpandedWidth: number;
  widgetOpacity: number;
  widgetPosition?: WidgetPosition | null;
  widgetVisible: boolean;
}

export interface AppSettingsPatch {
  compactResetMode?: CompactResetMode | null;
  customModelPricing?: Record<string, ModelPricingOverride> | null;
  pollingIntervalCustomized?: boolean | null;
  pollingIntervalSeconds?: number | null;
  quotaDisplayMode?: QuotaDisplayMode | null;
  resetCompletedAlertsEnabled?: boolean | null;
  showPaceMarker?: boolean | null;
  thresholdAlertsEnabled?: boolean | null;
  usdToKrwRate?: number | null;
  widgetOpacity?: number | null;
}

export interface PersistedState {
  accounts: ProviderAccount[];
  revision: number;
  settings: AppSettings;
  snapshots: Record<string, AccountQuotaSnapshot>;
}

export type PollState = "scheduled" | "backoff" | "paused";

export interface AccountPollStatus {
  accountId: string;
  configuredIntervalSeconds: number;
  effectiveIntervalSeconds: number;
  intervalFloorApplied: boolean;
  lastAttemptAt?: string | null;
  manualRefreshCooldownSeconds: number;
  nextPollAt?: string | null;
  pollState: PollState;
}

export type RefreshSkipReason = "rate_limited" | "cooldown" | "in_progress";

export interface SkippedRefresh {
  accountId: string;
  reason: RefreshSkipReason;
  retryAt?: string | null;
}

export interface RefreshReport {
  skipped: SkippedRefresh[];
  state: PersistedState;
}

export interface DetectedCliCredentials {
  claudeCliFound: boolean;
  claudeRateLimitTier?: string | null;
  claudeSubscriptionType?: string | null;
  geminiCliFound: boolean;
}

export interface AntigravityDetection {
  installed: boolean;
  lsVersion?: string | null;
  running: boolean;
}

export interface CurrencyDefaults {
  usdToKrw: number;
}

export interface SubscriptionPreset {
  id: string;
  isPlaceholder?: boolean;
  label: string;
  monthlyUsd: number;
  provider: ProviderType;
}

export interface RateCard {
  cacheReadPerMillionUsd: number;
  cacheWritePerMillionUsd: number;
  inputPerMillionUsd: number;
  outputPerMillionUsd: number;
}

export interface ModelPricingEntry {
  cacheReadPerMillionUsd: number;
  cacheWritePerMillionUsd: number;
  displayName: string;
  id: string;
  inputPerMillionUsd: number;
  matchPrefixes: string[];
  outputPerMillionUsd: number;
  provider: ProviderType;
}

export interface FallbackPricingMap {
  claude: RateCard;
  gemini: RateCard;
}

export interface PricingCatalog {
  currencyDefaults: CurrencyDefaults;
  fallbackPricing: FallbackPricingMap;
  models: ModelPricingEntry[];
  schemaVersion: number;
  subscriptionPresets: SubscriptionPreset[];
  updatedAt: string;
}

export interface PeriodCostSummary {
  costKrw: number;
  costUsd: number;
  tokens: TokenBucket;
}

export interface DailyTokenBar {
  claudeTokens: number;
  costUsd: number;
  dateKey: string;
  geminiTokens: number;
  totalTokens: number;
  weekdayInitial: string;
  weekdayKo: string;
}

export interface ModelTokenCostSummary {
  costKrw: number;
  costUsd: number;
  displayName: string;
  isEstimatedRate: boolean;
  modelId: string;
  provider: ProviderType;
  tokens: TokenBucket;
}

export interface LocalTokenAnalytics {
  availableMonths: string[];
  byModel30d: ModelTokenCostSummary[];
  currentMonth: PeriodCostSummary;
  currentMonthKey: string;
  currentMonthRoiMultiplier?: number | null;
  dailyBars7d: DailyTokenBar[];
  month30d: PeriodCostSummary;
  monthlySubscriptionTotalUsd: number;
  roiMultiplier?: number | null;
  scannedAt: string;
  selectedMonthKey: string;
  today: PeriodCostSummary;
  todayDateKey: string;
  week7d: PeriodCostSummary;
  weekStartDateKey: string;
}

export interface AddClaudeSessionInput {
  accountId?: string | null;
  alias: string;
  emailOrIdentifier?: string | null;
  monthlySubscriptionUsd?: number | null;
  organizationId?: string | null;
  planLabel?: string | null;
  sessionKey: string;
}

export interface UpdateAccountMetadataInput {
  accountId: string;
  alias: string;
  enabled: boolean;
  monthlySubscriptionUsd: number;
  organizationId?: string | null;
  planLabel?: string | null;
}

export interface ClaudeOrganizationOption {
  id: string;
  name?: string | null;
  planLabel?: string | null;
}

export const TAURI_EVENTS = {
  QUOTAS_UPDATED: "usagepulse://quotas-updated",
  ACCOUNTS_UPDATED: "usagepulse://accounts-updated",
  SETTINGS_UPDATED: "usagepulse://settings-updated",
  POLL_STATUS_UPDATED: "usagepulse://poll-status-updated",
} as const;

export type TauriEventName = (typeof TAURI_EVENTS)[keyof typeof TAURI_EVENTS];

export const IPC_LIMITS = {
  MANUAL_REFRESH_COOLDOWN_SECONDS: 5,
  CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECONDS: 60,
  DEFAULT_POLLING_INTERVAL_SECONDS: 30,
  MIN_POLLING_INTERVAL_SECONDS: 30,
  MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS: 60,
  DEFAULT_WIDGET_OPACITY: 0.92,
  MIN_WIDGET_OPACITY: 0.25,
  MAX_WIDGET_OPACITY: 1,
  DEFAULT_WIDGET_WIDTH: 392,
  DEFAULT_WIDGET_COMPACT_HEIGHT: 96,
  DEFAULT_WIDGET_EXPANDED_HEIGHT: 356,
  WIDGET_MIN_WIDTH: 260,
  WIDGET_MAX_WIDTH: 1200,
  WIDGET_COMPACT_MIN_HEIGHT: 76,
  WIDGET_COMPACT_MAX_HEIGHT: 480,
  WIDGET_EXPANDED_MIN_HEIGHT: 160,
  WIDGET_EXPANDED_MAX_HEIGHT: 900,
} as const;

export interface TauriCommandMap {
  get_persisted_state: { args: undefined; result: PersistedState };
  get_poll_status: { args: undefined; result: AccountPollStatus[] };
  get_pricing_catalog: { args: undefined; result: PricingCatalog };
  get_local_token_analytics: { args: { monthKey: string | null }; result: LocalTokenAnalytics };
  list_accounts: { args: undefined; result: ProviderAccount[] };
  detect_local_cli_credentials: { args: undefined; result: DetectedCliCredentials };
  detect_antigravity: { args: undefined; result: AntigravityDetection };
  connect_antigravity_account: { args: { alias: string | null }; result: ProviderAccount };
  import_claude_cli_account: { args: { alias: string }; result: ProviderAccount };
  import_gemini_cli_account: { args: { alias: string }; result: ProviderAccount };
  open_claude_webview_login: { args: { alias: string; planPresetId?: string | null; accountId?: string | null }; result: void };
  refresh_all_quotas: { args: undefined; result: RefreshReport };
  refresh_account_quota: { args: { accountId: string }; result: RefreshReport };
  add_claude_session_account: { args: { input: AddClaudeSessionInput }; result: ProviderAccount };
  update_account_metadata: { args: { input: UpdateAccountMetadataInput }; result: ProviderAccount };
  set_account_enabled: { args: { accountId: string; enabled: boolean }; result: ProviderAccount };
  list_claude_organizations: { args: { accountId: string }; result: ClaudeOrganizationOption[] };
  select_claude_organization: { args: { accountId: string; organization: ClaudeOrganizationOption }; result: ProviderAccount };
  delete_account: { args: { accountId: string }; result: boolean };
  patch_app_settings: { args: { patch: AppSettingsPatch }; result: AppSettings };
  set_widget_click_through: { args: { enabled: boolean }; result: AppSettings };
  set_widget_expanded: { args: { expanded: boolean }; result: AppSettings };
  save_widget_size: { args: { width: number; height: number }; result: AppSettings };
  get_autostart: { args: undefined; result: boolean };
  set_autostart: { args: { enabled: boolean }; result: boolean };
  open_dashboard_window: { args: undefined; result: void };
  open_diagnostic_log: { args: undefined; result: void };
  report_ui_error: { args: { message: string }; result: void };
}
