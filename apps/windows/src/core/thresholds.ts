import type { QuotaDisplayMode, ThresholdLevel } from "../types/models";

export interface ThresholdStyle {
  level: ThresholdLevel;
  labelKo: string;
  hexDark: string;
  hexLight: string;
  textClass: string;
  bgBarClass: string;
  badgeClass: string;
  borderClass: string;
}

export function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(100, Math.max(0, value));
}

/**
 * Evaluates threshold strictly against `usedPercent` per UI_DATA_SPEC.md Section 5:
 * - < 70% -> "normal" (안정)
 * - 70% .. < 85% -> "warning" (주의)
 * - >= 85% -> "critical" (경고)
 */
export function evaluateThreshold(usedPercent: number): ThresholdLevel {
  const clamped = clampPercent(usedPercent);
  if (clamped >= 85) return "critical";
  if (clamped >= 70) return "warning";
  return "normal";
}

export function getThresholdStyle(usedPercent: number): ThresholdStyle {
  const level = evaluateThreshold(usedPercent);
  switch (level) {
    case "critical":
      return {
        level,
        labelKo: "경고",
        hexDark: "#EF4444",
        hexLight: "#DC2626",
        textClass: "text-rose-400",
        bgBarClass: "bg-rose-500",
        badgeClass: "bg-rose-500/15 text-rose-400 border-rose-500/30",
        borderClass: "border-rose-500/40",
      };
    case "warning":
      return {
        level,
        labelKo: "주의",
        hexDark: "#F59E0B",
        hexLight: "#D97706",
        textClass: "text-amber-400",
        bgBarClass: "bg-amber-500",
        badgeClass: "bg-amber-500/15 text-amber-400 border-amber-500/30",
        borderClass: "border-amber-500/40",
      };
    case "normal":
    default:
      return {
        level: "normal",
        labelKo: "안정",
        hexDark: "#10B981",
        hexLight: "#059669",
        textClass: "text-emerald-400",
        bgBarClass: "bg-emerald-500",
        badgeClass: "bg-emerald-500/15 text-emerald-400 border-emerald-500/30",
        borderClass: "border-slate-800",
      };
  }
}

export interface DisplayPercentageResult {
  numericPercent: number;
  roundedPercent: number;
  formattedPercent: string;
  formattedWithVerb: string;
  barFillPercent: number;
  threshold: ThresholdStyle;
}

/**
 * Computes display percentage and bar fill according to global `used` <-> `remaining` toggle,
 * while ALWAYS anchoring color threshold to `usedPercent`.
 */
export function resolveDisplayPercentage(
  usedPercent: number,
  mode: QuotaDisplayMode,
  decimals = 0,
): DisplayPercentageResult {
  const clampedUsed = clampPercent(usedPercent);
  const clampedRemaining = clampPercent(100 - clampedUsed);
  const target = mode === "used" ? clampedUsed : clampedRemaining;
  const rounded = Math.round(target);
  const numText =
    decimals > 0 ? target.toFixed(decimals).replace(/\.0$/, "") : `${rounded}`;
  const suffixVerb = mode === "used" ? "사용" : "남음";

  return {
    numericPercent: target,
    roundedPercent: rounded,
    formattedPercent: `${numText}%`,
    formattedWithVerb: `${numText}% ${suffixVerb}`,
    barFillPercent: target,
    threshold: getThresholdStyle(clampedUsed),
  };
}
