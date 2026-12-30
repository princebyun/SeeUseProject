import { useCallback, useEffect, useRef, useState } from "react";
import { toErrorMessage } from "../core/errors";
import { indexPollStatuses } from "../core/refreshStatus";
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
import {
  TAURI_EVENTS,
  type AccountPollStatus,
  type AccountQuotaSnapshot,
  type AppSettings,
  type SettingsPatch,
  type LocalTokenAnalytics,
  type ProviderAccount,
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

export function useUsagePulseState() {
  const [accounts, setAccounts] = useState<ProviderAccount[]>([]);
  const [snapshots, setSnapshots] = useState<
    Record<string, AccountQuotaSnapshot>
  >({});
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const settingsRef = useRef<AppSettings>(DEFAULT_SETTINGS);
  settingsRef.current = settings;
  /** `false` while `settings` still holds the built-in defaults instead of the saved values. */
  const [settingsReady, setSettingsReady] = useState(false);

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
      const normalized = applySettings(saved);
      setSettingsReady(true);
      return normalized;
    },
    [applySettings],
  );

  const applyPersistedState = useCallback(
    (
      payload: PersistedStatePayload,
      options: { includeSettings: boolean; bumpNow: boolean },
    ) => {
      setAccounts(payload.accounts);
      setSnapshots(payload.snapshots);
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
    // Show the saved state as soon as it arrives instead of after the slow local token scan.
    const persistedApplied = fetchPersistedState().then((persisted) =>
      applyPersistedState(persisted, { includeSettings: true, bumpNow: false }),
    );
    const [catalog, cli, agy, polls] = await Promise.all([
      fetchPricingCatalog(),
      detectCliCredentials().catch(() => EMPTY_DETECTED_CLI),
      detectAntigravity().catch(() => EMPTY_ANTIGRAVITY_DETECTION),
      fetchPollStatus().catch(() => [] as AccountPollStatus[]),
      persistedApplied,
      refreshTokenAnalytics(),
    ]);
    setPricingCatalog(catalog);
    setDetectedCli(cli);
    setAntigravityDetection(agy);
    setPollStatuses(indexPollStatuses(polls));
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
      const previous = settingsRef.current;
      applySettings({ ...previous, ...patch });
      try {
        return applySettingsFromBackend(await patchAppSettings(patch));
      } catch (err) {
        applySettings(previous);
        throw err;
      }
    },
    [applySettings, applySettingsFromBackend],
  );

  const toggleCompactResetMode = useCallback(() => {
    void updateSettings({
      compactResetMode:
        settingsRef.current.compactResetMode === "datetime"
          ? "countdown"
          : "datetime",
    });
  }, [updateSettings]);

  const toggleQuotaDisplayMode = useCallback(() => {
    void updateSettings({
      quotaDisplayMode:
        settingsRef.current.quotaDisplayMode === "used" ? "remaining" : "used",
    });
  }, [updateSettings]);

  const triggerRefreshAll = useCallback(
    () =>
      withRefreshing(async () => {
        const [nextState] = await Promise.all([
          refreshAllQuotas(),
          refreshTokenAnalytics(),
        ]);
        applyPersistedState(nextState, { includeSettings: false, bumpNow: true });
      }),
    [applyPersistedState, refreshTokenAnalytics, withRefreshing],
  );

  const triggerRefreshAccount = useCallback(
    (accountId: string) =>
      withRefreshing(async () => {
        await refreshAccountQuota(accountId);
        const persisted = await fetchPersistedState();
        applyPersistedState(persisted, { includeSettings: false, bumpNow: true });
      }),
    [applyPersistedState, withRefreshing],
  );

  return {
    accounts,
    snapshots,
    settings,
    settingsReady,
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
    toggleCompactResetMode,
    toggleQuotaDisplayMode,
    triggerRefreshAll,
    triggerRefreshAccount,
  };
}

export type UsagePulseState = ReturnType<typeof useUsagePulseState>;
