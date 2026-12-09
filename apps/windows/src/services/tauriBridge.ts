import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import pricingFallback from "../../../../shared/pricing.json";
import {
  DEFAULT_POLLING_INTERVAL_SECONDS,
  DEFAULT_USD_TO_KRW_RATE,
  DEFAULT_WIDGET_COMPACT_HEIGHT,
  DEFAULT_WIDGET_EXPANDED_HEIGHT,
  DEFAULT_WIDGET_OPACITY,
  DEFAULT_WIDGET_WIDTH,
  MIN_POLLING_INTERVAL_SECONDS,
} from "../core/settingsLimits";

export type WidgetResizeDirection =
  | "East"
  | "North"
  | "NorthEast"
  | "NorthWest"
  | "South"
  | "SouthEast"
  | "SouthWest"
  | "West";
import type {
  AccountQuotaSnapshot,
  AppSettings,
  CompactResetMode,
  LocalTokenAnalytics,
  ModelPricingEntry,
  ProviderAccount,
  ProviderType,
  QuotaDisplayMode,
} from "../types/models";

export interface PersistedStatePayload {
  accounts: ProviderAccount[];
  snapshots: Record<string, AccountQuotaSnapshot>;
  settings: AppSettings;
}

export interface DetectedCliCredentials {
  claudeCliFound: boolean;
  claudeSubscriptionType?: string | null;
  claudeRateLimitTier?: string | null;
  geminiCliFound: boolean;
}

export interface AntigravityDetection {
  installed: boolean;
  running: boolean;
  lsVersion?: string | null;
}

export interface PricingCatalogPayload {
  schemaVersion: number;
  updatedAt: string;
  currencyDefaults: { usdToKrw: number };
  subscriptionPresets: Array<{
    id: string;
    provider: ProviderType;
    label: string;
    monthlyUsd: number;
    isPlaceholder?: boolean;
  }>;
  models: ModelPricingEntry[];
}

export interface AddClaudeSessionInput {
  alias: string;
  sessionKey: string;
  emailOrIdentifier?: string | null;
  organizationId?: string | null;
  planLabel?: string | null;
  monthlySubscriptionUsd?: number | null;
}

export interface UpdateAccountMetadataInput {
  accountId: string;
  alias: string;
  planLabel?: string | null;
  monthlySubscriptionUsd: number;
  enabled: boolean;
  organizationId?: string | null;
}

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

export const DEFAULT_SETTINGS: AppSettings = {
  quotaDisplayMode: "used" as QuotaDisplayMode,
  compactResetMode: "datetime" as CompactResetMode,
  pollingIntervalSeconds: DEFAULT_POLLING_INTERVAL_SECONDS,
  pollingIntervalCustomized: false,
  usdToKrwRate: DEFAULT_USD_TO_KRW_RATE,
  widgetAlwaysOnTop: true,
  widgetExpanded: false,
  widgetOpacity: DEFAULT_WIDGET_OPACITY,
  widgetClickThrough: false,
  widgetCompactWidth: DEFAULT_WIDGET_WIDTH,
  widgetCompactHeight: DEFAULT_WIDGET_COMPACT_HEIGHT,
  widgetExpandedWidth: DEFAULT_WIDGET_WIDTH,
  widgetExpandedHeight: DEFAULT_WIDGET_EXPANDED_HEIGHT,
  showPaceMarker: true,
  customModelPricing: {},
};

/**
 * Fills keys missing from settings saved by older versions (e.g. v0.2.0 has no
 * `showPaceMarker`, v0.2.2 has no widget dimension keys) so the UI never reads
 * `undefined` (UI_DATA_SPEC.md §4.3).
 */
export function normalizeSettings(
  settings: Partial<AppSettings> | null | undefined,
): AppSettings {
  return {
    ...DEFAULT_SETTINGS,
    ...settings,
    pollingIntervalSeconds: Math.max(
      MIN_POLLING_INTERVAL_SECONDS,
      settings?.pollingIntervalSeconds ?? DEFAULT_SETTINGS.pollingIntervalSeconds,
    ),
    pollingIntervalCustomized: settings?.pollingIntervalCustomized ?? false,
    widgetCompactWidth:
      settings?.widgetCompactWidth ?? DEFAULT_SETTINGS.widgetCompactWidth,
    widgetCompactHeight:
      settings?.widgetCompactHeight ?? DEFAULT_SETTINGS.widgetCompactHeight,
    widgetExpandedWidth:
      settings?.widgetExpandedWidth ?? DEFAULT_SETTINGS.widgetExpandedWidth,
    widgetExpandedHeight:
      settings?.widgetExpandedHeight ?? DEFAULT_SETTINGS.widgetExpandedHeight,
    showPaceMarker: settings?.showPaceMarker ?? true,
  };
}

const nowMonthKey = new Date().toISOString().slice(0, 7);
const nowDateKey = new Date().toISOString().slice(0, 10);

const EMPTY_TOKEN_ANALYTICS: LocalTokenAnalytics = {
  scannedAt: new Date().toISOString(),
  todayDateKey: nowDateKey,
  weekStartDateKey: nowDateKey,
  currentMonthKey: nowMonthKey,
  selectedMonthKey: nowMonthKey,
  availableMonths: [nowMonthKey],
  today: {
    tokens: {
      inputTokens: 0,
      outputTokens: 0,
      cacheWriteTokens: 0,
      cacheReadTokens: 0,
      thinkingTokens: 0,
      totalTokens: 0,
    },
    costUsd: 0,
    costKrw: 0,
  },
  week7d: {
    tokens: {
      inputTokens: 0,
      outputTokens: 0,
      cacheWriteTokens: 0,
      cacheReadTokens: 0,
      thinkingTokens: 0,
      totalTokens: 0,
    },
    costUsd: 0,
    costKrw: 0,
  },
  month30d: {
    tokens: {
      inputTokens: 0,
      outputTokens: 0,
      cacheWriteTokens: 0,
      cacheReadTokens: 0,
      thinkingTokens: 0,
      totalTokens: 0,
    },
    costUsd: 0,
    costKrw: 0,
  },
  currentMonth: {
    tokens: {
      inputTokens: 0,
      outputTokens: 0,
      cacheWriteTokens: 0,
      cacheReadTokens: 0,
      thinkingTokens: 0,
      totalTokens: 0,
    },
    costUsd: 0,
    costKrw: 0,
  },
  dailyBars7d: [],
  byModel30d: [],
  monthlySubscriptionTotalUsd: 0,
  roiMultiplier: null,
  currentMonthRoiMultiplier: null,
};

export async function fetchPersistedState(): Promise<PersistedStatePayload> {
  if (!isTauriRuntime()) {
    return { accounts: [], snapshots: {}, settings: DEFAULT_SETTINGS };
  }
  return invoke<PersistedStatePayload>("get_persisted_state");
}

export async function fetchPricingCatalog(): Promise<PricingCatalogPayload> {
  if (!isTauriRuntime()) {
    return pricingFallback as unknown as PricingCatalogPayload;
  }
  return invoke<PricingCatalogPayload>("get_pricing_catalog");
}

export async function fetchLocalTokenAnalytics(
  monthKey?: string | null,
): Promise<LocalTokenAnalytics> {
  if (!isTauriRuntime()) {
    return {
      ...EMPTY_TOKEN_ANALYTICS,
      selectedMonthKey: monthKey ?? EMPTY_TOKEN_ANALYTICS.currentMonthKey,
    };
  }
  return invoke<LocalTokenAnalytics>("get_local_token_analytics", {
    monthKey: monthKey ?? null,
  });
}

export async function detectCliCredentials(): Promise<DetectedCliCredentials> {
  if (!isTauriRuntime()) {
    return {
      claudeCliFound: false,
      geminiCliFound: false,
    };
  }
  return invoke<DetectedCliCredentials>("detect_local_cli_credentials");
}

export async function detectAntigravity(): Promise<AntigravityDetection> {
  if (!isTauriRuntime()) {
    return {
      installed: false,
      running: false,
      lsVersion: null,
    };
  }
  return invoke<AntigravityDetection>("detect_antigravity");
}

export async function connectAntigravityAccount(
  alias?: string,
): Promise<ProviderAccount> {
  return invoke<ProviderAccount>("connect_antigravity_account", {
    alias: alias || null,
  });
}

export async function importClaudeCliAccount(
  alias: string,
): Promise<ProviderAccount> {
  return invoke<ProviderAccount>("import_claude_cli_account", { alias });
}

export async function importGeminiCliAccount(
  alias: string,
): Promise<ProviderAccount> {
  return invoke<ProviderAccount>("import_gemini_cli_account", { alias });
}

export async function openClaudeWebviewLogin(alias: string): Promise<void> {
  return invoke<void>("open_claude_webview_login", { alias });
}

export async function addClaudeSessionAccount(
  input: AddClaudeSessionInput,
): Promise<ProviderAccount> {
  return invoke<ProviderAccount>("add_claude_session_account", { input });
}

export async function updateAccountMetadata(
  input: UpdateAccountMetadataInput,
): Promise<ProviderAccount> {
  return invoke<ProviderAccount>("update_account_metadata", { input });
}

export async function deleteAccount(accountId: string): Promise<boolean> {
  return invoke<boolean>("delete_account", { accountId });
}

export async function refreshAllQuotas(): Promise<PersistedStatePayload> {
  if (!isTauriRuntime()) {
    return { accounts: [], snapshots: {}, settings: DEFAULT_SETTINGS };
  }
  return invoke<PersistedStatePayload>("refresh_all_quotas");
}

export async function refreshAccountQuota(
  accountId: string,
): Promise<AccountQuotaSnapshot | null> {
  if (!isTauriRuntime()) return null;
  return invoke<AccountQuotaSnapshot | null>("refresh_account_quota", {
    accountId,
  });
}

export async function saveAppSettings(
  settings: AppSettings,
): Promise<AppSettings> {
  if (!isTauriRuntime()) return settings;
  return invoke<AppSettings>("save_app_settings", { settings });
}

export async function setWidgetClickThrough(
  enabled: boolean,
): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_SETTINGS, widgetClickThrough: enabled };
  }
  return invoke<AppSettings>("set_widget_click_through", {
    enabled,
  });
}

export async function setWidgetExpanded(
  expanded: boolean,
): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_SETTINGS, widgetExpanded: expanded };
  }
  return invoke<AppSettings>("set_widget_expanded", { expanded });
}

export async function saveWidgetSize(
  width: number,
  height: number,
): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    return {
      ...DEFAULT_SETTINGS,
      widgetCompactWidth: width,
      widgetCompactHeight: height,
    };
  }
  return invoke<AppSettings>("save_widget_size", { width, height });
}

export async function startWidgetResizeDragging(
  direction: WidgetResizeDirection,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await getCurrentWindow().startResizeDragging(direction);
}

export async function openDashboardWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("open_dashboard_window");
}

export async function subscribeTauriEvent<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<T>(eventName, (event) => handler(event.payload));
}
