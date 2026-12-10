import pricingCatalog from "../../../../shared/pricing.json";
import { IPC_LIMITS } from "../types/ipc.generated";

/**
 * Single source of truth for Windows frontend timing, currency, and widget limits (X2 / WK-3).
 * Backend-enforced values are imported directly from `IPC_LIMITS` (generated from Rust consts)
 * so Rust and TypeScript can never drift.
 */
export const MANUAL_REFRESH_COOLDOWN_SECONDS =
  IPC_LIMITS.MANUAL_REFRESH_COOLDOWN_SECONDS;
export const CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECONDS =
  IPC_LIMITS.CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECONDS;

export const DEFAULT_POLLING_INTERVAL_SECONDS =
  IPC_LIMITS.DEFAULT_POLLING_INTERVAL_SECONDS;
/** Lowest selectable interval (T14.1 removed `15초`); saved lower values normalize up. */
export const MIN_POLLING_INTERVAL_SECONDS =
  IPC_LIMITS.MIN_POLLING_INTERVAL_SECONDS;
/**
 * Claude Code (`cli_oauth`) polls `/api/oauth/usage` at most every minute (T15.1, user decision).
 * Generated directly from Rust `MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS`.
 */
export const MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS =
  IPC_LIMITS.MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS;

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

export const DEFAULT_WIDGET_OPACITY = IPC_LIMITS.DEFAULT_WIDGET_OPACITY;
export const MIN_WIDGET_OPACITY = IPC_LIMITS.MIN_WIDGET_OPACITY;
export const SLIDER_MIN_WIDGET_OPACITY = 0.35;
export const MAX_WIDGET_OPACITY = IPC_LIMITS.MAX_WIDGET_OPACITY;

export const DEFAULT_WIDGET_WIDTH = IPC_LIMITS.DEFAULT_WIDGET_WIDTH;
export const DEFAULT_WIDGET_COMPACT_HEIGHT =
  IPC_LIMITS.DEFAULT_WIDGET_COMPACT_HEIGHT;
export const DEFAULT_WIDGET_EXPANDED_HEIGHT =
  IPC_LIMITS.DEFAULT_WIDGET_EXPANDED_HEIGHT;

export const WIDGET_RESIZE_GUARD_MIN_WIDTH = 200;
export const WIDGET_RESIZE_GUARD_MIN_HEIGHT = 60;
