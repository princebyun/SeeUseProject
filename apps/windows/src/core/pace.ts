import type {
  PaceVerdict,
  QuotaDisplayMode,
  QuotaWindow,
} from "../types/models";
import { clampPercent } from "./thresholds";

export interface PaceInfo {
  showPaceMarker: boolean;
  elapsedPercent: number;
  markerPositionPercent: number;
  paceDelta: number;
  verdict: PaceVerdict;
  verdictLabelKo: string;
}

export const HIDDEN_PACE: PaceInfo = Object.freeze({
  showPaceMarker: false,
  elapsedPercent: 0,
  markerPositionPercent: 0,
  paceDelta: 0,
  verdict: "on_pace",
  verdictLabelKo: "적정 속도",
});

export const PACE_VERDICT_STYLES: Record<
  PaceVerdict,
  { badgeClass: string; tickClass: string }
> = {
  over_pace: {
    badgeClass: "bg-amber-500/15 text-amber-300",
    tickClass: "bg-amber-300 ring-1 ring-amber-950",
  },
  under_pace: {
    badgeClass: "bg-emerald-500/15 text-emerald-300",
    tickClass: "bg-white/90 ring-1 ring-slate-950",
  },
  on_pace: {
    badgeClass: "bg-slate-800 text-slate-400",
    tickClass: "bg-white/90 ring-1 ring-slate-950",
  },
};

export function getDefaultCycleSeconds(
  windowKind: QuotaWindow["windowKind"],
): number | null {
  switch (windowKind) {
    case "rolling_5h":
      return 18_000;
    case "daily_24h":
      return 86_400;
    case "weekly_7d":
      return 604_800;
    case "monthly_extra":
      return 2_592_000;
    case "unknown":
      return null;
  }
}

/**
 * Calculates the Usage.day-style Pace Marker position and burn-rate verdict
 * per UI_DATA_SPEC.md Section 4.
 */
export function calculatePace(
  window: Pick<
    QuotaWindow,
    "windowKind" | "cycleDurationSeconds" | "usedPercent" | "resetsAt"
  >,
  nowEpochMs: number = Date.now(),
  displayMode: QuotaDisplayMode = "used",
): PaceInfo {
  if (
    !window.resetsAt ||
    window.windowKind === "monthly_extra" ||
    window.windowKind === "unknown"
  ) {
    return HIDDEN_PACE;
  }

  const resetMs = Date.parse(window.resetsAt);
  if (Number.isNaN(resetMs)) {
    return HIDDEN_PACE;
  }

  const cycleSec =
    window.cycleDurationSeconds != null && window.cycleDurationSeconds > 0
      ? window.cycleDurationSeconds
      : getDefaultCycleSeconds(window.windowKind);
  if (cycleSec == null || cycleSec <= 0) {
    return HIDDEN_PACE;
  }
  const cycleMs = cycleSec * 1000;
  const rawRemainingMs = resetMs - nowEpochMs;

  if (rawRemainingMs <= 0 && window.usedPercent <= 0) {
    return HIDDEN_PACE;
  }

  const remainingMs = Math.min(cycleMs, Math.max(0, rawRemainingMs));
  const elapsedMs = cycleMs - remainingMs;
  const elapsedPercent = clampPercent((elapsedMs / cycleMs) * 100);
  const usedPercent = clampPercent(window.usedPercent);
  const markerPositionPercent =
    displayMode === "used"
      ? elapsedPercent
      : clampPercent(100 - elapsedPercent);
  const paceDelta = usedPercent - elapsedPercent;

  let verdict: PaceVerdict;
  let verdictLabelKo: string;
  if (paceDelta <= -5) {
    verdict = "under_pace";
    verdictLabelKo = "안정적 여유";
  } else if (paceDelta <= 10) {
    verdict = "on_pace";
    verdictLabelKo = "적정 속도";
  } else {
    verdict = "over_pace";
    verdictLabelKo = "소진 빠름";
  }

  return {
    showPaceMarker: true,
    elapsedPercent,
    markerPositionPercent,
    paceDelta,
    verdict,
    verdictLabelKo,
  };
}
