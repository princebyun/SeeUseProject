import type { AccountPollStatus } from "../types/models";
import { formatShortLocalTime } from "./resetFormatter";

/**
 * Refresh status formatting per UI_DATA_SPEC.md §7 (Phase 13): lets users see that
 * automatic refresh runs at the chosen interval even when quota values do not change.
 */

function toMs(input: Date | number | string): number {
  return typeof input === "number"
    ? input
    : typeof input === "string"
      ? Date.parse(input)
      : input.getTime();
}

/** §7.1: "마지막 갱신 14:32" / "마지막 갱신 12/08 23:50" (null when unknown). */
export function formatLastRefreshed(
  fetchedAt: string | null | undefined,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string | null {
  const shortTime = formatShortLocalTime(fetchedAt, nowInput, timeZone);
  return shortTime ? `마지막 갱신 ${shortTime}` : null;
}

/** §7.2.1: "방금 갱신" / "12초 전 갱신" / "5분 전 갱신" / "3시간 전 갱신" / "12/08 23:50 갱신". */
export function formatRefreshedAgo(
  fetchedAt: string | null | undefined,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string | null {
  if (!fetchedAt) return null;
  const fetchedMs = Date.parse(fetchedAt);
  if (Number.isNaN(fetchedMs)) return null;
  const nowMs = toMs(nowInput);
  const elapsedSec = Math.max(0, Math.floor((nowMs - fetchedMs) / 1000));

  if (elapsedSec < 10) return "방금 갱신";
  if (elapsedSec < 60) return `${elapsedSec}초 전 갱신`;
  if (elapsedSec < 3600) return `${Math.floor(elapsedSec / 60)}분 전 갱신`;
  if (elapsedSec < 86_400) return `${Math.floor(elapsedSec / 3600)}시간 전 갱신`;
  return `${formatShortLocalTime(fetchedAt, nowInput, timeZone)} 갱신`;
}

/** §7.2.3: 30 → "30초", 60 → "1분", 180 → "3분", 90 → "1분 30초". */
export function formatIntervalLabel(seconds: number): string {
  const total = Math.max(0, Math.round(seconds));
  if (total < 60) return `${total}초`;
  const minutes = Math.floor(total / 60);
  const rest = total % 60;
  return rest === 0 ? `${minutes}분` : `${minutes}분 ${rest}초`;
}

/** §7.2.2: next automatic check text for one account. */
export function formatNextCheck(
  status: Pick<AccountPollStatus, "pollState" | "nextPollAt">,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string | null {
  if (status.pollState === "paused") return "자동 갱신 중지";
  if (!status.nextPollAt) return null;
  const nextMs = Date.parse(status.nextPollAt);
  if (Number.isNaN(nextMs)) return null;

  if (status.pollState === "backoff") {
    return `${formatShortLocalTime(status.nextPollAt, nowInput, timeZone)} 재시도 대기`;
  }

  const remainingSec = Math.ceil((nextMs - toMs(nowInput)) / 1000);
  if (remainingSec <= 0) return "확인 중…";
  if (remainingSec < 60) return `다음 확인 ${remainingSec}초 후`;
  const minutes = Math.floor(remainingSec / 60);
  const rest = remainingSec % 60;
  return rest === 0
    ? `다음 확인 ${minutes}분 후`
    : `다음 확인 ${minutes}분 ${rest}초 후`;
}

/** §7.2.3: "30초 주기" or "30초 주기(최소)" when a floor raised the selected interval. */
export function formatEffectiveInterval(
  status: Pick<
    AccountPollStatus,
    "effectiveIntervalSeconds" | "intervalFloorApplied"
  >,
): string {
  const base = `${formatIntervalLabel(status.effectiveIntervalSeconds)} 주기`;
  return status.intervalFloorApplied ? `${base}(최소)` : base;
}

/** Converts the `get_poll_status` list into a lookup keyed by `accountId`. */
export function indexPollStatuses(
  statuses: ReadonlyArray<AccountPollStatus>,
): Record<string, AccountPollStatus> {
  const map: Record<string, AccountPollStatus> = {};
  for (const status of statuses) {
    map[status.accountId] = status;
  }
  return map;
}
