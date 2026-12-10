import { describe, expect, it } from "vitest";
import {
  calculateExhaustionForecast,
  calculatePace,
  DEFAULT_POLLING_INTERVAL_SECONDS,
  DEFAULT_USD_TO_KRW_RATE,
  evaluateThreshold,
  formatCountdown,
  formatEffectiveInterval,
  formatIntervalLabel,
  formatKoreanMonthOnly,
  formatLastRefreshed,
  formatNextCheck,
  formatRefreshedAgo,
  indexPollStatuses,
  CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECONDS,
  CLAUDE_CODE_RATE_LIMIT_TIP,
  describeIntervalFloors,
  formatIntervalFloorReason,
  formatManualRefreshHint,
  isClaudeCodeConnection,
  MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS,
  formatKoreanYearMonth,
  formatPlainUsd,
  formatResetCompact,
  formatResetFull,
  formatRoi,
  formatShortLocalTime,
  formatShortMonthDay,
  formatStalePastResetLabel,
  isResetPast,
  MIN_POLLING_INTERVAL_SECONDS,
  parseIsoEpochMs,
  resolveAccountStatus,
  resolveDisplayPercentage,
  toEpochMs,
  toErrorMessage,
} from "../index";
import { normalizeSettings } from "../../services/tauriBridge";
import type { AccountPollStatus, ProviderAccount } from "../../types/models";
import pricingJson from "../../../../../shared/pricing.json";

describe("UI_DATA_SPEC.md Canonical Vectors (Asia/Seoul KST)", () => {
  const TZ = "Asia/Seoul";

  it("Vector 1: Same-day 5h reset formats '오늘 오후 4:30 (1h 42m 후)' and compact modes", () => {
    const now = "2026-12-07T05:48:00Z"; // 14:48 KST (Mon)
    const reset = "2026-12-07T07:30:00Z"; // 16:30 KST (Mon)

    expect(formatResetFull(reset, "rolling_5h", now, TZ)).toBe(
      "오늘 오후 4:30 (1h 42m 후)",
    );
    expect(formatResetCompact(reset, "rolling_5h", "datetime", now, TZ)).toBe(
      "오늘 16:30",
    );
    expect(formatResetCompact(reset, "rolling_5h", "countdown", now, TZ)).toBe(
      "1h 42m",
    );
  });

  it("Vector 2: Midnight-crossing 5h reset formats '내일 12/08(화) 오전 2:15 (4h 10m 후)'", () => {
    const now = "2026-12-07T13:05:00Z"; // 22:05 KST (Mon 12/07)
    const reset = "2026-12-07T17:15:00Z"; // 02:15 KST (Tue 12/08)

    expect(formatResetFull(reset, "rolling_5h", now, TZ)).toBe(
      "내일 12/08(화) 오전 2:15 (4h 10m 후)",
    );
    expect(formatResetCompact(reset, "rolling_5h", "datetime", now, TZ)).toBe(
      "12/08(화) 02:15",
    );
    expect(formatResetCompact(reset, "rolling_5h", "countdown", now, TZ)).toBe(
      "4h 10m",
    );
  });

  it("Vector 3: Weekly 7d reset always shows MM/DD(요일) + meridiem + countdown", () => {
    const now = "2026-12-07T03:00:00Z"; // 12:00 KST (Mon 12/07)
    const reset = "2026-12-11T01:00:00Z"; // 10:00 KST (Fri 12/11)

    expect(formatResetFull(reset, "weekly_7d", now, TZ)).toBe(
      "12/11(금) 오전 10:00 (3d 22h 후)",
    );
    expect(formatResetCompact(reset, "weekly_7d", "datetime", now, TZ)).toBe(
      "12/11(금) 10:00",
    );
    expect(formatResetCompact(reset, "weekly_7d", "countdown", now, TZ)).toBe(
      "3d 22h",
    );
  });

  it("handles noon (오후 12:00), midnight (오전 12:00), sub-minute, and expired countdowns", () => {
    const now = Date.parse("2026-12-07T02:59:30Z"); // 11:59:30 KST
    const noonReset = "2026-12-07T03:00:00Z"; // 12:00:00 KST (30s away)

    expect(formatResetFull(noonReset, "rolling_5h", now, TZ)).toBe(
      "오늘 오후 12:00 (1m 미만 후)",
    );
    expect(formatCountdown(0)).toEqual({ compact: "0m", withSuffix: "곧 리셋" });

    const midnightReset = "2026-12-07T15:00:00Z"; // 00:00 KST next day (12/08 Tue)
    expect(formatResetFull(midnightReset, "daily_24h", now, TZ)).toBe(
      "내일 12/08(화) 오전 12:00 (12h 0m 후)",
    );
  });

  it("Vector 4: Threshold evaluation strictly follows <70 normal, 70..84.9 warning, >=85 critical", () => {
    expect(evaluateThreshold(0)).toBe("normal");
    expect(evaluateThreshold(69.9)).toBe("normal");
    expect(evaluateThreshold(70.0)).toBe("warning");
    expect(evaluateThreshold(84.9)).toBe("warning");
    expect(evaluateThreshold(85.0)).toBe("critical");
    expect(evaluateThreshold(100.0)).toBe("critical");
  });

  it("keeps threshold anchored to usedPercent even when quotaDisplayMode is 'remaining'", () => {
    const usedMode = resolveDisplayPercentage(88, "used");
    expect(usedMode.formattedWithVerb).toBe("88% 사용");
    expect(usedMode.threshold.level).toBe("critical");

    const remainingMode = resolveDisplayPercentage(88, "remaining");
    expect(remainingMode.formattedWithVerb).toBe("12% 남음");
    expect(remainingMode.barFillPercent).toBe(12);
    expect(remainingMode.threshold.level).toBe("critical");
    expect(remainingMode.threshold.labelKo).toBe("경고");
  });

  it("calculates Pace Marker position and verdict accurately across used & remaining modes", () => {
    const nowMs = Date.parse("2026-12-07T05:00:00Z");
    // 2.5h remaining out of 5h -> 50% elapsed
    const resetIso = new Date(nowMs + 2.5 * 3600 * 1000).toISOString();

    const overPace = calculatePace(
      {
        windowKind: "rolling_5h",
        cycleDurationSeconds: 18_000,
        usedPercent: 72,
        resetsAt: resetIso,
      },
      nowMs,
      "used",
    );
    expect(overPace.showPaceMarker).toBe(true);
    expect(overPace.elapsedPercent).toBeCloseTo(50, 2);
    expect(overPace.markerPositionPercent).toBeCloseTo(50, 2);
    expect(overPace.paceDelta).toBeCloseTo(22, 2);
    expect(overPace.verdict).toBe("over_pace");

    const underPaceRemaining = calculatePace(
      {
        windowKind: "rolling_5h",
        cycleDurationSeconds: 18_000,
        usedPercent: 20,
        resetsAt: resetIso,
      },
      nowMs,
      "remaining",
    );
    expect(underPaceRemaining.markerPositionPercent).toBeCloseTo(50, 2);
    expect(underPaceRemaining.verdict).toBe("under_pace");
  });

  it("omits Pace Marker for unknown cycle length and uses short-term reset formatting", () => {
    const now = "2026-12-07T05:48:00Z"; // 14:48 KST Mon
    const reset = "2026-12-07T07:30:00Z"; // 16:30 KST Mon

    const pace = calculatePace(
      {
        windowKind: "unknown",
        cycleDurationSeconds: null,
        usedPercent: 67.5,
        resetsAt: reset,
      },
      Date.parse(now),
      "used",
    );
    expect(pace.showPaceMarker).toBe(false);
    expect(formatResetFull(reset, "unknown", now, TZ)).toBe(
      "오늘 오후 4:30 (1h 42m 후)",
    );
    expect(formatResetCompact(reset, "unknown", "datetime", now, TZ)).toBe(
      "오늘 16:30",
    );
  });

  it("formats stale past-reset labels with cause-specific actions (UI_DATA_SPEC.md §3.4 / D9)", () => {
    const now = "2026-12-09T08:07:00+09:00";
    expect(isResetPast("2026-12-08T18:29:00+09:00", now)).toBe(true);
    expect(isResetPast("2026-12-09T12:00:00+09:00", now)).toBe(false);

    expect(formatShortLocalTime("2026-12-08T14:00:37+09:00", now, TZ)).toBe(
      "12/08 14:00",
    );
    expect(formatShortLocalTime("2026-12-09T08:58:18+09:00", now, TZ)).toBe(
      "08:58",
    );

    expect(
      formatStalePastResetLabel(
        {
          isStale: true,
          authStatus: "rate_limited",
          authMethod: "cli_oauth",
          provider: "claude",
          backoffUntil: "2026-12-09T08:58:18+09:00",
        },
        now,
        TZ,
      ),
    ).toBe("리셋 지남 · 08:58 자동 재시도");

    expect(
      formatStalePastResetLabel(
        {
          isStale: true,
          authStatus: "active",
          authMethod: "cli_oauth",
          provider: "claude",
        },
        now,
        TZ,
      ),
    ).toBe("리셋 지남 · Claude Code를 실행하면 갱신됩니다");

    expect(
      formatStalePastResetLabel(
        {
          isStale: true,
          authStatus: "active",
          authMethod: "antigravity_local",
          provider: "gemini",
        },
        now,
        TZ,
      ),
    ).toBe("리셋 지남 · Antigravity를 실행하면 갱신됩니다");

    expect(
      formatStalePastResetLabel(
        {
          isStale: true,
          authStatus: "active",
          authMethod: "cli_oauth",
          provider: "gemini",
        },
        now,
        TZ,
      ),
    ).toBe("리셋 지남 · Gemini CLI를 실행하면 갱신됩니다");

    expect(
      formatStalePastResetLabel(
        {
          isStale: true,
          authStatus: "auth_expired",
          authMethod: "web_session",
          provider: "claude",
        },
        now,
        TZ,
      ),
    ).toBe("리셋 지남 · 다시 로그인 필요");

    expect(
      formatStalePastResetLabel(
        {
          isStale: true,
          authStatus: "error",
          authMethod: "web_session",
          provider: "claude",
        },
        now,
        TZ,
      ),
    ).toBe("리셋 지남 · 연결 확인 후 자동 재시도");
  });

  it("derives default KRW rate from shared/pricing.json and clamps polling floor (X2)", () => {
    expect(DEFAULT_USD_TO_KRW_RATE).toBe(pricingJson.currencyDefaults.usdToKrw);
    expect(DEFAULT_POLLING_INTERVAL_SECONDS).toBe(30);
    expect(MIN_POLLING_INTERVAL_SECONDS).toBe(30);

    const normalized = normalizeSettings({ pollingIntervalSeconds: 5 });
    expect(normalized.pollingIntervalSeconds).toBe(MIN_POLLING_INTERVAL_SECONDS);
    // A saved `15초` selection (option removed in T14.1) normalizes to 30s.
    expect(
      normalizeSettings({ pollingIntervalSeconds: 15, pollingIntervalCustomized: true })
        .pollingIntervalSeconds,
    ).toBe(30);
    expect(normalized.usdToKrwRate).toBe(pricingJson.currencyDefaults.usdToKrw);
  });

  it("formats ROI, plain subscription USD, month keys, and errors consistently (W5 / W7)", () => {
    expect(formatRoi(3.421)).toBe("3.42x");
    expect(formatPlainUsd(20)).toBe("$20");
    expect(formatPlainUsd(19.99)).toBe("$19.99");
    expect(formatPlainUsd(0)).toBe("$0");
    expect(formatKoreanYearMonth("2026-12")).toBe("2026년 12월");
    expect(formatKoreanYearMonth(null)).toBe("당월");
    expect(formatKoreanMonthOnly("2026-10")).toBe("10월");
    expect(formatKoreanMonthOnly("invalid")).toBe("당월");
    expect(formatShortMonthDay("2026-12-08")).toBe("12/08");
    expect(formatShortMonthDay(null)).toBeNull();
    expect(toErrorMessage(new Error("  boom  "))).toBe("boom");
    expect(toErrorMessage("")).toBe("알 수 없는 오류");
  });
});

describe("UI_DATA_SPEC.md §7 Refresh Status (Asia/Seoul KST)", () => {
  const TZ = "Asia/Seoul";
  const now = "2026-12-07T05:48:00Z"; // 14:48 KST

  it("§7.1 formats the absolute last refreshed time (same day vs other day)", () => {
    expect(formatLastRefreshed("2026-12-07T05:32:10Z", now, TZ)).toBe(
      "마지막 갱신 14:32",
    );
    expect(formatLastRefreshed("2026-12-06T14:50:00Z", now, TZ)).toBe(
      "마지막 갱신 12/06 23:50",
    );
    expect(formatLastRefreshed(null, now, TZ)).toBeNull();
    expect(formatLastRefreshed("not-a-date", now, TZ)).toBeNull();
  });

  it("§7.2.1 formats relative refreshed-ago text", () => {
    expect(formatRefreshedAgo("2026-12-07T05:47:55Z", now, TZ)).toBe("방금 갱신");
    expect(formatRefreshedAgo("2026-12-07T05:48:30Z", now, TZ)).toBe("방금 갱신"); // clock skew
    expect(formatRefreshedAgo("2026-12-07T05:47:48Z", now, TZ)).toBe("12초 전 갱신");
    expect(formatRefreshedAgo("2026-12-07T05:43:00Z", now, TZ)).toBe("5분 전 갱신");
    expect(formatRefreshedAgo("2026-12-07T02:40:00Z", now, TZ)).toBe("3시간 전 갱신");
    expect(formatRefreshedAgo("2026-12-05T14:50:00Z", now, TZ)).toBe(
      "12/05 23:50 갱신",
    );
    expect(formatRefreshedAgo(undefined, now, TZ)).toBeNull();
  });

  it("§7.2.2 formats next check for scheduled, overdue, backoff, and paused states", () => {
    const scheduled = (nextPollAt: string) =>
      formatNextCheck({ pollState: "scheduled", nextPollAt }, now, TZ);
    expect(scheduled("2026-12-07T05:48:18Z")).toBe("다음 확인 18초 후");
    expect(scheduled("2026-12-07T05:48:17.200Z")).toBe("다음 확인 18초 후"); // ceil
    expect(scheduled("2026-12-07T05:50:40Z")).toBe("다음 확인 2분 40초 후");
    expect(scheduled("2026-12-07T05:51:00Z")).toBe("다음 확인 3분 후");
    expect(scheduled("2026-12-07T05:48:00Z")).toBe("확인 중…");
    expect(scheduled("2026-12-07T05:47:58Z")).toBe("확인 중…");
    expect(
      formatNextCheck(
        { pollState: "backoff", nextPollAt: "2026-12-07T06:10:00Z" },
        now,
        TZ,
      ),
    ).toBe("15:10 재시도 대기");
    expect(formatNextCheck({ pollState: "paused", nextPollAt: null }, now, TZ)).toBe(
      "자동 갱신 중지",
    );
    expect(formatNextCheck({ pollState: "scheduled", nextPollAt: null }, now, TZ)).toBeNull();
  });

  it("§7.2.3 formats interval labels and marks floored intervals", () => {
    expect(formatIntervalLabel(15)).toBe("15초");
    expect(formatIntervalLabel(30)).toBe("30초");
    expect(formatIntervalLabel(60)).toBe("1분");
    expect(formatIntervalLabel(180)).toBe("3분");
    expect(formatIntervalLabel(90)).toBe("1분 30초");
    expect(
      formatEffectiveInterval({ effectiveIntervalSeconds: 30, intervalFloorApplied: true }),
    ).toBe("30초 주기(최소)");
    expect(
      formatEffectiveInterval({ effectiveIntervalSeconds: 180, intervalFloorApplied: false }),
    ).toBe("3분 주기");
  });

  it("indexes poll statuses by accountId", () => {
    const map = indexPollStatuses([
      {
        accountId: "a",
        configuredIntervalSeconds: 30,
        effectiveIntervalSeconds: 30,
        intervalFloorApplied: false,
        pollState: "scheduled",
        manualRefreshCooldownSeconds: 5,
      },
    ]);
    expect(Object.keys(map)).toEqual(["a"]);
    expect(map.a.effectiveIntervalSeconds).toBe(30);
  });

  it("describes the Claude Code 1-minute floor, manual cooldown and 429 tip (T14.3 / T15.1)", () => {
    expect(MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS).toBe(60);
    expect(CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECONDS).toBe(60);
    expect(isClaudeCodeConnection({ provider: "claude", authMethod: "cli_oauth" })).toBe(true);
    expect(isClaudeCodeConnection({ provider: "claude", authMethod: "web_session" })).toBe(false);
    expect(isClaudeCodeConnection({ provider: "gemini", authMethod: "cli_oauth" })).toBe(false);

    const floored = {
      configuredIntervalSeconds: 30,
      effectiveIntervalSeconds: 60,
      intervalFloorApplied: true,
    };
    expect(formatIntervalFloorReason(floored)).toBe(
      "선택한 30초 대신 1분마다 조회합니다 (요청 제한(429) 보호를 위한 최소 간격)",
    );
    expect(
      formatIntervalFloorReason({ ...floored, effectiveIntervalSeconds: 30, intervalFloorApplied: false }),
    ).toBeNull();

    const status = (
      accountId: string,
      overrides: Partial<AccountPollStatus> = {},
    ): AccountPollStatus => ({
      accountId,
      configuredIntervalSeconds: 30,
      effectiveIntervalSeconds: 30,
      intervalFloorApplied: false,
      pollState: "scheduled",
      manualRefreshCooldownSeconds: 5,
      ...overrides,
    });
    const accounts = [
      { accountId: "cli", provider: "claude", authMethod: "cli_oauth" },
      { accountId: "web", provider: "claude", authMethod: "web_session" },
      { accountId: "agy", provider: "gemini", authMethod: "antigravity_local" },
    ] as const;
    const statuses = {
      cli: status("cli", { effectiveIntervalSeconds: 60, intervalFloorApplied: true }),
      web: status("web"),
      agy: status("agy"),
    };
    expect(describeIntervalFloors(accounts, statuses)).toEqual(["Claude Code 최소 1분"]);
    expect(
      describeIntervalFloors(accounts, {
        ...statuses,
        cli: { ...statuses.cli, pollState: "paused" },
      }),
    ).toEqual([]);

    expect(formatManualRefreshHint(5)).toBe("이 계정 즉시 새로고침 (5초 쿨다운)");
    expect(formatManualRefreshHint(60)).toBe("이 계정 즉시 새로고침 (1분 쿨다운)");
    expect(CLAUDE_CODE_RATE_LIMIT_TIP).toBe(
      "Claude Code 연결은 요청 제한이 엄격해 최소 1분 간격으로 조회합니다. 더 자주 갱신하려면 계정 관리 → Claude 내장 WebView 로그인(claude.ai)으로 연결해 보세요.",
    );
  });

  it("parses ISO timestamps via shared helper and resolves unified account statuses (WK-4 / WC-1)", () => {
    expect(parseIsoEpochMs("2026-12-07T05:48:00Z")).toBe(Date.parse("2026-12-07T05:48:00Z"));
    expect(parseIsoEpochMs(null)).toBeNull();
    expect(parseIsoEpochMs("invalid")).toBeNull();
    expect(toEpochMs(new Date("2026-12-07T05:48:00Z"))).toBe(Date.parse("2026-12-07T05:48:00Z"));

    const nowMs = Date.parse("2026-12-07T05:48:00Z");
    const baseAcct: ProviderAccount = {
      accountId: "a1",
      provider: "claude",
      alias: "Personal",
      authMethod: "web_session",
      planLabel: "Claude Pro",
      monthlySubscriptionUsd: 20,
      enabled: true,
      authStatus: "active",
      createdAt: "2026-12-07T00:00:00Z",
    };
    const fresh = resolveAccountStatus(baseAcct, undefined, nowMs, TZ);
    expect(fresh.isNonFresh).toBe(false);
    expect(fresh.banner).toBeNull();

    const rateLimited = resolveAccountStatus(
      {
        ...baseAcct,
        authMethod: "cli_oauth",
        authStatus: "rate_limited",
        backoffUntil: "2026-12-07T06:00:00Z",
        lastSuccessAt: "2026-12-07T05:30:00Z",
      },
      undefined,
      nowMs,
      TZ,
    );
    expect(rateLimited.isRateLimitedBackoffActive).toBe(true);
    expect(rateLimited.banner?.widgetBadgeText).toBe("429");
    expect(rateLimited.banner?.showClaudeCodeRateLimitTip).toBe(true);
    expect(rateLimited.banner?.cardText).toContain("15:00 이후 재시도");

    const legacyExpired = resolveAccountStatus(
      {
        ...baseAcct,
        provider: "gemini",
        authMethod: "oauth_pkce",
        authStatus: "auth_expired",
      },
      undefined,
      nowMs,
      TZ,
    );
    expect(legacyExpired.banner?.widgetBadgeText).toBe("만료");
    expect(legacyExpired.banner?.widgetBannerText).toContain("지원 종료");
  });

  it("Vector 5: Exhaustion forecast (§4.4) matches canonical KST vectors and suppresses early/on-pace/exhausted windows", () => {
    // Same-day 5h over-pace: 14:00 KST, reset 16:30 KST (150m elapsed = 50%), used 75% -> 14:50 (1h 40m before reset)
    const sameDayNow = Date.parse("2026-12-07T05:00:00Z"); // 14:00 KST
    const sameDay = calculateExhaustionForecast(
      {
        windowKind: "rolling_5h",
        cycleDurationSeconds: 18_000,
        usedPercent: 75.0,
        resetsAt: "2026-12-07T07:30:00Z", // 16:30 KST
      },
      sameDayNow,
      TZ,
    );
    expect(sameDay?.labelKo).toBe("이 속도면 14:50 소진 (리셋 1h 40m 전)");
    expect(sameDay?.compactLabelKo).toBe("이 속도면 14:50 소진");

    // Multi-day 7d over-pace crossing midnight: 12/07 12:00 KST, reset 12/11 12:00 KST (72h elapsed), used 75% -> 12/08 12:00 (3d 0h before reset)
    const weeklyNow = Date.parse("2026-12-07T03:00:00Z"); // 12:00 KST
    const weekly = calculateExhaustionForecast(
      {
        windowKind: "weekly_7d",
        cycleDurationSeconds: 604_800,
        usedPercent: 75.0,
        resetsAt: "2026-12-11T03:00:00Z", // 12/11 12:00 KST
      },
      weeklyNow,
      TZ,
    );
    expect(weekly?.labelKo).toBe("이 속도면 12/08 12:00 소진 (리셋 3d 0h 전)");
    expect(weekly?.compactLabelKo).toBe("이 속도면 12/08 12:00 소진");

    // Suppressed: < 15% elapsed (5h cycle, 30m elapsed = 10%, over_pace)
    expect(
      calculateExhaustionForecast(
        {
          windowKind: "rolling_5h",
          cycleDurationSeconds: 18_000,
          usedPercent: 40.0,
          resetsAt: new Date(sameDayNow + 270 * 60 * 1000).toISOString(),
        },
        sameDayNow,
        TZ,
      ),
    ).toBeNull();

    // Suppressed: < 30m elapsed (custom 2h cycle, 25m elapsed = 20.8%, over_pace)
    expect(
      calculateExhaustionForecast(
        {
          windowKind: "rolling_5h",
          cycleDurationSeconds: 7_200,
          usedPercent: 60.0,
          resetsAt: new Date(sameDayNow + 95 * 60 * 1000).toISOString(),
        },
        sameDayNow,
        TZ,
      ),
    ).toBeNull();

    // Suppressed: on_pace (55% at 50% elapsed) & already 100% used & unknown cycle
    expect(
      calculateExhaustionForecast(
        {
          windowKind: "rolling_5h",
          cycleDurationSeconds: 18_000,
          usedPercent: 55.0,
          resetsAt: "2026-12-07T07:30:00Z",
        },
        sameDayNow,
        TZ,
      ),
    ).toBeNull();
    expect(
      calculateExhaustionForecast(
        {
          windowKind: "rolling_5h",
          cycleDurationSeconds: 18_000,
          usedPercent: 100.0,
          resetsAt: "2026-12-07T07:30:00Z",
        },
        sameDayNow,
        TZ,
      ),
    ).toBeNull();
    expect(
      calculateExhaustionForecast(
        {
          windowKind: "unknown",
          cycleDurationSeconds: null,
          usedPercent: 75.0,
          resetsAt: "2026-12-07T07:30:00Z",
        },
        sameDayNow,
        TZ,
      ),
    ).toBeNull();
  });
});
