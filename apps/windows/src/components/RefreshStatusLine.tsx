import { useEffect, useRef, useState } from "react";
import {
  formatEffectiveInterval,
  formatLastRefreshed,
  formatNextCheck,
  formatRefreshedAgo,
  MIN_REMOTE_CLAUDE_POLLING_INTERVAL_SECONDS,
} from "../core";
import type { AccountPollStatus, PollState } from "../types/models";

const PULSE_DURATION_MS = 1500;

const DOT_CLASS: Record<PollState, string> = {
  scheduled: "bg-emerald-400",
  backoff: "bg-amber-400",
  paused: "bg-slate-500",
};

/** Re-renders every second so the "N초 전 / N초 후" texts stay live without touching parents. */
export function useSecondTicker(intervalMs = 1000): number {
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), intervalMs);
    return () => window.clearInterval(timer);
  }, [intervalMs]);
  return nowMs;
}

/**
 * Briefly returns `true` whenever `lastAttemptAt` changes after the first render,
 * so each automatic/manual check is visible even when quota values stay the same.
 */
export function usePulseOnChange(lastAttemptAt: string | null | undefined): boolean {
  const previous = useRef(lastAttemptAt);
  const [pulsing, setPulsing] = useState(false);

  useEffect(() => {
    if (previous.current === lastAttemptAt) return;
    previous.current = lastAttemptAt;
    if (!lastAttemptAt) return;
    setPulsing(true);
    const timer = window.setTimeout(() => setPulsing(false), PULSE_DURATION_MS);
    return () => window.clearTimeout(timer);
  }, [lastAttemptAt]);

  return pulsing;
}

/** Tooltip lines shared by the widget badge and compact rows (§7.1 + §7.2). */
export function buildRefreshTooltip(
  fetchedAt: string | null | undefined,
  pollStatus: AccountPollStatus | undefined,
  nowMs: number,
  timeZone?: string,
): string[] {
  return [
    formatLastRefreshed(fetchedAt, nowMs, timeZone),
    pollStatus ? formatNextCheck(pollStatus, nowMs, timeZone) : null,
    pollStatus && pollStatus.pollState !== "paused"
      ? formatEffectiveInterval(pollStatus)
      : null,
  ].filter((line): line is string => Boolean(line));
}

interface RefreshAgoBadgeProps {
  accountId: string;
  fetchedAt?: string | null;
  pollStatus?: AccountPollStatus;
  timeZone?: string;
}

/** Compact live "● 12초 전 갱신" badge for the floating widget's expanded cards. */
export function RefreshAgoBadge({
  accountId,
  fetchedAt,
  pollStatus,
  timeZone,
}: RefreshAgoBadgeProps) {
  const nowMs = useSecondTicker();
  const pulsing = usePulseOnChange(pollStatus?.lastAttemptAt);
  const refreshedText = formatRefreshedAgo(fetchedAt, nowMs, timeZone);
  if (!refreshedText) return null;
  const pollState: PollState = pollStatus?.pollState ?? "scheduled";

  return (
    <span
      data-testid={`widget-refresh-${accountId}`}
      title={buildRefreshTooltip(fetchedAt, pollStatus, nowMs, timeZone).join("\n")}
      className="inline-flex items-center gap-1 text-[10px] tabular-nums text-slate-500"
    >
      <span className="relative inline-flex h-1.5 w-1.5">
        {pulsing && (
          <span
            className={`absolute inline-flex h-full w-full animate-ping rounded-full opacity-75 ${DOT_CLASS[pollState]}`}
          />
        )}
        <span
          className={`relative inline-flex h-1.5 w-1.5 rounded-full ${DOT_CLASS[pollState]}`}
        />
      </span>
      {refreshedText}
    </span>
  );
}

interface RefreshStatusLineProps {
  accountId: string;
  fetchedAt?: string | null;
  pollStatus?: AccountPollStatus;
  timeZone?: string;
}

/** Windows dashboard card footer per UI_DATA_SPEC.md §7.2. */
export function RefreshStatusLine({
  accountId,
  fetchedAt,
  pollStatus,
  timeZone,
}: RefreshStatusLineProps) {
  const nowMs = useSecondTicker();
  const pulsing = usePulseOnChange(pollStatus?.lastAttemptAt);

  const refreshedText = formatRefreshedAgo(fetchedAt, nowMs, timeZone);
  const nextText = pollStatus ? formatNextCheck(pollStatus, nowMs, timeZone) : null;
  const intervalText = pollStatus ? formatEffectiveInterval(pollStatus) : null;

  if (!refreshedText && !nextText) return null;

  const pollState: PollState = pollStatus?.pollState ?? "scheduled";
  const tooltipLines = [
    formatLastRefreshed(fetchedAt, nowMs, timeZone),
    pollStatus?.intervalFloorApplied
      ? `선택한 ${pollStatus.configuredIntervalSeconds}초 대신 ${pollStatus.effectiveIntervalSeconds}초마다 조회합니다 (Claude 원격 조회는 최소 ${MIN_REMOTE_CLAUDE_POLLING_INTERVAL_SECONDS}초)`
      : null,
  ].filter(Boolean);

  return (
    <div
      data-testid={`refresh-status-${accountId}`}
      title={tooltipLines.join("\n") || undefined}
      className="mt-3.5 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 border-t border-slate-800/80 pt-2.5 text-[11px] text-slate-500"
    >
      <span className="relative mr-0.5 inline-flex h-2 w-2">
        {pulsing && (
          <span
            data-testid={`refresh-pulse-${accountId}`}
            className={`absolute inline-flex h-full w-full animate-ping rounded-full opacity-75 ${DOT_CLASS[pollState]}`}
          />
        )}
        <span
          className={`relative inline-flex h-2 w-2 rounded-full ${DOT_CLASS[pollState]}`}
        />
      </span>
      {refreshedText && <span>{refreshedText}</span>}
      {nextText && (
        <>
          {refreshedText && <span className="text-slate-700">·</span>}
          <span
            className={
              pollState === "backoff"
                ? "text-amber-400/90"
                : pollState === "paused"
                  ? "text-slate-500"
                  : "tabular-nums text-slate-400"
            }
          >
            {nextText}
          </span>
        </>
      )}
      {intervalText && pollState !== "paused" && (
        <>
          <span className="text-slate-700">·</span>
          <span
            className={pollStatus?.intervalFloorApplied ? "text-sky-400/90" : undefined}
          >
            {intervalText}
          </span>
        </>
      )}
    </div>
  );
}
