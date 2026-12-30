import type { AppSettingsPatch } from "./ipc.generated";

// Re-export Rust-generated IPC domain models (single source of truth in `ipc.generated.ts`).
export type {
  AccountPollStatus,
  AccountQuotaSnapshot,
  AddClaudeSessionInput,
  AntigravityDetection,
  AppSettings,
  AuthMethod,
  AuthStatus,
  ClaudeOrganizationOption,
  CompactResetMode,
  CurrencyDefaults,
  DailyTokenBar,
  DetectedCliCredentials,
  FallbackPricingMap,
  LocalTokenAnalytics,
  ModelPricingEntry,
  ModelPricingOverride,
  ModelTokenCostSummary,
  PeriodCostSummary,
  PersistedState,
  PollState,
  PricingCatalog,
  ProviderAccount,
  ProviderType,
  QuotaDisplayMode,
  QuotaWindow,
  RateCard,
  RefreshReport,
  RefreshSkipReason,
  SkippedRefresh,
  SubscriptionPreset,
  TauriCommandMap,
  TauriEventName,
  TokenBucket,
  UpdateAccountMetadataInput,
  WindowKind,
} from "./ipc.generated";
export { TAURI_EVENTS } from "./ipc.generated";

// Frontend-only UI classification types (defined in shared/UI_DATA_SPEC.md).
export type ThresholdLevel = "normal" | "warning" | "critical";
export type PaceVerdict = "under_pace" | "on_pace" | "over_pace";

/** One or more setting changes. The generated type also allows `null` ("keep"); the UI never sends it. */
export type SettingsPatch = {
  [K in keyof AppSettingsPatch]?: Exclude<AppSettingsPatch[K], null>;
};
