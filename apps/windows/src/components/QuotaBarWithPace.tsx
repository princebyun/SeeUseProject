import {
  calculateExhaustionForecast,
  calculatePace,
  isResetPast,
  PACE_VERDICT_STYLES,
  resolveDisplayPercentage,
  type StaleContext,
} from "../core";
import type {
  CompactResetMode,
  QuotaDisplayMode,
  QuotaWindow,
} from "../types/models";
import { ResetTimeDisplay } from "./ResetTimeDisplay";

interface QuotaBarWithPaceProps {
  window: QuotaWindow;
  displayMode: QuotaDisplayMode;
  nowMs: number;
  compact?: boolean;
  compactResetMode?: CompactResetMode;
  onToggleCompactResetMode?: () => void;
  timeZone?: string;
  /** User setting (UI_DATA_SPEC.md §4.3); `false` hides tick, verdict badge & elapsed %. */
  showPaceMarker?: boolean;
  staleContext?: StaleContext;
}

export function QuotaBarWithPace({
  window,
  displayMode,
  nowMs,
  compact = false,
  compactResetMode = "datetime",
  onToggleCompactResetMode,
  timeZone,
  showPaceMarker = true,
  staleContext,
}: QuotaBarWithPaceProps) {
  const pct = resolveDisplayPercentage(
    window.usedPercent,
    displayMode,
    compact ? 0 : 1,
  );
  const isStalePastReset = Boolean(
    staleContext?.isStale && isResetPast(window.resetsAt, nowMs),
  );
  const pace = calculatePace(window, nowMs, displayMode);
  const showPace = !isStalePastReset && showPaceMarker && pace.showPaceMarker;
  const forecast = showPace
    ? calculateExhaustionForecast(window, nowMs, timeZone)
    : null;

  const extraCreditBadge =
    window.windowKind === "monthly_extra" &&
    window.extraCreditsUsedUsd != null &&
    window.extraCreditsLimitUsd != null
      ? `$${window.extraCreditsUsedUsd.toFixed(2)} / $${window.extraCreditsLimitUsd.toFixed(2)}`
      : null;

  return (
    <div className={compact ? "space-y-1" : "space-y-1.5"}>
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 min-w-0">
          <span
            className={
              compact
                ? `truncate text-xs font-medium ${isStalePastReset ? "text-slate-400" : "text-slate-200"}`
                : `truncate text-sm font-medium ${isStalePastReset ? "text-slate-400" : "text-slate-100"}`
            }
          >
            {compact ? window.shortLabel : window.label}
          </span>
          {!compact && showPace && (
            <span
              className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${PACE_VERDICT_STYLES[pace.verdict].badgeClass}`}
            >
              {pace.verdictLabelKo}
            </span>
          )}
          {extraCreditBadge && (
            <span className="text-[11px] tabular-nums text-slate-400">
              ({extraCreditBadge})
            </span>
          )}
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {compact && (
            <ResetTimeDisplay
              resetsAt={window.resetsAt}
              windowKind={window.windowKind}
              nowMs={nowMs}
              compact
              compactMode={compactResetMode}
              onToggleCompactMode={onToggleCompactResetMode}
              timeZone={timeZone}
              staleContext={staleContext}
            />
          )}
          {isStalePastReset ? (
            <span
              data-testid={`stale-last-value-${window.windowId}`}
              className={`tabular-nums text-slate-400 ${compact ? "text-[11px]" : "text-xs"}`}
            >
              {compact
                ? `마지막 ${pct.formattedPercent}`
                : `마지막 값 ${pct.formattedWithVerb}`}
            </span>
          ) : (
            <span
              className={`font-semibold tabular-nums ${
                compact ? "text-xs" : "text-sm"
              } ${pct.threshold.textClass}`}
            >
              {compact ? pct.formattedPercent : pct.formattedWithVerb}
            </span>
          )}
        </div>
      </div>

      {/* Progress Bar + Usage.day Pace Marker Tick */}
      <div
        className={`relative w-full overflow-visible rounded-full bg-slate-800/90 ${
          compact ? "h-2" : "h-2.5"
        }`}
      >
        <div
          data-testid={`quota-bar-fill-${window.windowId}`}
          className={`h-full rounded-full transition-all duration-300 ${
            isStalePastReset ? "bg-slate-600/60" : pct.threshold.bgBarClass
          }`}
          style={{ width: `${pct.barFillPercent}%` }}
        />

        {showPace && (
          <div
            data-testid={`pace-marker-${window.windowId}`}
            title={`주기 경과율 ${Math.round(pace.elapsedPercent)}% (${pace.verdictLabelKo})`}
            style={{ left: `${pace.markerPositionPercent}%` }}
            className={`pointer-events-none absolute -top-1 -bottom-1 w-0.5 -translate-x-1/2 rounded-full shadow ${PACE_VERDICT_STYLES[pace.verdict].tickClass}`}
          />
        )}
      </div>

      {!compact && (
        <div className="flex items-center justify-between text-xs">
          <ResetTimeDisplay
            resetsAt={window.resetsAt}
            windowKind={window.windowKind}
            nowMs={nowMs}
            timeZone={timeZone}
            staleContext={staleContext}
          />
          {showPace && (
            <span className="text-[11px] tabular-nums text-slate-500">
              시간 경과 {Math.round(pace.elapsedPercent)}%
            </span>
          )}
        </div>
      )}

      {forecast && (
        <div
          data-testid={
            compact
              ? `exhaustion-forecast-compact-${window.windowId}`
              : `exhaustion-forecast-${window.windowId}`
          }
          title={forecast.labelKo}
          className={
            compact
              ? "truncate text-[10px] tabular-nums text-amber-300/90"
              : "text-[11px] tabular-nums text-amber-300/90"
          }
        >
          {compact ? forecast.compactLabelKo : forecast.labelKo}
        </div>
      )}
    </div>
  );
}
