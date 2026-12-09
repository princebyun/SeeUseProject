import pricingCatalog from "../../../../shared/pricing.json";

/** Single source of truth for Windows frontend timing, currency, and widget limits (X2). */
export const MANUAL_REFRESH_COOLDOWN_SECONDS = 5;

export const DEFAULT_POLLING_INTERVAL_SECONDS = 30;
/** Lowest selectable interval (T14.1 removed `15초`); saved lower values normalize up. */
export const MIN_POLLING_INTERVAL_SECONDS = 30;
/**
 * Claude Code (`cli_oauth`) polls `/api/oauth/usage` at most every minute (T15.1, user decision).
 * Mirrors the Rust `MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS`; per-account values arrive via
 * `AccountPollStatus`.
 */
export const MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS = 60;

export const POLLING_INTERVAL_OPTIONS: ReadonlyArray<{
  seconds: number;
  label: string;
}> = [
  { seconds: 30, label: "30초" },
  { seconds: 60, label: "60초" },
  { seconds: 180, label: "3분" },
];

export const DEFAULT_USD_TO_KRW_RATE: number =
  pricingCatalog.currencyDefaults.usdToKrw;
export const MIN_USD_TO_KRW_RATE = 100;

export const DEFAULT_WIDGET_OPACITY = 0.92;
export const MIN_WIDGET_OPACITY = 0.25;
export const SLIDER_MIN_WIDGET_OPACITY = 0.35;
export const MAX_WIDGET_OPACITY = 1.0;

export const DEFAULT_WIDGET_WIDTH = 392;
export const DEFAULT_WIDGET_COMPACT_HEIGHT = 96;
export const DEFAULT_WIDGET_EXPANDED_HEIGHT = 356;

export const WIDGET_RESIZE_GUARD_MIN_WIDTH = 200;
export const WIDGET_RESIZE_GUARD_MIN_HEIGHT = 60;
