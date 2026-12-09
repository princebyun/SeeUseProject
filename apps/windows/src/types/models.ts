export type ProviderType = "claude" | "gemini";

export type AuthMethod =
  | "web_session"
  | "cli_oauth"
  | "antigravity_local"
  | "oauth_pkce";

export type AuthStatus = "active" | "rate_limited" | "auth_expired" | "error";

export type WindowKind =
  | "rolling_5h"
  | "daily_24h"
  | "weekly_7d"
  | "monthly_extra"
  | "unknown";

export type QuotaDisplayMode = "used" | "remaining";

export type CompactResetMode = "datetime" | "countdown";

export type ThresholdLevel = "normal" | "warning" | "critical";

export type PaceVerdict = "under_pace" | "on_pace" | "over_pace";

export interface ProviderAccount {
  accountId: string;
  provider: ProviderType;
  alias: string;
  emailOrIdentifier?: string | null;
  organizationId?: string | null;
  authMethod: AuthMethod;
  planLabel?: string | null;
  monthlySubscriptionUsd: number;
  planCustomized?: boolean;
  enabled: boolean;
  authStatus: AuthStatus;
  createdAt: string;
  lastSuccessAt?: string | null;
  backoffUntil?: string | null;
}

export interface QuotaWindow {
  windowId: string;
  label: string;
  shortLabel: string;
  windowKind: WindowKind;
  cycleDurationSeconds?: number | null;
  usedPercent: number;
  remainingPercent: number;
  resetsAt?: string | null;
  modelTag?: string | null;
  extraCreditsUsedUsd?: number | null;
  extraCreditsLimitUsd?: number | null;
}

export interface AccountQuotaSnapshot {
  accountId: string;
  provider: ProviderType;
  fetchedAt: string;
  windows: QuotaWindow[];
  peakUsedPercent: number;
  isStale: boolean;
  errorMessage?: string | null;
}

export interface TokenBucket {
  inputTokens: number;
  outputTokens: number;
  cacheWriteTokens: number;
  cacheReadTokens: number;
  thinkingTokens: number;
  totalTokens: number;
}

export interface ModelTokenCostSummary {
  modelId: string;
  displayName: string;
  provider: ProviderType;
  tokens: TokenBucket;
  costUsd: number;
  costKrw: number;
}

export interface DailyTokenBar {
  dateKey: string; // YYYY-MM-DD in local time
  weekdayInitial: string; // W, T, F, S, S, M, T
  weekdayKo: string; // 월, 화, 수, 목, 금, 토, 일
  claudeTokens: number;
  geminiTokens: number;
  totalTokens: number;
  costUsd: number;
}

export interface PeriodCostSummary {
  tokens: TokenBucket;
  costUsd: number;
  costKrw: number;
}

export interface LocalTokenAnalytics {
  scannedAt: string;
  todayDateKey?: string;
  weekStartDateKey?: string;
  currentMonthKey?: string;
  selectedMonthKey?: string;
  availableMonths?: string[];
  today: PeriodCostSummary;
  week7d: PeriodCostSummary;
  month30d: PeriodCostSummary;
  currentMonth?: PeriodCostSummary;
  dailyBars7d: DailyTokenBar[];
  byModel30d: ModelTokenCostSummary[];
  monthlySubscriptionTotalUsd: number;
  roiMultiplier?: number | null;
  currentMonthRoiMultiplier?: number | null;
}

export interface ModelPricingEntry {
  id: string;
  provider: ProviderType;
  displayName: string;
  matchPrefixes: string[];
  inputPerMillionUsd: number;
  outputPerMillionUsd: number;
  cacheWritePerMillionUsd: number;
  cacheReadPerMillionUsd: number;
}

export interface AppSettings {
  quotaDisplayMode: QuotaDisplayMode;
  compactResetMode: CompactResetMode;
  pollingIntervalSeconds: number;
  pollingIntervalCustomized?: boolean;
  usdToKrwRate: number;
  widgetAlwaysOnTop: boolean;
  widgetExpanded: boolean;
  widgetOpacity: number;
  widgetClickThrough: boolean;
  widgetCompactWidth: number;
  widgetCompactHeight: number;
  widgetExpandedWidth: number;
  widgetExpandedHeight: number;
  /** Global Pace Marker visibility toggle (UI_DATA_SPEC.md §4.3). Defaults to `true`. */
  showPaceMarker: boolean;
  customModelPricing: Record<string, Partial<ModelPricingEntry>>;
}
