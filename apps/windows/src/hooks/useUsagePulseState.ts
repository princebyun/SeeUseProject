import { useCallback, useEffect, useState } from "react";
import pricingFallback from "../../../../shared/pricing.json";
import {
  detectAntigravity,
  detectCliCredentials,
  fetchLocalTokenAnalytics,
  fetchPersistedState,
  fetchPricingCatalog,
  refreshAccountQuota,
  refreshAllQuotas,
  saveAppSettings,
  subscribeTauriEvent,
  type AntigravityDetection,
  type DetectedCliCredentials,
  type PersistedStatePayload,
  type PricingCatalogPayload,
} from "../services/tauriBridge";
import type {
  AccountQuotaSnapshot,
  AppSettings,
  LocalTokenAnalytics,
  ProviderAccount,
} from "../types/models";

export function useUsagePulseState() {
  const [accounts, setAccounts] = useState<ProviderAccount[]>([]);
  const [snapshots, setSnapshots] = useState<
    Record<string, AccountQuotaSnapshot>
  >({});
  const [settings, setSettings] = useState<AppSettings>({
    quotaDisplayMode: "used",
    compactResetMode: "datetime",
    pollingIntervalSeconds: 180,
    usdToKrwRate: pricingFallback.currencyDefaults.usdToKrw,
    widgetAlwaysOnTop: true,
    widgetExpanded: false,
    widgetOpacity: 0.92,
    widgetClickThrough: false,
    customModelPricing: {},
  });
  const [tokenAnalytics, setTokenAnalytics] =
    useState<LocalTokenAnalytics | null>(null);
  const [pricingCatalog, setPricingCatalog] =
    useState<PricingCatalogPayload | null>(null);
  const [detectedCli, setDetectedCli] = useState<DetectedCliCredentials>({
    claudeCliFound: false,
    geminiCliFound: false,
    geminiHasRefreshToken: false,
  });
  const [antigravityDetection, setAntigravityDetection] =
    useState<AntigravityDetection>({
      installed: false,
      running: false,
      lsVersion: null,
    });
  const [isRefreshing, setIsRefreshing] = useState(false);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

  const reloadAll = useCallback(async () => {
    const [persisted, catalog, tokens, cli, agy] = await Promise.all([
      fetchPersistedState(),
      fetchPricingCatalog(),
      fetchLocalTokenAnalytics().catch(() => null),
      detectCliCredentials().catch(() => ({
        claudeCliFound: false,
        geminiCliFound: false,
        geminiHasRefreshToken: false,
      })),
      detectAntigravity().catch(() => ({
        installed: false,
        running: false,
        lsVersion: null,
      })),
    ]);
    setAccounts(persisted.accounts);
    setSnapshots(persisted.snapshots);
    setSettings(persisted.settings);
    setPricingCatalog(catalog);
    if (tokens) setTokenAnalytics(tokens);
    setDetectedCli(cli);
    setAntigravityDetection(agy);
  }, []);

  useEffect(() => {
    void reloadAll();

    const tickTimer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 30_000);

    const tokenTimer = window.setInterval(() => {
      void fetchLocalTokenAnalytics()
        .then((res) => setTokenAnalytics(res))
        .catch(() => {});
    }, 45_000);

    let unlistenQuotas: (() => void) | undefined;
    let unlistenAccounts: (() => void) | undefined;
    let unlistenSettings: (() => void) | undefined;

    void subscribeTauriEvent<PersistedStatePayload>(
      "usagepulse://quotas-updated",
      (payload) => {
        setAccounts(payload.accounts);
        setSnapshots(payload.snapshots);
        setSettings(payload.settings);
        setNowMs(Date.now());
      },
    ).then((fn) => {
      unlistenQuotas = fn;
    });

    void subscribeTauriEvent<ProviderAccount>(
      "usagepulse://accounts-updated",
      () => {
        void reloadAll();
      },
    ).then((fn) => {
      unlistenAccounts = fn;
    });

    void subscribeTauriEvent<AppSettings>(
      "usagepulse://settings-updated",
      (updated) => {
        setSettings(updated);
        void fetchLocalTokenAnalytics()
          .then((res) => setTokenAnalytics(res))
          .catch(() => {});
      },
    ).then((fn) => {
      unlistenSettings = fn;
    });

    return () => {
      window.clearInterval(tickTimer);
      window.clearInterval(tokenTimer);
      unlistenQuotas?.();
      unlistenAccounts?.();
      unlistenSettings?.();
    };
  }, [reloadAll]);

  const updateSettings = useCallback(
    async (patch: Partial<AppSettings>) => {
      const next: AppSettings = { ...settings, ...patch };
      setSettings(next);
      const saved = await saveAppSettings(next);
      setSettings(saved);
      return saved;
    },
    [settings],
  );

  const triggerRefreshAll = useCallback(async () => {
    setIsRefreshing(true);
    try {
      const [nextState, nextTokens] = await Promise.all([
        refreshAllQuotas(),
        fetchLocalTokenAnalytics().catch(() => null),
      ]);
      setAccounts(nextState.accounts);
      setSnapshots(nextState.snapshots);
      if (nextTokens) setTokenAnalytics(nextTokens);
      setNowMs(Date.now());
    } finally {
      setIsRefreshing(false);
    }
  }, []);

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
    pricingCatalog,
    detectedCli,
    antigravityDetection,
    isRefreshing,
    nowMs,
    reloadAll,
    updateSettings,
    triggerRefreshAll,
    triggerRefreshAccount,
  };
}
