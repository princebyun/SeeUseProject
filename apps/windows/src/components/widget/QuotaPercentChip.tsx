import { isResetPast, resolveDisplayPercentage } from "../../core";
import type { QuotaDisplayMode, QuotaWindow } from "../../types/models";

interface QuotaPercentChipProps {
  window: QuotaWindow;
  displayMode: QuotaDisplayMode;
  isNonFresh: boolean;
  nowMs: number;
  bold?: boolean;
  prefix?: string;
}

export function QuotaPercentChip({
  window,
  displayMode,
  isNonFresh,
  nowMs,
  bold = false,
  prefix,
}: QuotaPercentChipProps) {
  const display = resolveDisplayPercentage(window.usedPercent, displayMode);
  const stalePast = isNonFresh && isResetPast(window.resetsAt, nowMs);
  return (
    <span
      className={`${bold ? "font-bold " : ""}tabular-nums ${
        stalePast ? "text-slate-400" : display.threshold.textClass
      }`}
    >
      {prefix}
      {window.shortLabel} {display.formattedPercent}
    </span>
  );
}
