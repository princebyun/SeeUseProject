import type {
  AccountPollStatus,
  AccountQuotaSnapshot,
  ProviderAccount,
  RefreshReport,
  RefreshSkipReason,
  SkippedRefresh,
} from "../types/models";
import {
  formatShortLocalTime,
  parseIsoEpochMs,
  toEpochMs,
} from "./resetFormatter";
import { MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS } from "./settingsLimits";

/**
 * Refresh status formatting per UI_DATA_SPEC.md §7 (Phase 13): lets users see that
 * automatic refresh runs at the chosen interval even when quota values do not change.
 */

/**
 * Returns a snapshot's `fetchedAt` only if a fetch actually succeeded (`UI_DATA_SPEC.md` §7.1, RS-2).
 * Suppresses never-succeeded `stale_empty` snapshots (including legacy persisted ones with a timestamp).
 */
export function resolveEffectiveFetchedAt(
  snapshot:
    | Pick<AccountQuotaSnapshot, "fetchedAt" | "isStale" | "windows">
    | null
    | undefined,
): string | null {
  if (!snapshot || !snapshot.fetchedAt) return null;
  if (snapshot.isStale && snapshot.windows.length === 0) return null;
  return snapshot.fetchedAt;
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
  const fetchedMs = parseIsoEpochMs(fetchedAt);
  if (fetchedMs === null) return null;
  const nowMs = toEpochMs(nowInput);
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
  const nextMs = parseIsoEpochMs(status.nextPollAt);
  if (nextMs === null) return null;

  if (status.pollState === "backoff") {
    return `${formatShortLocalTime(status.nextPollAt, nowInput, timeZone)} 재시도 대기`;
  }

  const remainingSec = Math.ceil((nextMs - toEpochMs(nowInput)) / 1000);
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

/** `true` for Claude Code read-only connections (`/api/oauth/usage`, strict rate limit, T14.2). */
export function isClaudeCodeConnection(
  account: Pick<ProviderAccount, "provider" | "authMethod">,
): boolean {
  return account.provider === "claude" && account.authMethod === "cli_oauth";
}

/** §7.2.3 tooltip: why this account polls less often than the selected interval. */
export function formatIntervalFloorReason(
  status: Pick<
    AccountPollStatus,
    "configuredIntervalSeconds" | "effectiveIntervalSeconds" | "intervalFloorApplied"
  >,
): string | null {
  if (!status.intervalFloorApplied) return null;
  return `선택한 ${formatIntervalLabel(status.configuredIntervalSeconds)} 대신 ${formatIntervalLabel(status.effectiveIntervalSeconds)}마다 조회합니다 (요청 제한(429) 보호를 위한 최소 간격)`;
}

/** §7.2.5: selector hints such as `Claude Code 최소 1분` (deduplicated, paused accounts skipped). */
export function describeIntervalFloors(
  accounts: ReadonlyArray<Pick<ProviderAccount, "accountId" | "provider" | "authMethod">>,
  pollStatuses: Readonly<Record<string, AccountPollStatus>>,
): string[] {
  const hints = new Set<string>();
  for (const account of accounts) {
    const status = pollStatuses[account.accountId];
    if (!status?.intervalFloorApplied || status.pollState === "paused") continue;
    const source = isClaudeCodeConnection(account)
      ? "Claude Code"
      : account.provider === "claude"
        ? "Claude"
        : "Gemini";
    hints.add(`${source} 최소 ${formatIntervalLabel(status.effectiveIntervalSeconds)}`);
  }
  return [...hints];
}

/** §7.2.6: refresh button tooltip, e.g. `이 계정 즉시 새로고침 (1분 쿨다운)`. */
export function formatManualRefreshHint(cooldownSeconds: number): string {
  return `이 계정 즉시 새로고침 (${formatIntervalLabel(cooldownSeconds)} 쿨다운)`;
}

const SKIP_REASON_TEXT: Record<RefreshSkipReason, string> = {
  rate_limited: "요청 제한 중",
  cooldown: "방금 조회함",
  in_progress: "이미 조회하는 중",
};

function formatSkippedRefresh(
  { reason, retryAt }: SkippedRefresh,
  nowMs: number,
  timeZone?: string,
): string {
  const text = SKIP_REASON_TEXT[reason];
  const retryMs = parseIsoEpochMs(retryAt);
  if (retryMs === null) return text;
  const wait =
    reason === "cooldown"
      ? `${formatIntervalLabel(Math.max(1, Math.ceil((retryMs - nowMs) / 1000)))} 뒤`
      : `${formatShortLocalTime(retryAt, nowMs, timeZone)} 이후`;
  return `${text} · ${wait} 가능`;
}

/** §7.2.8: which accounts a refresh by the user left out and why; `null` when it asked them all. */
export function formatSkippedRefreshes(
  { state, skipped }: RefreshReport,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string | null {
  if (skipped.length === 0) return null;
  const nowMs = toEpochMs(nowInput);
  const items = skipped.map((skip) => {
    const account = state.accounts.find((a) => a.accountId === skip.accountId);
    const reason = formatSkippedRefresh(skip, nowMs, timeZone);
    return account ? `${account.alias} (${reason})` : reason;
  });
  return `새로고침을 건너뛰었습니다: ${items.join(", ")}`;
}

/** §7.2.7: extra line under the `429` banner of Claude Code connections. */
export const CLAUDE_CODE_RATE_LIMIT_TIP = `Claude Code 연결은 요청 제한이 엄격해 최소 ${formatIntervalLabel(MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS)} 간격으로 조회합니다. 더 자주 갱신하려면 계정 관리 → Claude 내장 WebView 로그인(claude.ai)으로 연결해 보세요.`;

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
