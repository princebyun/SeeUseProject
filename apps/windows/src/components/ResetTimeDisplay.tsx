import { Clock } from "lucide-react";
import {
  formatResetCompact,
  formatResetFull,
  formatStalePastResetLabel,
  isResetPast,
  type StaleContext,
} from "../core";
import type { CompactResetMode, WindowKind } from "../types/models";

interface ResetTimeDisplayProps {
  resetsAt?: string | null;
  windowKind: WindowKind;
  nowMs: number;
  compact?: boolean;
  compactMode?: CompactResetMode;
  onToggleCompactMode?: () => void;
  timeZone?: string;
  staleContext?: StaleContext;
}

export function ResetTimeDisplay({
  resetsAt,
  windowKind,
  nowMs,
  compact = false,
  compactMode = "datetime",
  onToggleCompactMode,
  timeZone,
  staleContext,
}: ResetTimeDisplayProps) {
  if (!resetsAt) {
    return <span className="text-[11px] text-slate-500">리셋 미정</span>;
  }

  const stalePast = Boolean(staleContext?.isStale && isResetPast(resetsAt, nowMs));
  if (stalePast && staleContext) {
    const fullLabel = formatStalePastResetLabel(staleContext, nowMs, timeZone);
    if (compact) {
      return (
        <span
          title={fullLabel}
          className="inline-flex items-center gap-1 rounded px-1 py-0.5 text-[11px] text-amber-300/90"
        >
          <Clock className="h-3 w-3 text-amber-400/80" />
          <span>리셋 지남</span>
        </span>
      );
    }
    return (
      <span className="inline-flex items-center gap-1 text-xs text-amber-300/90">
        <Clock className="h-3.5 w-3.5 text-amber-400/80" />
        <span>{fullLabel}</span>
      </span>
    );
  }

  if (compact) {
    const label = formatResetCompact(
      resetsAt,
      windowKind,
      compactMode,
      nowMs,
      timeZone,
    );
    return (
      <button
        type="button"
        onClick={onToggleCompactMode}
        title="클릭하여 날짜·시각 ↔ 남은 카운트다운 전환"
        className="inline-flex items-center gap-1 rounded px-1 py-0.5 text-[11px] tabular-nums text-slate-300 transition hover:bg-slate-800/80 hover:text-white"
      >
        <Clock className="h-3 w-3 text-slate-500" />
        <span>{label}</span>
      </button>
    );
  }

  const fullText = formatResetFull(resetsAt, windowKind, nowMs, timeZone);
  return (
    <span className="inline-flex items-center gap-1 text-xs tabular-nums text-slate-400">
      <Clock className="h-3.5 w-3.5 text-slate-500" />
      <span>{fullText}</span>
    </span>
  );
}
