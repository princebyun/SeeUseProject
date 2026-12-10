import { resolveAccountStatus, resolveEffectiveFetchedAt } from "../../core";
import type {
  AccountPollStatus,
  AccountQuotaSnapshot,
  CompactResetMode,
  ProviderAccount,
  QuotaDisplayMode,
} from "../../types/models";
import { QuotaBarWithPace } from "../QuotaBarWithPace";
import { RefreshAgoBadge } from "../RefreshStatusLine";
import { NoticeBanner } from "../ui/NoticeBanner";
import { ProviderDot } from "../ui/ProviderMeta";

interface WidgetExpandedCardProps {
  account: ProviderAccount;
  snapshot: AccountQuotaSnapshot | undefined;
  pollStatus: AccountPollStatus | undefined;
  displayMode: QuotaDisplayMode;
  compactResetMode: CompactResetMode;
  onToggleCompactResetMode: () => void;
  showPaceMarker: boolean;
  nowMs: number;
}

export function WidgetExpandedCard({
  account,
  snapshot,
  pollStatus,
  displayMode,
  compactResetMode,
  onToggleCompactResetMode,
  showPaceMarker,
  nowMs,
}: WidgetExpandedCardProps) {
  const acctStatus = resolveAccountStatus(account, snapshot, nowMs);
  const banner = acctStatus.banner;
  const staleCtx = acctStatus.isNonFresh ? acctStatus.staleContext : undefined;

  return (
    <div className="space-y-2 rounded-xl border border-slate-800/90 bg-slate-900/80 p-2.5">
      <div className="flex items-center justify-between text-xs">
        <div className="flex items-center gap-1.5">
          <ProviderDot provider={account.provider} />
          <span className="font-semibold text-white">{account.alias}</span>
        </div>
        <div className="flex items-center gap-1.5">
          <RefreshAgoBadge
            accountId={account.accountId}
            fetchedAt={resolveEffectiveFetchedAt(snapshot)}
            pollStatus={pollStatus}
          />
          {account.planLabel && (
            <span className="text-[10px] text-slate-400">
              {account.planLabel}
            </span>
          )}
        </div>
      </div>

      {banner && (
        <NoticeBanner
          tone={banner.tone}
          size="sm"
          testId={`widget-stale-banner-${account.accountId}`}
        >
          {banner.widgetBannerText}
        </NoticeBanner>
      )}

      {snapshot?.windows.slice(0, 3).map((win) => (
        <QuotaBarWithPace
          key={win.windowId}
          window={win}
          displayMode={displayMode}
          nowMs={nowMs}
          compact
          compactResetMode={compactResetMode}
          onToggleCompactResetMode={onToggleCompactResetMode}
          showPaceMarker={showPaceMarker}
          staleContext={staleCtx}
        />
      ))}
    </div>
  );
}
