import { AlertTriangle, Info, RefreshCw, Settings2, ShieldAlert } from "lucide-react";
import { getThresholdStyle } from "../core";
import type {
  AccountQuotaSnapshot,
  CompactResetMode,
  ProviderAccount,
  QuotaDisplayMode,
} from "../types/models";
import { QuotaBarWithPace } from "./QuotaBarWithPace";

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
}: AccountQuotaCardProps) {
  const peak = snapshot?.peakUsedPercent ?? 0;
  const threshold = getThresholdStyle(peak);

  const providerBadge =
    account.provider === "claude"
      ? "bg-orange-500/15 text-orange-300 border-orange-500/30"
      : "bg-sky-500/15 text-sky-300 border-sky-500/30";
  const providerTitle = account.provider === "claude" ? "Claude" : "Gemini";

  return (
    <section
      className={`rounded-2xl border bg-slate-900/90 p-4 shadow-lg transition ${threshold.borderClass}`}
    >
      <div className="mb-3.5 flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <span
              className={`rounded-md border px-2 py-0.5 text-[11px] font-semibold ${providerBadge}`}
            >
              {providerTitle}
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
            <button
              type="button"
              onClick={() => onRefreshAccount(account.accountId)}
              disabled={isRefreshing}
              title="이 계정 즉시 새로고침 (15초 쿨다운)"
              className="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-800 hover:text-white disabled:opacity-50"
            >
              <RefreshCw
                className={`h-4 w-4 ${isRefreshing ? "animate-spin" : ""}`}
              />
            </button>
          )}
          {onEditAccount && (
            <button
              type="button"
              onClick={() => onEditAccount(account)}
              title="계정 별칭·구독 요금 설정"
              className="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-800 hover:text-white"
            >
              <Settings2 className="h-4 w-4" />
            </button>
          )}
        </div>
      </div>

      {/* Auth expired or legacy unsupported banner */}
      {account.authStatus === "auth_expired" && (
        <div className="mb-3 flex items-center gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
          <ShieldAlert className="h-4 w-4 shrink-0" />
          <span>
            {account.authMethod === "oauth_pkce"
              ? "더 이상 지원하지 않는 연결 방식입니다. 계정 관리에서 삭제한 뒤 Antigravity 또는 Gemini CLI로 연결해 주세요."
              : "인증 세션이 만료되었습니다. 계정 설정에서 다시 로그인해 주세요."}
          </span>
        </div>
      )}

      {account.authStatus === "rate_limited" && (
        <div className="mb-3 flex items-center gap-2 rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-300">
          <AlertTriangle className="h-4 w-4 shrink-0" />
          <span>
            429 요청 제한 보호 중 — 마지막 스냅샷을 유지하며 백오프 후 자동 재시도합니다.
          </span>
        </div>
      )}

      {/* Local source stale notice (Antigravity / Gemini CLI not running) while retaining last known values */}
      {account.authStatus === "active" &&
        snapshot?.isStale &&
        snapshot.errorMessage && (
          <div className="mb-3 flex items-center gap-2 rounded-xl border border-sky-500/30 bg-sky-500/10 px-3 py-2 text-xs text-sky-200">
            <Info className="h-4 w-4 shrink-0" />
            <span>{snapshot.errorMessage}</span>
          </div>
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
    </section>
  );
}
