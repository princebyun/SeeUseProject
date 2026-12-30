import { useCallback, useEffect, useRef, useState } from "react";
import { toErrorMessage } from "../core/errors";
import { formatSkippedRefreshes, indexPollStatuses } from "../core/refreshStatus";
import { MIN_POLLING_INTERVAL_SECONDS } from "../core/settingsLimits";
import {
  DEFAULT_SETTINGS,
  detectAntigravity,
  detectCliCredentials,
  EMPTY_ANTIGRAVITY_DETECTION,
  EMPTY_DETECTED_CLI,
  fetchLocalTokenAnalytics,
  fetchPersistedState,
  fetchPollStatus,
  fetchPricingCatalog,
  normalizeSettings,
  patchAppSettings,
  refreshAccountQuota,
  refreshAllQuotas,
  subscribeTauriEvent,
  type AntigravityDetection,
  type DetectedCliCredentials,
  type PersistedStatePayload,
  type PricingCatalogPayload,
} from "../services/tauriBridge";
import { InfoResult, useAsyncAction } from "./useAsyncAction";
import {
  TAURI_EVENTS,
  type AccountPollStatus,
  type AccountQuotaSnapshot,
  type AppSettings,
  type SettingsPatch,
  type LocalTokenAnalytics,
  type ProviderAccount,
  type RefreshReport,
  type TauriEventName,
} from "../types/models";

/**
 * Subscribes to a Tauri event with StrictMode-safe disposal: if the effect
 * unmounts before the async `listen()` promise resolves, the returned
 * unlisten handle is immediately invoked so no listener leaks.
 */
export function useTauriEvent<T>(
  eventName: TauriEventName,
  handler: (payload: T) => void,
  subscribe: typeof subscribeTauriEvent = subscribeTauriEvent,
): void {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    void subscribe<T>(eventName, (payload) => {
      if (!disposed) {
        handlerRef.current(payload);
      }
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [eventName, subscribe]);
}

const SLIDER_SAVE_DELAY_MS = 300;

export function useUsagePulseState() {
  const [accounts, setAccounts] = useState<ProviderAccount[]>([]);
  const [snapshots, setSnapshots] = useState<
    Record<string, AccountQuotaSnapshot>
  >({});
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const settingsRef = useRef<AppSettings>(DEFAULT_SETTINGS);
  settingsRef.current = settings;
  const savedSettingsRef = useRef<AppSettings>(DEFAULT_SETTINGS);
  /** Slider values that are shown but not sent yet; they win over settings from the backend. */
  const sliderPatchRef = useRef<SettingsPatch>({});
  const sliderTimerRef = useRef<number | undefined>(undefined);
  /** `false` while `settings` still holds the built-in defaults instead of the saved values. */
  const [settingsReady, setSettingsReady] = useState(false);
  /** `false` while `accounts` is empty only because the saved state has not arrived yet. */
  const [accountsReady, setAccountsReady] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const { status: actionStatus, run: runAction } = useAsyncAction();

  const [tokenAnalytics, setTokenAnalytics] =
    useState<LocalTokenAnalytics | null>(null);
  const [tokenAnalyticsError, setTokenAnalyticsError] = useState<string | null>(
    null,
  );
  const [selectedTokenMonth, setSelectedTokenMonthState] = useState<
    string | null
  >(null);
  const selectedTokenMonthRef = useRef<string | null>(null);
  const [pricingCatalog, setPricingCatalog] =
    useState<PricingCatalogPayload | null>(null);
  const [detectedCli, setDetectedCli] =
    useState<DetectedCliCredentials>(EMPTY_DETECTED_CLI);
  const [antigravityDetection, setAntigravityDetection] =
    useState<AntigravityDetection>(EMPTY_ANTIGRAVITY_DETECTION);
  const [pollStatuses, setPollStatuses] = useState<
    Record<string, AccountPollStatus>
  >({});
  const [isRefreshing, setIsRefreshing] = useState(false);
  const refreshInFlightRef = useRef(0);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

  const applySettings = useCallback((next: AppSettings) => {
    const normalized = normalizeSettings(next);
    settingsRef.current = normalized;
    setSettings(normalized);
    return normalized;
  }, []);

  const applySettingsFromBackend = useCallback(
    (saved: AppSettings) => {
      savedSettingsRef.current = saved;
      setSettingsReady(true);
      return applySettings({ ...saved, ...sliderPatchRef.current });
    },
    [applySettings],
  );

  const stateRevisionRef = useRef(0);
  const applyPersistedState = useCallback(
    (
      payload: PersistedStatePayload,
      options: { includeSettings: boolean; bumpNow: boolean },
    ) => {
      // Events and command results can arrive in another order than they were made.
      if (payload.revision < stateRevisionRef.current) {
        return;
      }
      stateRevisionRef.current = payload.revision;
      setAccounts(payload.accounts);
      setSnapshots(payload.snapshots);
      setAccountsReady(true);
      setLoadError(null);
      if (options.includeSettings) {
        applySettingsFromBackend(payload.settings);
      }
      if (options.bumpNow) {
        setNowMs(Date.now());
      }
    },
    [applySettingsFromBackend],
  );

  const withRefreshing = useCallback(async <T,>(fn: () => Promise<T>) => {
    refreshInFlightRef.current += 1;
    setIsRefreshing(true);
    try {
      return await fn();
    } finally {
      refreshInFlightRef.current = Math.max(0, refreshInFlightRef.current - 1);
      if (refreshInFlightRef.current === 0) {
        setIsRefreshing(false);
      }
    }
  }, []);

  const refreshTokenAnalytics = useCallback(
    async (monthKeyOverride?: string | null) => {
      const targetMonth =
        monthKeyOverride !== undefined
          ? monthKeyOverride
          : selectedTokenMonthRef.current;
      try {
        const res = await fetchLocalTokenAnalytics(targetMonth);
        setTokenAnalytics(res);
        setTokenAnalyticsError(null);
        return res;
      } catch (err) {
        setTokenAnalyticsError(toErrorMessage(err));
        return null;
      }
    },
    [],
  );

  const selectTokenMonth = useCallback(
    (monthKey: string | null) => {
      selectedTokenMonthRef.current = monthKey;
      setSelectedTokenMonthState(monthKey);
      void refreshTokenAnalytics(monthKey);
    },
    [refreshTokenAnalytics],
  );

  const reloadAll = useCallback(async () => {
    // Each part is shown as soon as it arrives. Nothing waits for the slow local token scan, and
    // the quotas do not depend on the optional parts.
    void refreshTokenAnalytics();
    void fetchPricingCatalog().then(setPricingCatalog, () => {});
    void detectCliCredentials().then(setDetectedCli, () =>
      setDetectedCli(EMPTY_DETECTED_CLI),
    );
    void detectAntigravity().then(setAntigravityDetection, () =>
      setAntigravityDetection(EMPTY_ANTIGRAVITY_DETECTION),
    );
    void fetchPollStatus().then(
      (polls) => setPollStatuses(indexPollStatuses(polls)),
      () => setPollStatuses({}),
    );
    setLoadError(null);
    try {
      applyPersistedState(await fetchPersistedState(), {
        includeSettings: true,
        bumpNow: false,
      });
    } catch (err) {
      setLoadError(toErrorMessage(err));
    }
  }, [applyPersistedState, refreshTokenAnalytics]);

  useEffect(() => {
    void reloadAll();

    const tickTimer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 15_000);

    return () => {
      window.clearInterval(tickTimer);
    };
  }, [reloadAll]);

  useTauriEvent<PersistedStatePayload>(TAURI_EVENTS.QUOTAS_UPDATED, (payload) => {
    applyPersistedState(payload, { includeSettings: true, bumpNow: true });
  });

  useTauriEvent<AccountPollStatus[]>(
    TAURI_EVENTS.POLL_STATUS_UPDATED,
    (statuses) => {
      setPollStatuses(indexPollStatuses(statuses));
    },
  );

  useTauriEvent<ProviderAccount>(TAURI_EVENTS.ACCOUNTS_UPDATED, () => {
    void reloadAll();
  });

  useTauriEvent<AppSettings>(TAURI_EVENTS.SETTINGS_UPDATED, (updated) => {
    applySettingsFromBackend(updated);
    void refreshTokenAnalytics();
  });

  // Keep local token analytics refresh cadence synchronized with the selected polling interval.
  useEffect(() => {
    const intervalMs =
      Math.max(MIN_POLLING_INTERVAL_SECONDS, settings.pollingIntervalSeconds) *
      1000;
    const tokenTimer = window.setInterval(() => {
      void refreshTokenAnalytics();
    }, intervalMs);
    return () => {
      window.clearInterval(tokenTimer);
    };
  }, [settings.pollingIntervalSeconds, refreshTokenAnalytics]);

  const updateSettings = useCallback(
    async (patch: SettingsPatch) => {
      applySettings({ ...settingsRef.current, ...patch });
      try {
        return applySettingsFromBackend(await patchAppSettings(patch));
      } catch (err) {
        applySettings({ ...savedSettingsRef.current, ...sliderPatchRef.current });
        throw new Error(`설정을 저장하지 못했습니다. (${toErrorMessage(err)})`);
      }
    },
    [applySettings, applySettingsFromBackend],
  );

  /** `updateSettings` for controls without their own error text: a failure sets `actionStatus`. */
  const changeSettings = useCallback(
    (patch: SettingsPatch) => void runAction(() => updateSettings(patch)),
    [runAction, updateSettings],
  );

  /** `changeSettings` for sliders: shown at once, saved once the value stops changing. */
  const changeSettingsSoon = useCallback(
    (patch: SettingsPatch) => {
      sliderPatchRef.current = { ...sliderPatchRef.current, ...patch };
      applySettings({ ...settingsRef.current, ...patch });
      window.clearTimeout(sliderTimerRef.current);
      sliderTimerRef.current = window.setTimeout(() => {
        const latest = sliderPatchRef.current;
        sliderPatchRef.current = {};
        changeSettings(latest);
      }, SLIDER_SAVE_DELAY_MS);
    },
    [applySettings, changeSettings],
  );

  useEffect(() => () => window.clearTimeout(sliderTimerRef.current), []);

  const toggleCompactResetMode = useCallback(() => {
    changeSettings({
      compactResetMode:
        settingsRef.current.compactResetMode === "datetime"
          ? "countdown"
          : "datetime",
    });
  }, [changeSettings]);

  const toggleQuotaDisplayMode = useCallback(() => {
    changeSettings({
      quotaDisplayMode:
        settingsRef.current.quotaDisplayMode === "used" ? "remaining" : "used",
    });
  }, [changeSettings]);

  /** Returns what to tell the user when accounts were left out. */
  const applyRefreshReport = useCallback(
    (report: RefreshReport) => {
      applyPersistedState(report.state, { includeSettings: false, bumpNow: true });
      const skipped = formatSkippedRefreshes(report);
      return skipped ? new InfoResult(skipped) : null;
    },
    [applyPersistedState],
  );

  const triggerRefreshAll = useCallback(
    () =>
      withRefreshing(async () => {
        const [report] = await Promise.all([
          refreshAllQuotas(),
          refreshTokenAnalytics(),
        ]);
        return applyRefreshReport(report);
      }),
    [applyRefreshReport, refreshTokenAnalytics, withRefreshing],
  );

  const triggerRefreshAccount = useCallback(
    (accountId: string) =>
      withRefreshing(async () =>
        applyRefreshReport(await refreshAccountQuota(accountId)),
      ),
    [applyRefreshReport, withRefreshing],
  );

  return {
    accounts,
    snapshots,
    settings,
    settingsReady,
    accountsReady,
    loadError,
    actionStatus,
    runAction,
    refreshTokenAnalytics,
    tokenAnalytics,
    tokenAnalyticsError,
    selectedTokenMonth,
    selectTokenMonth,
    pollStatuses,
    pricingCatalog,
    detectedCli,
    antigravityDetection,
    isRefreshing,
    nowMs,
    reloadAll,
    applySettingsFromBackend,
    updateSettings,
    changeSettings,
    changeSettingsSoon,
    toggleCompactResetMode,
    toggleQuotaDisplayMode,
    triggerRefreshAll,
    triggerRefreshAccount,
  };
}

export type UsagePulseState = ReturnType<typeof useUsagePulseState>;
