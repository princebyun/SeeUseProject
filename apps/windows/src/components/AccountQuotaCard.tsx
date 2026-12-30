import { AlertTriangle, Info, RefreshCw, Settings2, ShieldAlert } from "lucide-react";
import {
  CLAUDE_CODE_RATE_LIMIT_TIP,
  computeEffectivePeakUsed,
  formatManualRefreshHint,
  getThresholdStyle,
  MANUAL_REFRESH_COOLDOWN_SECONDS,
  resolveAccountStatus,
  resolveEffectiveFetchedAt,
} from "../core";
import type {
  AccountPollStatus,
  AccountQuotaSnapshot,
  CompactResetMode,
  ProviderAccount,
  QuotaDisplayMode,
} from "../types/models";
import { QuotaBarWithPace } from "./QuotaBarWithPace";
import { RefreshStatusLine } from "./RefreshStatusLine";
import { IconButton } from "./ui/IconButton";
import { NoticeBanner } from "./ui/NoticeBanner";
import { PROVIDER_META } from "./ui/ProviderMeta";

interface AccountQuotaCardProps {
  account: ProviderAccount;
  snapshot?: AccountQuotaSnapshot;
  displayMode: QuotaDisplayMode;
  compactResetMode: CompactResetMode;
  onToggleCompactResetMode: () => void;
  nowMs: number;
  isRefreshing?: boolean;
  onRefreshAccount?: (accountId: string) => void;
  onEditAccount?: (account: ProviderAccount) => void;
  onRelogin?: (account: ProviderAccount) => void;
  timeZone?: string;
  showPaceMarker?: boolean;
  pollStatus?: AccountPollStatus;
}

export function AccountQuotaCard({
  account,
  snapshot,
  displayMode,
  compactResetMode,
  onToggleCompactResetMode,
  nowMs,
  isRefreshing = false,
  onRefreshAccount,
  onEditAccount,
  onRelogin,
  timeZone,
  showPaceMarker = true,
  pollStatus,
}: AccountQuotaCardProps) {
  const providerMeta = PROVIDER_META[account.provider];
  const accountStatus = resolveAccountStatus(account, snapshot, nowMs, timeZone);
  const {
    isNonFresh,
    isRateLimitedBackoffActive,
    retryTimeText,
    staleContext,
    banner,
  } = accountStatus;
  const effectivePeak = computeEffectivePeakUsed(snapshot, isNonFresh, nowMs);
  const hasPrimaryWindow = Boolean(
    snapshot?.windows.some((w) => w.windowKind !== "monthly_extra"),
  );
  const allStalePast = isNonFresh && hasPrimaryWindow && effectivePeak === null;
  const threshold = getThresholdStyle(effectivePeak ?? 0);

  return (
    <section
      className={`rounded-2xl border bg-slate-900/90 p-4 shadow-lg transition ${
        allStalePast ? "border-slate-800" : threshold.borderClass
      }`}
    >
      <div className="mb-3.5 flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <span
              className={`rounded-md border px-2 py-0.5 text-[11px] font-semibold ${providerMeta.badgeClass}`}
            >
              {providerMeta.label}
            </span>
            {account.authMethod === "antigravity_local" && (
              <span className="rounded-md border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 text-[10px] font-medium text-emerald-300">
                Antigravity
              </span>
            )}
            <h3 className="truncate text-base font-semibold text-white">
              {account.alias}
            </h3>
            {account.planLabel && (
              <span className="rounded-full bg-slate-800 px-2 py-0.5 text-[11px] text-slate-300">
                {account.planLabel}
              </span>
            )}
            <span
              data-testid={`threshold-badge-${account.accountId}`}
              className={`rounded-full border px-2 py-0.5 text-[11px] font-medium ${
                allStalePast
                  ? "border-slate-700 bg-slate-800/80 text-slate-400"
                  : threshold.badgeClass
              }`}
            >
              {allStalePast ? "리셋 지남" : threshold.labelKo}
            </span>
          </div>

          {account.emailOrIdentifier && (
            <p className="mt-0.5 truncate text-xs text-slate-500">
              {account.emailOrIdentifier}
            </p>
          )}
        </div>

        <div className="flex items-center gap-1">
          {onRefreshAccount && (
            <IconButton
              testId={`refresh-account-${account.accountId}`}
              onClick={() => onRefreshAccount(account.accountId)}
              disabled={isRefreshing || isRateLimitedBackoffActive}
              title={
                isRateLimitedBackoffActive && retryTimeText
                  ? `${retryTimeText} 이후 재시도 가능 (429 요청 제한)`
                  : formatManualRefreshHint(
                      pollStatus?.manualRefreshCooldownSeconds ??
                        MANUAL_REFRESH_COOLDOWN_SECONDS,
                    )
              }
            >
              <RefreshCw
                className={`h-4 w-4 ${isRefreshing ? "animate-spin" : ""}`}
              />
            </IconButton>
          )}
          {onEditAccount && (
            <IconButton
              onClick={() => onEditAccount(account)}
              title="계정 별칭·구독 요금 설정"
            >
              <Settings2 className="h-4 w-4" />
            </IconButton>
          )}
        </div>
      </div>

      {/* Unified account status banner (WC-1 / XC-4) */}
      {banner && banner.cardText && (
        <NoticeBanner
          tone={banner.tone}
          icon={
            banner.kind === "auth_expired" ? (
              <ShieldAlert className="h-4 w-4 shrink-0" />
            ) : banner.kind === "local_stale" ? (
              <Info className="h-4 w-4 shrink-0" />
            ) : (
              <AlertTriangle className="h-4 w-4 shrink-0" />
            )
          }
          className="mb-3"
        >
          {banner.cardText}
          {banner.kind === "auth_expired" &&
            account.authMethod === "web_session" &&
            onRelogin && (
              <button
                type="button"
                data-testid={`relogin-${account.accountId}`}
                onClick={() => onRelogin(account)}
                className="ml-2 rounded-lg border border-rose-400/50 px-2 py-0.5 text-[11px] font-semibold text-rose-100 hover:bg-rose-500/20"
              >
                다시 로그인
              </button>
            )}
          {banner.showClaudeCodeRateLimitTip && (
            <span
              data-testid={`rate-limit-tip-${account.accountId}`}
              className="mt-1 block text-[11px] text-amber-200/80"
            >
              {CLAUDE_CODE_RATE_LIMIT_TIP}
            </span>
          )}
        </NoticeBanner>
      )}

      {/* Quota Windows */}
      {snapshot && snapshot.windows.length > 0 ? (
        <div className="space-y-3.5">
          {snapshot.windows.map((win) => (
            <QuotaBarWithPace
              key={win.windowId}
              window={win}
              displayMode={displayMode}
              nowMs={nowMs}
              compactResetMode={compactResetMode}
              onToggleCompactResetMode={onToggleCompactResetMode}
              timeZone={timeZone}
              showPaceMarker={showPaceMarker}
              staleContext={staleContext}
            />
          ))}
        </div>
      ) : (
        <div className="rounded-xl border border-dashed border-slate-800 py-5 text-center text-xs text-slate-500">
          {snapshot?.errorMessage
            ? `조회 대기 중: ${snapshot.errorMessage}`
            : "실시간 한도 데이터를 불러오는 중입니다..."}
        </div>
      )}

      {/* Refresh status: last refreshed · next check · effective interval (UI_DATA_SPEC.md §7.2) */}
      <RefreshStatusLine
        accountId={account.accountId}
        fetchedAt={resolveEffectiveFetchedAt(snapshot)}
        pollStatus={pollStatus}
        timeZone={timeZone}
      />
    </section>
  );
}
