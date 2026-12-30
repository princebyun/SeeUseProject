import { act, type ReactElement } from "react";
import ReactDOM from "react-dom/client";
import type { UsagePulseState } from "../../hooks/useUsagePulseState";
import {
  DEFAULT_SETTINGS,
  EMPTY_ANTIGRAVITY_DETECTION,
  EMPTY_DETECTED_CLI,
  EMPTY_TOKEN_BUCKET,
} from "../../services/tauriBridge";
import type {
  PeriodCostSummary,
  TokenBucket,
} from "../../types/models";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

export function makePeriod(
  tokens: Partial<TokenBucket>,
  costUsd: number,
  costKrw: number,
): PeriodCostSummary {
  const bucket: TokenBucket = { ...EMPTY_TOKEN_BUCKET, ...tokens };
  if (tokens.totalTokens === undefined) {
    bucket.totalTokens =
      bucket.inputTokens +
      bucket.outputTokens +
      bucket.cacheWriteTokens +
      bucket.cacheReadTokens +
      bucket.thinkingTokens;
  }
  return { tokens: bucket, costUsd, costKrw };
}

export function makePulse(
  overrides: Partial<UsagePulseState> = {},
): UsagePulseState {
  return {
    accounts: [],
    snapshots: {},
    settings: { ...DEFAULT_SETTINGS },
    settingsReady: true,
    accountsReady: true,
    loadError: null,
    actionStatus: null,
    runAction: async (fn) => {
      await fn();
    },
    refreshTokenAnalytics: async () => null,
    tokenAnalytics: null,
    tokenAnalyticsError: null,
    selectedTokenMonth: null,
    selectTokenMonth: () => {},
    pollStatuses: {},
    pricingCatalog: null,
    detectedCli: { ...EMPTY_DETECTED_CLI },
    antigravityDetection: { ...EMPTY_ANTIGRAVITY_DETECTION },
    isRefreshing: false,
    nowMs: Date.parse("2026-12-07T05:48:00Z"),
    reloadAll: async () => {},
    applySettingsFromBackend: (saved) => saved,
    updateSettings: async (patch) => ({ ...DEFAULT_SETTINGS, ...patch }),
    changeSettings: () => {},
    changeSettingsSoon: () => {},
    toggleCompactResetMode: () => {},
    toggleQuotaDisplayMode: () => {},
    triggerRefreshAll: async () => null,
    triggerRefreshAccount: async () => null,
    ...overrides,
  };
}

export interface MountedHarness {
  container: HTMLDivElement;
  rerender: (element: ReactElement) => void;
  unmount: () => void;
}

export function mount(element: ReactElement): MountedHarness {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const root = ReactDOM.createRoot(container);
  act(() => {
    root.render(element);
  });
  return {
    container,
    rerender: (nextElement) => {
      act(() => {
        root.render(nextElement);
      });
    },
    unmount: () => {
      act(() => {
        root.unmount();
      });
      container.remove();
    },
  };
}

export function changeSelect(select: HTMLSelectElement, value: string): void {
  act(() => {
    const setter = Object.getOwnPropertyDescriptor(
      HTMLSelectElement.prototype,
      "value",
    )?.set;
    setter?.call(select, value);
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
}
