import { RefreshCw } from "lucide-react";
import {
  formatKrw,
  formatRoi,
  formatUsd,
  MAX_WIDGET_OPACITY,
  SLIDER_MIN_WIDGET_OPACITY,
} from "../../core";
import type { PeriodCostSummary, QuotaDisplayMode } from "../../types/models";

interface WidgetExpandedFooterProps {
  currentMonthLabel: string;
  currentMonthSummary: PeriodCostSummary | undefined;
  currentMonthRoi: number | null;
  opacity: number;
  quotaDisplayMode: QuotaDisplayMode;
  isRefreshing: boolean;
  disabled: boolean;
  onChangeOpacity: (next: number) => void;
  onToggleQuotaDisplayMode: () => void;
  onRefreshAll: () => void;
}

export function WidgetExpandedFooter({
  currentMonthLabel,
  currentMonthSummary,
  currentMonthRoi,
  opacity,
  quotaDisplayMode,
  isRefreshing,
  disabled,
  onChangeOpacity,
  onToggleQuotaDisplayMode,
  onRefreshAll,
}: WidgetExpandedFooterProps) {
  return (
    <div className="mt-2 space-y-1.5 border-t border-slate-800/90 pt-2 text-[11px]">
      <div className="flex items-center justify-between text-slate-300">
        <span>
          {currentMonthLabel} 누적 API 환산:{" "}
          <strong className="text-white">
            {currentMonthSummary ? formatUsd(currentMonthSummary.costUsd) : "—"}
          </strong>
          {currentMonthSummary && ` (${formatKrw(currentMonthSummary.costKrw)})`}
        </span>
        {currentMonthRoi != null && (
          <span className="font-semibold text-emerald-400">
            ROI {formatRoi(currentMonthRoi)}
          </span>
        )}
      </div>

      <div className="flex items-center justify-between gap-2">
        <label className="flex flex-1 items-center gap-1.5 text-[10px] text-slate-400">
          <span>투명도</span>
          <input
            type="range"
            min={SLIDER_MIN_WIDGET_OPACITY}
            max={MAX_WIDGET_OPACITY}
            step="0.05"
            value={opacity}
            disabled={disabled}
            onChange={(e) => onChangeOpacity(Number(e.target.value))}
            className="h-1 flex-1 accent-emerald-400"
          />
          <span className="w-7 tabular-nums">{Math.round(opacity * 100)}%</span>
        </label>

        <button
          type="button"
          onClick={onToggleQuotaDisplayMode}
          disabled={disabled}
          className="rounded border border-slate-700 bg-slate-900 px-2 py-0.5 text-[10px] text-slate-200 hover:bg-slate-800"
        >
          {quotaDisplayMode === "used" ? "사용%" : "남은%"}
        </button>

        <button
          type="button"
          onClick={onRefreshAll}
          disabled={isRefreshing}
          className="rounded border border-slate-700 bg-slate-900 p-1 text-slate-300 hover:bg-slate-800"
        >
          <RefreshCw
            className={`h-3 w-3 ${isRefreshing ? "animate-spin" : ""}`}
          />
        </button>
      </div>
    </div>
  );
}
