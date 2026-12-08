import { act } from "react";
import ReactDOM from "react-dom/client";
import { describe, expect, it } from "vitest";
import type {
  AccountQuotaSnapshot,
  LocalTokenAnalytics,
  ProviderAccount,
} from "../../types/models";
import { AccountQuotaCard } from "../AccountQuotaCard";
import { TokenAnalyticsPanel } from "../TokenAnalyticsPanel";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

describe("AccountQuotaCard & QuotaBarWithPace UI rendering", () => {
  const mockAccount: ProviderAccount = {
    accountId: "acct-1",
    provider: "claude",
    alias: "Personal",
    emailOrIdentifier: "user@example.com",
    authMethod: "web_session",
    planLabel: "Claude Max (5x)",
    monthlySubscriptionUsd: 100,
    enabled: true,
    authStatus: "active",
    createdAt: "2026-12-07T00:00:00Z",
  };

  const mockSnapshot: AccountQuotaSnapshot = {
    accountId: "acct-1",
    provider: "claude",
    fetchedAt: "2026-12-07T05:48:00Z",
    peakUsedPercent: 88,
    isStale: false,
    windows: [
      {
        windowId: "five_hour",
        label: "5h 세션 한도",
        shortLabel: "5h",
        windowKind: "rolling_5h",
        cycleDurationSeconds: 18_000,
        usedPercent: 88,
        remainingPercent: 12,
        resetsAt: "2026-12-07T07:30:00Z", // 16:30 KST
      },
      {
        windowId: "seven_day",
        label: "7d 주간 전체",
        shortLabel: "7d",
        windowKind: "weekly_7d",
        cycleDurationSeconds: 604_800,
        usedPercent: 42,
        remainingPercent: 58,
        resetsAt: "2026-12-11T01:00:00Z", // 12/11(금) 오전 10:00 KST
      },
    ],
  };

  it("renders full Korean reset dates/times, Pace Markers, and preserves critical red in remaining mode", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);
    const nowMs = Date.parse("2026-12-07T05:48:00Z"); // 14:48 KST

    act(() => {
      root.render(
        <AccountQuotaCard
          account={mockAccount}
          snapshot={mockSnapshot}
          displayMode="remaining"
          compactResetMode="datetime"
          onToggleCompactResetMode={() => {}}
          nowMs={nowMs}
          timeZone="Asia/Seoul"
        />,
      );
    });

    const text = container.textContent ?? "";
    expect(text).toContain("Personal");
    expect(text).toContain("경고"); // Peak 88% -> critical badge even in remaining mode!
    expect(text).toContain("12% 남음");
    expect(text).toContain("오늘 오후 4:30 (1h 42m 후)");
    expect(text).toContain("12/11(금) 오전 10:00");

    const paceMarker = container.querySelector(
      '[data-testid="pace-marker-five_hour"]',
    );
    expect(paceMarker).not.toBeNull();

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("hides Pace Marker tick, verdict badge, and elapsed % when showPaceMarker is false", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);
    const nowMs = Date.parse("2026-12-07T05:48:00Z"); // 14:48 KST
    const verdictLabels = ["안정적 여유", "적정 속도", "소진 빠름"];

    const renderCard = (showPaceMarker: boolean) =>
      act(() => {
        root.render(
          <AccountQuotaCard
            account={mockAccount}
            snapshot={mockSnapshot}
            displayMode="used"
            compactResetMode="datetime"
            onToggleCompactResetMode={() => {}}
            nowMs={nowMs}
            timeZone="Asia/Seoul"
            showPaceMarker={showPaceMarker}
          />,
        );
      });

    // Baseline: setting on -> all three pace elements present for 5h & 7d.
    renderCard(true);
    let text = container.textContent ?? "";
    expect(
      container.querySelectorAll('[data-testid^="pace-marker-"]').length,
    ).toBe(2);
    expect(text).toContain("시간 경과");
    expect(verdictLabels.some((label) => text.includes(label))).toBe(true);

    // Setting off -> tick, verdict badge, and elapsed % all hidden.
    renderCard(false);
    text = container.textContent ?? "";
    expect(container.querySelector('[data-testid^="pace-marker-"]')).toBeNull();
    expect(text).not.toContain("시간 경과");
    for (const label of verdictLabels) {
      expect(text).not.toContain(label);
    }
    // Quota values and reset times are unaffected.
    expect(text).toContain("88% 사용");
    expect(text).toContain("오늘 오후 4:30 (1h 42m 후)");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("renders WTFSSMT 7-day bars, USD & KRW API equivalent costs, and ROI badge", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);

    const mockAnalytics: LocalTokenAnalytics = {
      scannedAt: "2026-12-08T03:00:00Z",
      today: {
        tokens: {
          inputTokens: 120_000,
          outputTokens: 45_000,
          cacheWriteTokens: 0,
          cacheReadTokens: 800_000,
          thinkingTokens: 15_000,
          totalTokens: 980_000,
        },
        costUsd: 14.5,
        costKrw: 20_590,
      },
      week7d: {
        tokens: {
          inputTokens: 900_000,
          outputTokens: 300_000,
          cacheWriteTokens: 0,
          cacheReadTokens: 4_000_000,
          thinkingTokens: 100_000,
          totalTokens: 5_300_000,
        },
        costUsd: 88.25,
        costKrw: 125_315,
      },
      month30d: {
        tokens: {
          inputTokens: 4_000_000,
          outputTokens: 1_200_000,
          cacheWriteTokens: 0,
          cacheReadTokens: 20_000_000,
          thinkingTokens: 400_000,
          totalTokens: 25_600_000,
        },
        costUsd: 342.0,
        costKrw: 485_640,
      },
      dailyBars7d: ["W", "T", "F", "S", "S", "M", "T"].map((init, i) => ({
        dateKey: `2026-12-0${i + 2}`,
        weekdayInitial: init,
        weekdayKo: "화",
        claudeTokens: 100_000,
        geminiTokens: 150_000,
        totalTokens: 250_000,
        costUsd: 12.0,
      })),
      byModel30d: [
        {
          modelId: "gemini-4-carbon",
          displayName: "Gemini 4 Carbon",
          provider: "gemini",
          tokens: {
            inputTokens: 2_000_000,
            outputTokens: 500_000,
            cacheWriteTokens: 0,
            cacheReadTokens: 10_000_000,
            thinkingTokens: 500_000,
            totalTokens: 13_000_000,
          },
          costUsd: 30.0,
          costKrw: 42_600,
        },
      ],
      monthlySubscriptionTotalUsd: 100,
      roiMultiplier: 3.42,
    };

    act(() => {
      root.render(
        <TokenAnalyticsPanel
          analytics={mockAnalytics}
          usdToKrwRate={1420}
          onOpenPricingModal={() => {}}
        />,
      );
    });

    const text = container.textContent ?? "";
    expect(text).toContain("구독 ROI 3.42x");
    expect(text).toContain("$342.00");
    expect(text).toContain("₩485,640");
    expect(text).toContain("Gemini 4 Carbon");
    const weekdayStrip = Array.from(
      container.querySelectorAll('[data-testid="weekday-initial"]'),
    )
      .map((el) => el.textContent)
      .join("");
    expect(weekdayStrip).toBe("WTFSSMT");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("renders Antigravity stale snapshot with last known Gemini pool, notice banner, and no Pace Marker", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);
    const nowMs = Date.parse("2026-12-07T05:48:00Z");

    const agyAccount: ProviderAccount = {
      accountId: "agy-1",
      provider: "gemini",
      alias: "Antigravity",
      emailOrIdentifier: "user@example.com",
      authMethod: "antigravity_local",
      planLabel: "Google AI Pro",
      monthlySubscriptionUsd: 20,
      enabled: true,
      authStatus: "active",
      createdAt: "2026-12-07T00:00:00Z",
    };

    const agyStaleSnap: AccountQuotaSnapshot = {
      accountId: "agy-1",
      provider: "gemini",
      fetchedAt: "2026-12-07T05:30:00Z",
      peakUsedPercent: 67.5,
      isStale: true,
      errorMessage: "Antigravity를 실행하면 갱신됩니다",
      windows: [
        {
          windowId: "antigravity_gemini_pool_1",
          label: "Gemini 통합 한도",
          shortLabel: "Gemini",
          windowKind: "unknown",
          cycleDurationSeconds: null,
          usedPercent: 67.5,
          remainingPercent: 32.5,
          resetsAt: "2026-12-07T07:30:00Z",
        },
      ],
    };

    act(() => {
      root.render(
        <AccountQuotaCard
          account={agyAccount}
          snapshot={agyStaleSnap}
          displayMode="used"
          compactResetMode="datetime"
          onToggleCompactResetMode={() => {}}
          nowMs={nowMs}
          timeZone="Asia/Seoul"
        />,
      );
    });

    const text = container.textContent ?? "";
    expect(text).toContain("Antigravity");
    expect(text).toContain("Gemini 통합 한도");
    expect(text).toContain("67.5% 사용");
    expect(text).toContain("Antigravity를 실행하면 갱신됩니다");
    expect(
      container.querySelector('[data-testid^="pace-marker-"]'),
    ).toBeNull();

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("renders scan error instead of empty-state text when local token analytics fails", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);

    act(() => {
      root.render(
        <TokenAnalyticsPanel
          analytics={null}
          errorMessage="JSON serialization error: expected value"
          usdToKrwRate={1420}
          onOpenPricingModal={() => {}}
        />,
      );
    });

    const text = container.textContent ?? "";
    expect(text).toContain(
      "로컬 토큰 집계 실패: JSON serialization error: expected value",
    );
    expect(text).not.toContain(
      "아직 감지된 로컬 Claude Code / Gemini CLI 토큰 로그가 없습니다.",
    );
    expect(
      container.querySelector('[data-testid="token-analytics-error"]'),
    ).not.toBeNull();

    act(() => {
      root.unmount();
    });
    container.remove();
  });
});
