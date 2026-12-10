import { resolveAccountStatus, resolveEffectiveFetchedAt } from "../../core";
import type {
  AccountPollStatus,
  AccountQuotaSnapshot,
  CompactResetMode,
  ProviderAccount,
  QuotaDisplayMode,
} from "../../types/models";
import { buildRefreshTooltip } from "../RefreshStatusLine";
import { ResetTimeDisplay } from "../ResetTimeDisplay";
import { ProviderDot } from "../ui/ProviderMeta";
import { QuotaPercentChip } from "./QuotaPercentChip";

interface WidgetCompactRowProps {
  account: ProviderAccount;
  snapshot: AccountQuotaSnapshot | undefined;
  pollStatus: AccountPollStatus | undefined;
  displayMode: QuotaDisplayMode;
  compactResetMode: CompactResetMode;
  onToggleCompactResetMode: () => void;
  nowMs: number;
}

export function WidgetCompactRow({
  account,
  snapshot,
  pollStatus,
  displayMode,
  compactResetMode,
  onToggleCompactResetMode,
  nowMs,
}: WidgetCompactRowProps) {
  const acctStatus = resolveAccountStatus(account, snapshot, nowMs);
  const banner = acctStatus.banner;
  const staleCtx = acctStatus.isNonFresh ? acctStatus.staleContext : undefined;
  const win5h = snapshot?.windows[0];
  const win7d = snapshot?.windows[1];

  // T13.3: hover shows last refreshed / next check / interval (UI_DATA_SPEC.md §7).
  const rowTitle = [
    banner?.widgetBannerText,
    ...buildRefreshTooltip(
      resolveEffectiveFetchedAt(snapshot),
      pollStatus,
      Date.now(), // `nowMs` only ticks every 15s; keep the countdown accurate at render.
    ),
  ]
    .filter(Boolean)
    .join("\n");

  return (
    <div
      data-testid={`widget-compact-row-${account.accountId}`}
      title={rowTitle || undefined}
      className="flex items-center gap-1.5 rounded-lg border border-slate-800 bg-slate-900/90 px-2 py-1 text-[11px] shrink-0"
    >
      <ProviderDot provider={account.provider} size="sm" />
      <span className="max-w-[68px] truncate font-medium text-slate-200">
        {account.alias}
      </span>
      {banner && (
        <span
          data-testid={`widget-stale-badge-${account.accountId}`}
          className={`rounded border px-1 py-0.2 text-[9px] font-semibold ${banner.widgetBadgeClass}`}
        >
          {banner.widgetBadgeText}
        </span>
      )}
      {win5h ? (
        <>
          <QuotaPercentChip
            window={win5h}
            displayMode={displayMode}
            isNonFresh={acctStatus.isNonFresh}
            nowMs={nowMs}
            bold
          />
          {win7d && (
            <QuotaPercentChip
              window={win7d}
              displayMode={displayMode}
              isNonFresh={acctStatus.isNonFresh}
              nowMs={nowMs}
              prefix="· "
            />
          )}
          <ResetTimeDisplay
            resetsAt={win5h.resetsAt}
            windowKind={win5h.windowKind}
            nowMs={nowMs}
            variant="inline"
            compactMode={compactResetMode}
            onToggleCompactMode={onToggleCompactResetMode}
            staleContext={staleCtx}
          />
        </>
      ) : (
        <span className="text-slate-500">--%</span>
      )}
    </div>
  );
}
