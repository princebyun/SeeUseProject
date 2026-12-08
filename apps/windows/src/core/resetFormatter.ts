import type {
  AuthMethod,
  AuthStatus,
  CompactResetMode,
  ProviderType,
  WindowKind,
} from "../types/models";

const WEEKDAYS_KO = ["일", "월", "화", "수", "목", "금", "토"] as const;

interface ZonedParts {
  year: number;
  month: number; // 1..12
  day: number; // 1..31
  hour24: number; // 0..23
  minute: number; // 0..59
  weekdayIndex: number; // 0(Sun)..6(Sat)
  dayOrdinal: number; // integer days since 1970-01-01 in that timezone's calendar
}

function pad2(n: number): string {
  return n < 10 ? `0${n}` : `${n}`;
}

function extractZonedParts(epochMs: number, timeZone?: string): ZonedParts {
  const date = new Date(epochMs);
  if (!timeZone) {
    const year = date.getFullYear();
    const month = date.getMonth() + 1;
    const day = date.getDate();
    const hour24 = date.getHours();
    const minute = date.getMinutes();
    const weekdayIndex = date.getDay();
    const dayOrdinal = Math.floor(Date.UTC(year, month - 1, day) / 86_400_000);
    return { year, month, day, hour24, minute, weekdayIndex, dayOrdinal };
  }

  const formatter = new Intl.DateTimeFormat("en-US", {
    timeZone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  });
  const parts = formatter.formatToParts(date);
  let year = 1970;
  let month = 1;
  let day = 1;
  let hour24 = 0;
  let minute = 0;

  for (const part of parts) {
    switch (part.type) {
      case "year":
        year = Number(part.value);
        break;
      case "month":
        month = Number(part.value);
        break;
      case "day":
        day = Number(part.value);
        break;
      case "hour":
        hour24 = Number(part.value) % 24;
        break;
      case "minute":
        minute = Number(part.value);
        break;
    }
  }

  const utcCalendarDate = new Date(Date.UTC(year, month - 1, day));
  const weekdayIndex = utcCalendarDate.getUTCDay();
  const dayOrdinal = Math.floor(utcCalendarDate.getTime() / 86_400_000);

  return { year, month, day, hour24, minute, weekdayIndex, dayOrdinal };
}

export function formatMeridiemKo(hour24: number, minute: number): string {
  const mm = pad2(minute);
  if (hour24 === 0) return `오전 12:${mm}`;
  if (hour24 < 12) return `오전 ${hour24}:${mm}`;
  if (hour24 === 12) return `오후 12:${mm}`;
  return `오후 ${hour24 - 12}:${mm}`;
}

export function formatTime24(hour24: number, minute: number): string {
  return `${pad2(hour24)}:${pad2(minute)}`;
}

export function formatDateWithDayKo(
  month: number,
  day: number,
  weekdayIndex: number,
): string {
  const dayName = WEEKDAYS_KO[weekdayIndex] ?? "일";
  return `${pad2(month)}/${pad2(day)}(${dayName})`;
}

export interface CountdownStrings {
  compact: string; // e.g., "3d 22h", "1h 42m", "28m", "<1m", "0m"
  withSuffix: string; // e.g., "3d 22h 후", "1h 42m 후", "1m 미만 후", "곧 리셋"
}

/**
 * Formats countdown duration per UI_DATA_SPEC.md Section 3.1.
 */
export function formatCountdown(diffMs: number): CountdownStrings {
  if (!Number.isFinite(diffMs) || diffMs <= 0) {
    return { compact: "0m", withSuffix: "곧 리셋" };
  }
  if (diffMs < 60_000) {
    return { compact: "<1m", withSuffix: "1m 미만 후" };
  }

  const totalMinutes = Math.floor(diffMs / 60_000);
  const days = Math.floor(totalMinutes / 1440);
  const hours = Math.floor((totalMinutes % 1440) / 60);
  const minutes = totalMinutes % 60;

  if (days >= 1) {
    const base = `${days}d ${hours}h`;
    return { compact: base, withSuffix: `${base} 후` };
  }
  if (hours >= 1) {
    const base = `${hours}h ${minutes}m`;
    return { compact: base, withSuffix: `${base} 후` };
  }
  const base = `${minutes}m`;
  return { compact: base, withSuffix: `${base} 후` };
}

function isShortTermWindow(windowKind: WindowKind): boolean {
  return (
    windowKind === "rolling_5h" ||
    windowKind === "daily_24h" ||
    windowKind === "unknown"
  );
}

/**
 * Formats full reset string per UI_DATA_SPEC.md Section 3.2:
 * - Short-term same day: "오늘 오후 4:30 (1h 42m 후)"
 * - Short-term next day: "내일 12/08(화) 오전 2:15 (4h 10m 후)"
 * - Weekly (7d) or >1 day: "12/11(금) 오전 10:00 (3d 22h 후)"
 */
export function formatResetFull(
  resetIso: string | null | undefined,
  windowKind: WindowKind,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string {
  if (!resetIso) return "리셋 시각 미정";
  const resetMs = Date.parse(resetIso);
  if (Number.isNaN(resetMs)) return "리셋 시각 미정";

  const nowMs =
    typeof nowInput === "number"
      ? nowInput
      : typeof nowInput === "string"
        ? Date.parse(nowInput)
        : nowInput.getTime();

  const nowParts = extractZonedParts(nowMs, timeZone);
  const resetParts = extractZonedParts(resetMs, timeZone);
  const dayDiff = resetParts.dayOrdinal - nowParts.dayOrdinal;

  const meridiem = formatMeridiemKo(resetParts.hour24, resetParts.minute);
  const dateWithDay = formatDateWithDayKo(
    resetParts.month,
    resetParts.day,
    resetParts.weekdayIndex,
  );
  const countdown = formatCountdown(resetMs - nowMs);

  if (isShortTermWindow(windowKind)) {
    if (dayDiff === 0) {
      return `오늘 ${meridiem} (${countdown.withSuffix})`;
    }
    if (dayDiff === 1) {
      return `내일 ${dateWithDay} ${meridiem} (${countdown.withSuffix})`;
    }
  }

  return `${dateWithDay} ${meridiem} (${countdown.withSuffix})`;
}

/**
 * Formats compact reset string for narrow widgets per UI_DATA_SPEC.md Section 3.3:
 * - mode === "datetime": "오늘 16:30" (same-day short-term) or "12/11(금) 10:00" / "12/08(화) 02:15"
 * - mode === "countdown": "3d 22h" / "1h 42m"
 */
export function formatResetCompact(
  resetIso: string | null | undefined,
  windowKind: WindowKind,
  mode: CompactResetMode,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string {
  if (!resetIso) return "-";
  const resetMs = Date.parse(resetIso);
  if (Number.isNaN(resetMs)) return "-";

  const nowMs =
    typeof nowInput === "number"
      ? nowInput
      : typeof nowInput === "string"
        ? Date.parse(nowInput)
        : nowInput.getTime();

  if (mode === "countdown") {
    return formatCountdown(resetMs - nowMs).compact;
  }

  const nowParts = extractZonedParts(nowMs, timeZone);
  const resetParts = extractZonedParts(resetMs, timeZone);
  const dayDiff = resetParts.dayOrdinal - nowParts.dayOrdinal;
  const time24 = formatTime24(resetParts.hour24, resetParts.minute);

  if (isShortTermWindow(windowKind) && dayDiff === 0) {
    return `오늘 ${time24}`;
  }

  const dateWithDay = formatDateWithDayKo(
    resetParts.month,
    resetParts.day,
    resetParts.weekdayIndex,
  );
  return `${dateWithDay} ${time24}`;
}

export interface StaleContext {
  isStale: boolean;
  authStatus: AuthStatus;
  authMethod: AuthMethod;
  provider: ProviderType;
  backoffUntil?: string | null;
  errorMessage?: string | null;
}

function toEpochMs(input: Date | number | string): number {
  return typeof input === "number"
    ? input
    : typeof input === "string"
      ? Date.parse(input)
      : input.getTime();
}

/**
 * Returns true when `resetIso` parses to a valid timestamp strictly earlier than `nowInput`.
 */
export function isResetPast(
  resetIso: string | null | undefined,
  nowInput: Date | number | string = Date.now(),
): boolean {
  if (!resetIso) return false;
  const resetMs = Date.parse(resetIso);
  if (Number.isNaN(resetMs)) return false;
  const nowMs = toEpochMs(nowInput);
  return resetMs < nowMs;
}

/**
 * Formats a concise local timestamp for staleness banners and retry notices:
 * - Same local day as `nowInput`: "HH:MM" (e.g., "08:58")
 * - Different local day: "MM/DD HH:MM" (e.g., "12/08 14:00")
 */
export function formatShortLocalTime(
  iso: string | null | undefined,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string | null {
  if (!iso) return null;
  const targetMs = Date.parse(iso);
  if (Number.isNaN(targetMs)) return null;
  const nowMs = toEpochMs(nowInput);
  const nowParts = extractZonedParts(nowMs, timeZone);
  const targetParts = extractZonedParts(targetMs, timeZone);
  const time24 = formatTime24(targetParts.hour24, targetParts.minute);
  if (targetParts.dayOrdinal === nowParts.dayOrdinal) {
    return time24;
  }
  return `${pad2(targetParts.month)}/${pad2(targetParts.day)} ${time24}`;
}

/**
 * Resolves the cause-specific user action text for a stale past-reset window (UI_DATA_SPEC.md §3.4).
 */
export function resolveStaleResetActionKo(
  ctx: StaleContext,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string {
  if (ctx.authStatus === "rate_limited") {
    const retryText = formatShortLocalTime(ctx.backoffUntil, nowInput, timeZone);
    return retryText ? `${retryText} 자동 재시도` : "자동 재시도 대기";
  }
  if (ctx.authStatus === "auth_expired") {
    return ctx.authMethod === "oauth_pkce" ? "계정 삭제 필요" : "다시 로그인 필요";
  }
  if (ctx.authStatus === "active") {
    if (ctx.provider === "claude" && ctx.authMethod === "cli_oauth") {
      return "Claude Code를 실행하면 갱신됩니다";
    }
    if (ctx.provider === "gemini" && ctx.authMethod === "antigravity_local") {
      return "Antigravity를 실행하면 갱신됩니다";
    }
    if (ctx.provider === "gemini" && ctx.authMethod === "cli_oauth") {
      return "Gemini CLI를 실행하면 갱신됩니다";
    }
  }
  return "연결 확인 후 자동 재시도";
}

/**
 * Formats a stale window whose reset timestamp has already passed (UI_DATA_SPEC.md §3.4):
 * e.g. "리셋 지남 · 08:58 자동 재시도", "리셋 지남 · Claude Code를 실행하면 갱신됩니다".
 */
export function formatStalePastResetLabel(
  ctx: StaleContext,
  nowInput: Date | number | string = Date.now(),
  timeZone?: string,
): string {
  return `리셋 지남 · ${resolveStaleResetActionKo(ctx, nowInput, timeZone)}`;
}
