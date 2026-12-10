import { AlertTriangle, Info, RefreshCw, Settings2, ShieldAlert } from "lucide-react";
import {
  CLAUDE_CODE_RATE_LIMIT_TIP,
  formatManualRefreshHint,
  formatShortLocalTime,
  getThresholdStyle,
  isClaudeCodeConnection,
  MANUAL_REFRESH_COOLDOWN_SECONDS,
  resolveEffectiveFetchedAt,
  type StaleContext,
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
import { isDeprecatedAuth, PROVIDER_META } from "./ui/ProviderMeta";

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
  timeZone,
  showPaceMarker = true,
  pollStatus,
}: AccountQuotaCardProps) {
  const peak = snapshot?.peakUsedPercent ?? 0;
  const threshold = getThresholdStyle(peak);
  const providerMeta = PROVIDER_META[account.provider];

  const backoffUntilMs = account.backoffUntil
    ? Date.parse(account.backoffUntil)
    : Number.NaN;
  const isRateLimitedBackoffActive =
    account.authStatus === "rate_limited" &&
    !Number.isNaN(backoffUntilMs) &&
    nowMs < backoffUntilMs;

  const lastSuccessText = formatShortLocalTime(
    account.lastSuccessAt,
    nowMs,
    timeZone,
  );
  const retryTimeText = formatShortLocalTime(
    account.backoffUntil,
    nowMs,
    timeZone,
  );

  const staleContext: StaleContext = {
    isStale: Boolean(snapshot?.isStale || account.authStatus !== "active"),
    authStatus: account.authStatus,
    authMethod: account.authMethod,
    provider: account.provider,
    backoffUntil: account.backoffUntil,
    errorMessage: snapshot?.errorMessage,
  };

  const rateLimitedBannerText = (() => {
    const details: string[] = [];
    if (lastSuccessText) {
      details.push(`마지막 성공 ${lastSuccessText}`);
    }
    details.push(
      retryTimeText ? `${retryTimeText} 이후 재시도` : "백오프 후 자동 재시도",
    );
    return `429 요청 제한 — ${details.join(" · ")}`;
  })();

  const errorBannerText = (() => {
    const details: string[] = [];
    if (lastSuccessText) {
      details.push(`마지막 성공 ${lastSuccessText}`);
    }
    details.push(
      retryTimeText ? `${retryTimeText} 이후 자동 재시도` : "연결 확인 후 자동 재시도",
    );
    return `조회 오류 — ${details.join(" · ")}`;
  })();

  return (
    <section
      className={`rounded-2xl border bg-slate-900/90 p-4 shadow-lg transition ${threshold.borderClass}`}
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
              className={`rounded-full border px-2 py-0.5 text-[11px] font-medium ${threshold.badgeClass}`}
            >
              {threshold.labelKo}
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

      {/* Auth expired or legacy unsupported banner */}
      {account.authStatus === "auth_expired" && (
        <NoticeBanner
          tone="rose"
          icon={<ShieldAlert className="h-4 w-4 shrink-0" />}
          className="mb-3"
        >
          {isDeprecatedAuth(account.authMethod)
            ? "더 이상 지원하지 않는 연결 방식입니다. 계정 관리에서 삭제한 뒤 Antigravity 또는 Gemini CLI로 연결해 주세요."
            : "인증 세션이 만료되었습니다. 계정 설정에서 다시 로그인해 주세요."}
          {lastSuccessText ? ` (마지막 성공 ${lastSuccessText})` : ""}
        </NoticeBanner>
      )}

      {account.authStatus === "rate_limited" && (
        <NoticeBanner
          tone="amber"
          icon={<AlertTriangle className="h-4 w-4 shrink-0" />}
          className="mb-3"
        >
          {rateLimitedBannerText}
          {isClaudeCodeConnection(account) && (
            <span
              data-testid={`rate-limit-tip-${account.accountId}`}
              className="mt-1 block text-[11px] text-amber-200/80"
            >
              {CLAUDE_CODE_RATE_LIMIT_TIP}
            </span>
          )}
        </NoticeBanner>
      )}

      {account.authStatus === "error" && (
        <NoticeBanner
          tone="rose"
          icon={<AlertTriangle className="h-4 w-4 shrink-0" />}
          className="mb-3"
        >
          {errorBannerText}
        </NoticeBanner>
      )}

      {/* Local/CLI source stale notice (Antigravity / Claude Code / Gemini CLI) while retaining last known values */}
      {account.authStatus === "active" &&
        snapshot?.isStale &&
        snapshot.errorMessage && (
          <NoticeBanner
            tone="sky"
            icon={<Info className="h-4 w-4 shrink-0" />}
            className="mb-3"
          >
            {snapshot.errorMessage}
            {lastSuccessText ? ` · 마지막 성공 ${lastSuccessText}` : ""}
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
