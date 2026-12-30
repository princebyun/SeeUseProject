import {
  Activity,
  Bell,
  BellOff,
  Clock,
  Lock,
  PlusCircle,
  RefreshCw,
  Unlock,
} from "lucide-react";
import { useState } from "react";
import { describeIntervalFloors, formatIntervalLabel } from "../core/refreshStatus";
import {
  MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS,
  POLLING_INTERVAL_OPTIONS,
} from "../core/settingsLimits";
import {
  openClaudeWebviewLogin,
  openDiagnosticLog,
  setAccountEnabled,
  setWidgetClickThrough,
} from "../services/tauriBridge";
import type { UsagePulseState } from "../hooks/useUsagePulseState";
import type { ProviderAccount } from "../types/models";
import { AccountManagerModal } from "./AccountManagerModal";
import { AccountQuotaCard } from "./AccountQuotaCard";
import { AlertSettingsModal } from "./AlertSettingsModal";
import { AutostartButton } from "./AutostartButton";
import { DisplayModeToggle } from "./DisplayModeToggle";
import { OrganizationModal } from "./OrganizationModal";
import { PricingSettingsModal } from "./PricingSettingsModal";
import { TokenAnalyticsPanel } from "./TokenAnalyticsPanel";
import { ActionNotice } from "./ui/ActionNotice";
import { NoticeBanner } from "./ui/NoticeBanner";
import { RetryButton } from "./ui/RetryButton";

interface DashboardViewProps {
  pulse: UsagePulseState;
}

export function DashboardView({ pulse }: DashboardViewProps) {
  const [accountModalOpen, setAccountModalOpen] = useState(false);
  const [editingAccount, setEditingAccount] = useState<ProviderAccount | null>(
    null,
  );
  const [organizationAccount, setOrganizationAccount] =
    useState<ProviderAccount | null>(null);
  const [pricingModalOpen, setPricingModalOpen] = useState(false);
  const [alertModalOpen, setAlertModalOpen] = useState(false);

  const {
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
    toggleCompactResetMode,
    triggerRefreshAll,
    triggerRefreshAccount,
  } = pulse;

  const relogin = (account: ProviderAccount) =>
    void runAction(async () => {
      await openClaudeWebviewLogin(account.alias, null, account.accountId);
      return `'${account.alias}' 로그인 창이 열렸습니다. 로그인하면 이 계정이 바로 갱신됩니다.`;
    });

  const toggleEnabled = (account: ProviderAccount) =>
    void runAction(() => setAccountEnabled(account.accountId, !account.enabled));

  // UI_DATA_SPEC.md §7.2.5: name each source whose own floor overrides the selection
  // (e.g. `Claude Code 최소 1분`).
  const floorHints = describeIntervalFloors(accounts, pollStatuses);

  const togglePositionLock = () =>
    void runAction(async () => {
      applySettingsFromBackend(
        await setWidgetClickThrough(!settings.widgetClickThrough),
      );
    });

  return (
    <div className="min-h-screen bg-slate-950 text-slate-100">
      <div className="mx-auto max-w-5xl space-y-5 px-5 py-6">
        {/* Top Header */}
        <header className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-slate-800 bg-slate-900/90 px-5 py-4 shadow-lg">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-emerald-500/15 text-emerald-400 ring-1 ring-emerald-500/30">
              <Activity className="h-5 w-5" />
            </div>
            <div>
              <h1 className="text-lg font-bold tracking-tight text-white">
                UsagePulse
              </h1>
              <p className="text-xs text-slate-400">
                실시간 Claude · Gemini 한도(%) & 로컬 토큰·API 가치 모니터
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            {/* Until the saved settings arrive these controls show defaults, so they stay disabled. */}
            <fieldset
              data-testid="settings-controls"
              disabled={!settingsReady}
              className="contents"
            >
              <DisplayModeToggle
                quotaDisplayMode={settings.quotaDisplayMode}
                onChangeQuotaMode={(mode) =>
                  changeSettings({ quotaDisplayMode: mode })
                }
                compactResetMode={settings.compactResetMode}
                onChangeCompactResetMode={(mode) =>
                  changeSettings({ compactResetMode: mode })
                }
                showPaceMarker={settings.showPaceMarker}
                onChangeShowPaceMarker={(show) =>
                  changeSettings({ showPaceMarker: show })
                }
              />

              <label
                title={`사용량(%) 및 로컬 토큰 자동 갱신 주기 (Claude Code 연결은 요청 제한 보호를 위해 최소 ${formatIntervalLabel(MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS)} · 429 제한 시 자동 백오프)`}
                className="inline-flex items-center gap-1.5 rounded-xl border border-slate-800 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-300"
              >
                <Clock className="h-3.5 w-3.5 text-slate-400" />
                <span className="text-slate-400">갱신</span>
                <select
                  aria-label="자동 갱신 주기"
                  data-testid="polling-interval-select"
                  value={settings.pollingIntervalSeconds}
                  onChange={(e) =>
                    changeSettings({
                      pollingIntervalSeconds: Number(e.target.value),
                      pollingIntervalCustomized: true,
                    })
                  }
                  className="cursor-pointer bg-transparent font-medium text-white outline-none"
                >
                  {POLLING_INTERVAL_OPTIONS.map((opt) => (
                    <option
                      key={opt.seconds}
                      value={opt.seconds}
                      className="bg-slate-900 text-white"
                    >
                      {opt.label}
                    </option>
                  ))}
                  {!POLLING_INTERVAL_OPTIONS.some(
                    (opt) => opt.seconds === settings.pollingIntervalSeconds,
                  ) && (
                    <option
                      value={settings.pollingIntervalSeconds}
                      className="bg-slate-900 text-white"
                    >
                      {settings.pollingIntervalSeconds}초
                    </option>
                  )}
                </select>
                {floorHints.length > 0 && (
                  <span
                    data-testid="polling-floor-hint"
                    className="border-l border-slate-700 pl-1.5 text-[11px] text-sky-400/90"
                  >
                    {floorHints.join(" · ")}
                  </span>
                )}
              </label>

              <button
                type="button"
                data-testid="alert-settings-button"
                onClick={() => setAlertModalOpen(true)}
                title="Windows 데스크톱 알림 설정 (70%·85% 도달 및 리셋 완료)"
                className={`inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium transition ${
                  settings.thresholdAlertsEnabled || settings.resetCompletedAlertsEnabled
                    ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300 hover:border-emerald-500/50"
                    : "border-slate-800 bg-slate-900 text-slate-400 hover:border-slate-700"
                }`}
              >
                {settings.thresholdAlertsEnabled || settings.resetCompletedAlertsEnabled ? (
                  <Bell className="h-3.5 w-3.5" />
                ) : (
                  <BellOff className="h-3.5 w-3.5" />
                )}
                <span>
                  {settings.thresholdAlertsEnabled || settings.resetCompletedAlertsEnabled
                    ? "알림"
                    : "알림 꺼짐"}
                </span>
              </button>

              <button
                type="button"
                data-testid="widget-position-lock-button"
                aria-pressed={settings.widgetClickThrough}
                onClick={togglePositionLock}
                title="플로팅 위젯 위치·크기 잠금 및 클릭 투과 (Ctrl+Shift+U)"
                className={`inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium transition ${
                  settings.widgetClickThrough
                    ? "border-amber-500/40 bg-amber-500/15 text-amber-300"
                    : "border-slate-800 bg-slate-900 text-slate-300 hover:border-slate-700"
                }`}
              >
                {settings.widgetClickThrough ? (
                  <Lock className="h-3.5 w-3.5" />
                ) : (
                  <Unlock className="h-3.5 w-3.5" />
                )}
                <span>
                  {settings.widgetClickThrough ? "위치 잠금중" : "위치 잠금"}
                </span>
              </button>
            </fieldset>

            <AutostartButton runAction={runAction} />

            <button
              type="button"
              onClick={() => void runAction(triggerRefreshAll)}
              disabled={isRefreshing}
              className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-white transition hover:bg-slate-700 disabled:opacity-50"
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${isRefreshing ? "animate-spin" : ""}`}
              />
              <span>전체 새로고침</span>
            </button>

            <button
              type="button"
              onClick={() => {
                setEditingAccount(null);
                setAccountModalOpen(true);
              }}
              className="inline-flex items-center gap-1.5 rounded-xl bg-emerald-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 transition hover:bg-emerald-400"
            >
              <PlusCircle className="h-3.5 w-3.5" />
              <span>계정 관리</span>
            </button>
          </div>
        </header>

        <ActionNotice status={actionStatus} testId="dashboard-action-status" />

        {loadError && (
          <NoticeBanner tone="rose" role="alert" testId="dashboard-load-error">
            계정과 한도를 불러오지 못했습니다. ({loadError})
            <RetryButton onClick={() => void reloadAll()} />
          </NoticeBanner>
        )}

        {/* Multi-Account Real-Time Quota Section */}
        {!accountsReady ? (
          !loadError && (
            <div
              role="status"
              data-testid="dashboard-loading"
              className="rounded-2xl border border-slate-800 bg-slate-900/60 p-8 text-center text-xs text-slate-400"
            >
              계정과 한도를 불러오는 중입니다...
            </div>
          )
        ) : accounts.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-slate-800 bg-slate-900/60 p-8 text-center">
            <h2 className="text-base font-semibold text-white">
              연결된 AI 계정이 없습니다
            </h2>
            <p className="mx-auto mt-1 max-w-md text-xs text-slate-400">
              Claude 계정과 Gemini 계정을 각각 복수(Personal, Work 등)로 등록해 실시간 5h·7d·모델별 한도와 정확한 리셋 날짜·시각을 확인하세요.
            </p>
            <button
              type="button"
              onClick={() => setAccountModalOpen(true)}
              className="mt-4 inline-flex items-center gap-1.5 rounded-xl bg-emerald-500 px-4 py-2 text-xs font-semibold text-slate-950 hover:bg-emerald-400"
            >
              <PlusCircle className="h-4 w-4" />
              <span>첫 계정 연결하기</span>
            </button>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
            {accounts.map((acct) => (
              <AccountQuotaCard
                key={acct.accountId}
                account={acct}
                snapshot={snapshots[acct.accountId]}
                displayMode={settings.quotaDisplayMode}
                compactResetMode={settings.compactResetMode}
                onToggleCompactResetMode={toggleCompactResetMode}
                nowMs={nowMs}
                showPaceMarker={settings.showPaceMarker}
                pollStatus={pollStatuses[acct.accountId]}
                isRefreshing={isRefreshing}
                onRefreshAccount={(id) =>
                  void runAction(() => triggerRefreshAccount(id))
                }
                onRelogin={relogin}
                onSelectOrganization={setOrganizationAccount}
                onToggleEnabled={toggleEnabled}
                onEditAccount={(target) => {
                  setEditingAccount(target);
                  setAccountModalOpen(true);
                }}
              />
            ))}
          </div>
        )}

        {/* Windows-Exclusive Local Token & API Equivalent Cost / ROI Panel */}
        <TokenAnalyticsPanel
          analytics={tokenAnalytics}
          errorMessage={tokenAnalyticsError}
          selectedMonthKey={selectedTokenMonth}
          onSelectMonth={selectTokenMonth}
          onRetry={() => void refreshTokenAnalytics()}
          usdToKrwRate={settings.usdToKrwRate}
          pricingUpdatedAt={pricingCatalog?.updatedAt}
          onOpenPricingModal={() => setPricingModalOpen(true)}
        />

        <footer className="text-right text-[11px] text-slate-500">
          <button
            type="button"
            onClick={() => void runAction(openDiagnosticLog)}
            title="조회 실패 같은 오류 기록을 엽니다. 이 컴퓨터에만 저장되며 외부로 보내지 않습니다."
            className="underline-offset-2 hover:text-slate-300 hover:underline"
          >
            진단 로그 열기
          </button>
        </footer>
      </div>

      <AccountManagerModal
        open={accountModalOpen}
        accounts={accounts}
        detectedCli={detectedCli}
        antigravityDetection={antigravityDetection}
        catalog={pricingCatalog}
        initialEditingAccount={editingAccount}
        onChanged={reloadAll}
        onClose={() => setAccountModalOpen(false)}
      />

      {organizationAccount && (
        <OrganizationModal
          account={organizationAccount}
          onClose={() => setOrganizationAccount(null)}
        />
      )}

      <PricingSettingsModal
        open={pricingModalOpen && settingsReady}
        settings={settings}
        catalog={pricingCatalog}
        onSave={updateSettings}
        onClose={() => setPricingModalOpen(false)}
      />

      <AlertSettingsModal
        open={alertModalOpen && settingsReady}
        settings={settings}
        onUpdate={updateSettings}
        onClose={() => setAlertModalOpen(false)}
      />
    </div>
  );
}
