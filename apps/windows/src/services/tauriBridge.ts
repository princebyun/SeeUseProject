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
import type {
  AccountPollStatus,
  AddClaudeSessionInput,
  AntigravityDetection,
  AppSettings,
  ClaudeOrganizationOption,
  SettingsPatch,
  CompactResetMode,
  DetectedCliCredentials,
  LocalTokenAnalytics,
  PeriodCostSummary,
  PersistedState,
  PricingCatalog,
  ProviderAccount,
  QuotaDisplayMode,
  RefreshReport,
  TauriCommandMap,
  TauriEventName,
  TokenBucket,
  UpdateAccountMetadataInput,
} from "../types/models";

export type WidgetResizeDirection =
  | "East"
  | "North"
  | "NorthEast"
  | "NorthWest"
  | "South"
  | "SouthEast"
  | "SouthWest"
  | "West";

export type PersistedStatePayload = PersistedState;
export type PricingCatalogPayload = PricingCatalog;
export type {
  AddClaudeSessionInput,
  AntigravityDetection,
  DetectedCliCredentials,
  UpdateAccountMetadataInput,
};

function invokeTyped<K extends keyof TauriCommandMap>(
  command: K,
  ...args: TauriCommandMap[K]["args"] extends undefined
    ? []
    : [TauriCommandMap[K]["args"]]
): Promise<TauriCommandMap[K]["result"]> {
  return args.length === 0
    ? invoke<TauriCommandMap[K]["result"]>(command)
    : invoke<TauriCommandMap[K]["result"]>(
        command,
        args[0] as Record<string, unknown>,
      );
}

function invokeOr<K extends keyof TauriCommandMap>(
  command: K,
  fallback: () => TauriCommandMap[K]["result"],
  ...args: TauriCommandMap[K]["args"] extends undefined
    ? []
    : [TauriCommandMap[K]["args"]]
): Promise<TauriCommandMap[K]["result"]> {
  if (!isTauriRuntime()) {
    return Promise.resolve(fallback());
  }
  return invokeTyped(command, ...args);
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
  widgetVisible: true,
  showPaceMarker: true,
  thresholdAlertsEnabled: true,
  resetCompletedAlertsEnabled: true,
  customModelPricing: {},
};

export const EMPTY_PERSISTED_STATE: PersistedStatePayload = {
  revision: 0,
  accounts: [],
  snapshots: {},
  settings: DEFAULT_SETTINGS,
};

export const EMPTY_DETECTED_CLI: DetectedCliCredentials = {
  claudeCliFound: false,
  geminiCliFound: false,
};

export const EMPTY_ANTIGRAVITY_DETECTION: AntigravityDetection = {
  installed: false,
  running: false,
  lsVersion: null,
};

export const EMPTY_TOKEN_BUCKET: TokenBucket = {
  inputTokens: 0,
  outputTokens: 0,
  cacheWriteTokens: 0,
  cacheReadTokens: 0,
  thinkingTokens: 0,
  totalTokens: 0,
};

export function emptyPeriod(): PeriodCostSummary {
  return {
    tokens: { ...EMPTY_TOKEN_BUCKET },
    costUsd: 0,
    costKrw: 0,
  };
}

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
    thresholdAlertsEnabled: settings?.thresholdAlertsEnabled ?? true,
    resetCompletedAlertsEnabled: settings?.resetCompletedAlertsEnabled ?? true,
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
  today: emptyPeriod(),
  week7d: emptyPeriod(),
  month30d: emptyPeriod(),
  currentMonth: emptyPeriod(),
  dailyBars7d: [],
  byModel30d: [],
  monthlySubscriptionTotalUsd: 0,
  roiMultiplier: null,
  currentMonthRoiMultiplier: null,
};

export function fetchPersistedState(): Promise<PersistedStatePayload> {
  return invokeOr("get_persisted_state", () => EMPTY_PERSISTED_STATE);
}

export function fetchPollStatus(): Promise<AccountPollStatus[]> {
  return invokeOr("get_poll_status", () => []);
}

export function fetchPricingCatalog(): Promise<PricingCatalogPayload> {
  return invokeOr(
    "get_pricing_catalog",
    () => pricingFallback as PricingCatalog,
  );
}

export function fetchLocalTokenAnalytics(
  monthKey?: string | null,
): Promise<LocalTokenAnalytics> {
  return invokeOr(
    "get_local_token_analytics",
    () => ({
      ...EMPTY_TOKEN_ANALYTICS,
      selectedMonthKey: monthKey ?? EMPTY_TOKEN_ANALYTICS.currentMonthKey,
    }),
    { monthKey: monthKey ?? null },
  );
}

export function detectCliCredentials(): Promise<DetectedCliCredentials> {
  return invokeOr("detect_local_cli_credentials", () => EMPTY_DETECTED_CLI);
}

export function detectAntigravity(): Promise<AntigravityDetection> {
  return invokeOr("detect_antigravity", () => EMPTY_ANTIGRAVITY_DETECTION);
}

// Unguarded mutating commands: intentionally reject outside the Tauri runtime.
export function connectAntigravityAccount(
  alias?: string,
): Promise<ProviderAccount> {
  return invokeTyped("connect_antigravity_account", {
    alias: alias || null,
  });
}

export function importClaudeCliAccount(
  alias: string,
): Promise<ProviderAccount> {
  return invokeTyped("import_claude_cli_account", { alias });
}

export function importGeminiCliAccount(
  alias: string,
): Promise<ProviderAccount> {
  return invokeTyped("import_gemini_cli_account", { alias });
}

/** With `accountId` the login renews the session of that account instead of adding one. */
export function openClaudeWebviewLogin(
  alias: string,
  planPresetId?: string | null,
  accountId?: string | null,
): Promise<void> {
  return invokeTyped("open_claude_webview_login", {
    alias,
    planPresetId: planPresetId ?? null,
    accountId: accountId ?? null,
  });
}

export function addClaudeSessionAccount(
  input: AddClaudeSessionInput,
): Promise<ProviderAccount> {
  return invokeTyped("add_claude_session_account", { input });
}

export function updateAccountMetadata(
  input: UpdateAccountMetadataInput,
): Promise<ProviderAccount> {
  return invokeTyped("update_account_metadata", { input });
}

export function setAccountEnabled(
  accountId: string,
  enabled: boolean,
): Promise<ProviderAccount> {
  return invokeTyped("set_account_enabled", { accountId, enabled });
}

export function listClaudeOrganizations(
  accountId: string,
): Promise<ClaudeOrganizationOption[]> {
  return invokeTyped("list_claude_organizations", { accountId });
}

export function selectClaudeOrganization(
  accountId: string,
  organization: ClaudeOrganizationOption,
): Promise<ProviderAccount> {
  return invokeTyped("select_claude_organization", { accountId, organization });
}

export function deleteAccount(accountId: string): Promise<boolean> {
  return invokeTyped("delete_account", { accountId });
}

const EMPTY_REFRESH_REPORT: RefreshReport = {
  state: EMPTY_PERSISTED_STATE,
  skipped: [],
};

export function refreshAllQuotas(): Promise<RefreshReport> {
  return invokeOr("refresh_all_quotas", () => EMPTY_REFRESH_REPORT);
}

export function refreshAccountQuota(
  accountId: string,
): Promise<RefreshReport> {
  return invokeOr("refresh_account_quota", () => EMPTY_REFRESH_REPORT, {
    accountId,
  });
}

/** Saves only the changed fields; Rust merges them into the settings on disk. */
export function patchAppSettings(
  patch: SettingsPatch,
): Promise<AppSettings> {
  return invokeOr(
    "patch_app_settings",
    () => ({ ...DEFAULT_SETTINGS, ...patch }),
    { patch },
  );
}

export function setWidgetClickThrough(enabled: boolean): Promise<AppSettings> {
  return invokeOr(
    "set_widget_click_through",
    () => ({ ...DEFAULT_SETTINGS, widgetClickThrough: enabled }),
    { enabled },
  );
}

export function setWidgetExpanded(expanded: boolean): Promise<AppSettings> {
  return invokeOr(
    "set_widget_expanded",
    () => ({ ...DEFAULT_SETTINGS, widgetExpanded: expanded }),
    { expanded },
  );
}

export function saveWidgetSize(
  width: number,
  height: number,
): Promise<AppSettings> {
  return invokeOr(
    "save_widget_size",
    () => ({
      ...DEFAULT_SETTINGS,
      widgetCompactWidth: width,
      widgetCompactHeight: height,
    }),
    { width, height },
  );
}

/** Whether the app starts with Windows. */
export function getAutostart(): Promise<boolean> {
  return invokeOr("get_autostart", () => false);
}

export function setAutostart(enabled: boolean): Promise<boolean> {
  return invokeOr("set_autostart", () => enabled, { enabled });
}

/** Opens the diagnostic log, which stays on this computer. */
export function openDiagnosticLog(): Promise<void> {
  return invokeOr("open_diagnostic_log", () => undefined);
}

/** Adds an error of this window to the diagnostic log; never fails itself. */
export function reportUiError(message: string): void {
  void invokeOr("report_ui_error", () => undefined, { message }).catch(() => {});
}

export async function startWidgetResizeDragging(
  direction: WidgetResizeDirection,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await getCurrentWindow().startResizeDragging(direction);
}

export async function openDashboardWindow(): Promise<void> {
  await invokeOr("open_dashboard_window", () => undefined);
}

export async function subscribeTauriEvent<T>(
  eventName: TauriEventName,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<T>(eventName, (event) => handler(event.payload));
}
