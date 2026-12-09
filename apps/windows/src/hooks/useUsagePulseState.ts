import { useCallback, useEffect, useRef, useState } from "react";
import { MIN_POLLING_INTERVAL_SECONDS } from "../core/settingsLimits";
import {
  DEFAULT_SETTINGS,
  detectAntigravity,
  detectCliCredentials,
  fetchLocalTokenAnalytics,
  fetchPersistedState,
  fetchPricingCatalog,
  normalizeSettings,
  refreshAccountQuota,
  refreshAllQuotas,
  saveAppSettings,
  subscribeTauriEvent,
  type AntigravityDetection,
  type DetectedCliCredentials,
  type PersistedStatePayload,
  type PricingCatalogPayload,
} from "../services/tauriBridge";
import {
  TAURI_EVENTS,
  type AccountQuotaSnapshot,
  type AppSettings,
  type LocalTokenAnalytics,
  type ProviderAccount,
} from "../types/models";

function extractErrorMessage(err: unknown): string {
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message.trim();
  }
  const text = String(err ?? "").trim();
  return text.length > 0 ? text : "알 수 없는 오류";
}

export function useUsagePulseState() {
  const [accounts, setAccounts] = useState<ProviderAccount[]>([]);
  const [snapshots, setSnapshots] = useState<
    Record<string, AccountQuotaSnapshot>
  >({});
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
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
  const [detectedCli, setDetectedCli] = useState<DetectedCliCredentials>({
    claudeCliFound: false,
    geminiCliFound: false,
  });
  const [antigravityDetection, setAntigravityDetection] =
    useState<AntigravityDetection>({
      installed: false,
      running: false,
      lsVersion: null,
    });
  const [isRefreshing, setIsRefreshing] = useState(false);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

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
        setTokenAnalyticsError(extractErrorMessage(err));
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
    const [persisted, catalog, cli, agy] = await Promise.all([
      fetchPersistedState(),
      fetchPricingCatalog(),
      detectCliCredentials().catch(() => ({
        claudeCliFound: false,
        geminiCliFound: false,
      })),
      detectAntigravity().catch(() => ({
        installed: false,
        running: false,
        lsVersion: null,
      })),
      refreshTokenAnalytics(),
    ]);
    setAccounts(persisted.accounts);
    setSnapshots(persisted.snapshots);
    setSettings(normalizeSettings(persisted.settings));
    setPricingCatalog(catalog);
    setDetectedCli(cli);
    setAntigravityDetection(agy);
  }, [refreshTokenAnalytics]);

  useEffect(() => {
    void reloadAll();

    const tickTimer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 15_000);

    let unlistenQuotas: (() => void) | undefined;
    let unlistenAccounts: (() => void) | undefined;
    let unlistenSettings: (() => void) | undefined;

    void subscribeTauriEvent<PersistedStatePayload>(
      TAURI_EVENTS.QUOTAS_UPDATED,
      (payload) => {
        setAccounts(payload.accounts);
        setSnapshots(payload.snapshots);
        setSettings(normalizeSettings(payload.settings));
        setNowMs(Date.now());
      },
    ).then((fn) => {
      unlistenQuotas = fn;
    });

    void subscribeTauriEvent<ProviderAccount>(
      TAURI_EVENTS.ACCOUNTS_UPDATED,
      () => {
        void reloadAll();
      },
    ).then((fn) => {
      unlistenAccounts = fn;
    });

    void subscribeTauriEvent<AppSettings>(
      TAURI_EVENTS.SETTINGS_UPDATED,
      (updated) => {
        setSettings(normalizeSettings(updated));
        void refreshTokenAnalytics();
      },
    ).then((fn) => {
      unlistenSettings = fn;
    });

    return () => {
      window.clearInterval(tickTimer);
      unlistenQuotas?.();
      unlistenAccounts?.();
      unlistenSettings?.();
    };
  }, [reloadAll, refreshTokenAnalytics]);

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

  const applySettingsFromBackend = useCallback((updated: AppSettings) => {
    setSettings(normalizeSettings(updated));
  }, []);

  const updateSettings = useCallback(
    async (patch: Partial<AppSettings>) => {
      const next: AppSettings = { ...settings, ...patch };
      setSettings(next);
      const saved = normalizeSettings(await saveAppSettings(next));
      setSettings(saved);
      return saved;
    },
    [settings],
  );

  const triggerRefreshAll = useCallback(async () => {
    setIsRefreshing(true);
    try {
      const [nextState] = await Promise.all([
        refreshAllQuotas(),
        refreshTokenAnalytics(),
      ]);
      setAccounts(nextState.accounts);
      setSnapshots(nextState.snapshots);
      setNowMs(Date.now());
    } finally {
      setIsRefreshing(false);
    }
  }, [refreshTokenAnalytics]);

  const triggerRefreshAccount = useCallback(async (accountId: string) => {
    setIsRefreshing(true);
    try {
      await refreshAccountQuota(accountId);
      const persisted = await fetchPersistedState();
      setAccounts(persisted.accounts);
      setSnapshots(persisted.snapshots);
      setNowMs(Date.now());
    } finally {
      setIsRefreshing(false);
    }
  }, []);

  return {
    accounts,
    snapshots,
    settings,
    tokenAnalytics,
    tokenAnalyticsError,
    selectedTokenMonth,
    selectTokenMonth,
    pricingCatalog,
    detectedCli,
    antigravityDetection,
    isRefreshing,
    nowMs,
    reloadAll,
    applySettingsFromBackend,
    updateSettings,
    triggerRefreshAll,
    triggerRefreshAccount,
  };
}
