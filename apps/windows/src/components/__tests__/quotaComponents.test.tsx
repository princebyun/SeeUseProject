import { act } from "react";
import ReactDOM from "react-dom/client";
import { describe, expect, it, vi } from "vitest";
import {
  TAURI_EVENTS,
  type AccountQuotaSnapshot,
  type LocalTokenAnalytics,
  type ProviderAccount,
} from "../../types/models";
import { AccountQuotaCard } from "../AccountQuotaCard";
import { DashboardView } from "../DashboardView";
import { FloatingWidgetView } from "../FloatingWidgetView";
import { TokenAnalyticsPanel } from "../TokenAnalyticsPanel";
import { DEFAULT_SETTINGS } from "../../services/tauriBridge";
import {
  useTauriEvent,
  type UsagePulseState,
} from "../../hooks/useUsagePulseState";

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
      todayDateKey: "2026-12-08",
      weekStartDateKey: "2026-12-07",
      currentMonthKey: "2026-12",
      selectedMonthKey: "2026-12",
      availableMonths: ["2026-12"],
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
      currentMonth: {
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
    expect(text).toContain(
      "다른 기기와 연동되지 않으며, 현재 장비에서 사용한 로컬 토큰만 집계·환산합니다.",
    );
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

  it("renders 위치 잠금 button on dashboard and toggles FloatingWidgetView resize handles on lock", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);

    const makePulse = (locked: boolean): UsagePulseState => ({
      accounts: [mockAccount],
      snapshots: { [mockAccount.accountId]: mockSnapshot },
      settings: { ...DEFAULT_SETTINGS, widgetClickThrough: locked },
      tokenAnalytics: null,
      tokenAnalyticsError: null,
      selectedTokenMonth: null,
      selectTokenMonth: () => {},
      pricingCatalog: null,
      detectedCli: { claudeCliFound: false, geminiCliFound: false },
      antigravityDetection: {
        installed: false,
        running: false,
        lsVersion: null,
      },
      isRefreshing: false,
      nowMs: Date.parse("2026-12-07T05:48:00Z"),
      reloadAll: async () => {},
      applySettingsFromBackend: () => {},
      updateSettings: async (patch) => ({ ...DEFAULT_SETTINGS, ...patch }),
      toggleCompactResetMode: () => {},
      toggleQuotaDisplayMode: () => {},
      triggerRefreshAll: async () => {},
      triggerRefreshAccount: async () => {},
    });

    // Dashboard: unlocked -> "위치 잠금" (never "위젯 투과")
    act(() => {
      root.render(<DashboardView pulse={makePulse(false)} />);
    });
    const lockBtnUnlocked = container.querySelector(
      '[data-testid="widget-position-lock-button"]',
    );
    expect(lockBtnUnlocked?.textContent).toBe("위치 잠금");
    expect(container.textContent).not.toContain("위젯 투과");

    // Dashboard: locked -> "위치 잠금중"
    act(() => {
      root.render(<DashboardView pulse={makePulse(true)} />);
    });
    const lockBtnLocked = container.querySelector(
      '[data-testid="widget-position-lock-button"]',
    );
    expect(lockBtnLocked?.textContent).toBe("위치 잠금중");

    // FloatingWidget: unlocked -> 8 mouse resize handles present
    act(() => {
      root.render(<FloatingWidgetView pulse={makePulse(false)} />);
    });
    expect(
      container.querySelectorAll('[data-testid^="widget-resize-"]').length,
    ).toBe(8);

    // FloatingWidget: locked -> 0 resize handles, position lock badge shown
    act(() => {
      root.render(<FloatingWidgetView pulse={makePulse(true)} />);
    });
    expect(
      container.querySelectorAll('[data-testid^="widget-resize-"]').length,
    ).toBe(0);
    expect(container.textContent).toContain("위치 잠금 (Ctrl+Shift+U)");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("renders dashboard polling interval selector with 30s default and saves customized selection", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);
    const updates: Array<Partial<typeof DEFAULT_SETTINGS>> = [];

    const pulse: UsagePulseState = {
      accounts: [mockAccount],
      snapshots: { [mockAccount.accountId]: mockSnapshot },
      settings: { ...DEFAULT_SETTINGS },
      tokenAnalytics: null,
      tokenAnalyticsError: null,
      selectedTokenMonth: null,
      selectTokenMonth: () => {},
      pricingCatalog: null,
      detectedCli: { claudeCliFound: false, geminiCliFound: false },
      antigravityDetection: {
        installed: false,
        running: false,
        lsVersion: null,
      },
      isRefreshing: false,
      nowMs: Date.parse("2026-12-07T05:48:00Z"),
      reloadAll: async () => {},
      applySettingsFromBackend: () => {},
      updateSettings: async (patch) => {
        updates.push(patch);
        return { ...DEFAULT_SETTINGS, ...patch };
      },
      toggleCompactResetMode: () => {},
      toggleQuotaDisplayMode: () => {},
      triggerRefreshAll: async () => {},
      triggerRefreshAccount: async () => {},
    };

    act(() => {
      root.render(<DashboardView pulse={pulse} />);
    });

    const select = container.querySelector(
      '[data-testid="polling-interval-select"]',
    ) as HTMLSelectElement | null;
    expect(select).not.toBeNull();
    expect(select?.value).toBe("30");
    expect(Array.from(select?.options ?? []).map((o) => o.textContent)).toEqual(
      ["15초", "30초", "60초", "3분"],
    );

    act(() => {
      if (select) {
        const setter = Object.getOwnPropertyDescriptor(
          HTMLSelectElement.prototype,
          "value",
        )?.set;
        setter?.call(select, "15");
        select.dispatchEvent(new Event("change", { bubbles: true }));
      }
    });

    expect(updates).toEqual([
      { pollingIntervalSeconds: 15, pollingIntervalCustomized: true },
    ]);

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("supports switching calendar months in TokenAnalyticsPanel while FloatingWidgetView stays pinned to currentMonth", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);
    const selectedMonths: Array<string | null> = [];

    const octAnalytics: LocalTokenAnalytics = {
      scannedAt: "2026-12-08T03:00:00Z",
      todayDateKey: "2026-12-08",
      weekStartDateKey: "2026-12-07",
      currentMonthKey: "2026-12",
      selectedMonthKey: "2026-10",
      availableMonths: ["2026-12", "2026-11", "2026-10", "2026-09"],
      today: {
        tokens: {
          inputTokens: 1000,
          outputTokens: 200,
          cacheWriteTokens: 0,
          cacheReadTokens: 0,
          thinkingTokens: 0,
          totalTokens: 1200,
        },
        costUsd: 1.5,
        costKrw: 2_130,
      },
      week7d: {
        tokens: {
          inputTokens: 5000,
          outputTokens: 1000,
          cacheWriteTokens: 0,
          cacheReadTokens: 0,
          thinkingTokens: 0,
          totalTokens: 6000,
        },
        costUsd: 7.25,
        costKrw: 10_295,
      },
      // Selected month = October ($50)
      month30d: {
        tokens: {
          inputTokens: 100_000,
          outputTokens: 20_000,
          cacheWriteTokens: 0,
          cacheReadTokens: 0,
          thinkingTokens: 0,
          totalTokens: 120_000,
        },
        costUsd: 50.0,
        costKrw: 71_000,
      },
      // Current month = December ($342) — widget MUST pin to this!
      currentMonth: {
        tokens: {
          inputTokens: 900_000,
          outputTokens: 200_000,
          cacheWriteTokens: 0,
          cacheReadTokens: 0,
          thinkingTokens: 0,
          totalTokens: 1_100_000,
        },
        costUsd: 342.0,
        costKrw: 485_640,
      },
      dailyBars7d: [],
      byModel30d: [],
      monthlySubscriptionTotalUsd: 100,
      roiMultiplier: 0.5,
      currentMonthRoiMultiplier: 3.42,
    };

    act(() => {
      root.render(
        <TokenAnalyticsPanel
          analytics={octAnalytics}
          selectedMonthKey="2026-10"
          onSelectMonth={(m) => selectedMonths.push(m)}
          usdToKrwRate={1420}
          onOpenPricingModal={() => {}}
        />,
      );
    });

    const panelText = container.textContent ?? "";
    expect(panelText).toContain("오늘 (12/08)");
    expect(panelText).toContain("이번 주 (12/07~)");
    expect(panelText).toContain("2026년 10월");
    expect(panelText).toContain("10월 구독 ROI 0.50x");
    expect(panelText).toContain("$50.00");

    const monthSelect = container.querySelector(
      '[data-testid="token-month-select"]',
    ) as HTMLSelectElement | null;
    expect(monthSelect).not.toBeNull();
    expect(monthSelect?.value).toBe("2026-10");
    expect(
      Array.from(monthSelect?.options ?? []).map((o) => o.textContent),
    ).toEqual(["2026년 12월 (당월)", "2026년 11월", "2026년 10월", "2026년 9월"]);

    // Switching back to current month ("2026-12") passes null (default current month)
    act(() => {
      if (monthSelect) {
        const setter = Object.getOwnPropertyDescriptor(
          HTMLSelectElement.prototype,
          "value",
        )?.set;
        setter?.call(monthSelect, "2026-12");
        monthSelect.dispatchEvent(new Event("change", { bubbles: true }));
      }
    });
    expect(selectedMonths).toEqual([null]);

    // Expanded FloatingWidgetView MUST display December's currentMonth ($342.00 / ROI 3.42x), NOT October ($50.00)
    const widgetPulse: UsagePulseState = {
      accounts: [mockAccount],
      snapshots: { [mockAccount.accountId]: mockSnapshot },
      settings: { ...DEFAULT_SETTINGS, widgetExpanded: true },
      tokenAnalytics: octAnalytics,
      tokenAnalyticsError: null,
      selectedTokenMonth: "2026-10",
      selectTokenMonth: () => {},
      pricingCatalog: null,
      detectedCli: { claudeCliFound: false, geminiCliFound: false },
      antigravityDetection: {
        installed: false,
        running: false,
        lsVersion: null,
      },
      isRefreshing: false,
      nowMs: Date.parse("2026-12-08T03:00:00Z"),
      reloadAll: async () => {},
      applySettingsFromBackend: () => {},
      updateSettings: async (patch) => ({ ...DEFAULT_SETTINGS, ...patch }),
      toggleCompactResetMode: () => {},
      toggleQuotaDisplayMode: () => {},
      triggerRefreshAll: async () => {},
      triggerRefreshAccount: async () => {},
    };

    act(() => {
      root.render(<FloatingWidgetView pulse={widgetPulse} />);
    });
    const widgetText = container.textContent ?? "";
    expect(widgetText).toContain("12월 누적 API 환산:");
    expect(widgetText).toContain("$342.00");
    expect(widgetText).toContain("ROI 3.42x");
    expect(widgetText).not.toContain("$50.00");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("renders 429 staleness details, disabled refresh during backoff, dimmed past-reset bar, and widget warnings (F2 / D9)", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);
    const nowMs = Date.parse("2026-12-09T08:07:00+09:00");

    const rlAccount: ProviderAccount = {
      accountId: "claude-cli-1",
      provider: "claude",
      alias: "Claude CLI",
      emailOrIdentifier: "~/.claude/.credentials.json (읽기 전용)",
      authMethod: "cli_oauth",
      planLabel: "Claude Max (5x)",
      monthlySubscriptionUsd: 100,
      enabled: true,
      authStatus: "rate_limited",
      createdAt: "2026-12-08T02:00:00Z",
      lastSuccessAt: "2026-12-08T14:00:37+09:00",
      backoffUntil: "2026-12-09T08:58:18+09:00",
    };

    const stalePastSnap: AccountQuotaSnapshot = {
      accountId: "claude-cli-1",
      provider: "claude",
      fetchedAt: "2026-12-08T14:00:37+09:00",
      peakUsedPercent: 50,
      isStale: true,
      errorMessage: "rate limited (HTTP 429)",
      windows: [
        {
          windowId: "five_hour",
          label: "5h 세션 한도",
          shortLabel: "5h",
          windowKind: "rolling_5h",
          cycleDurationSeconds: 18_000,
          usedPercent: 50,
          remainingPercent: 50,
          resetsAt: "2026-12-08T18:29:00+09:00", // Past!
        },
      ],
    };

    act(() => {
      root.render(
        <AccountQuotaCard
          account={rlAccount}
          snapshot={stalePastSnap}
          displayMode="used"
          compactResetMode="datetime"
          onToggleCompactResetMode={() => {}}
          onRefreshAccount={() => {}}
          nowMs={nowMs}
          timeZone="Asia/Seoul"
        />,
      );
    });

    const cardText = container.textContent ?? "";
    expect(cardText).toContain("429 요청 제한 — 마지막 성공 12/08 14:00 · 08:58 이후 재시도");
    expect(cardText).toContain("리셋 지남 · 08:58 자동 재시도");
    expect(cardText).not.toContain("곧 리셋");
    expect(cardText).toContain("마지막 값 50% 사용");
    expect(
      container.querySelector('[data-testid="pace-marker-five_hour"]'),
    ).toBeNull();
    const barFill = container.querySelector(
      '[data-testid="quota-bar-fill-five_hour"]',
    );
    expect(barFill?.className).toContain("bg-slate-600/60");
    const refreshBtn = container.querySelector(
      '[data-testid="refresh-account-claude-cli-1"]',
    ) as HTMLButtonElement | null;
    expect(refreshBtn?.disabled).toBe(true);

    // Floating widget compact bar shows stale badge + 리셋 지남
    const makeWidgetPulse = (expanded: boolean): UsagePulseState => ({
      accounts: [rlAccount],
      snapshots: { [rlAccount.accountId]: stalePastSnap },
      settings: { ...DEFAULT_SETTINGS, widgetExpanded: expanded },
      tokenAnalytics: null,
      tokenAnalyticsError: null,
      selectedTokenMonth: null,
      selectTokenMonth: () => {},
      pricingCatalog: null,
      detectedCli: { claudeCliFound: false, geminiCliFound: false },
      antigravityDetection: {
        installed: false,
        running: false,
        lsVersion: null,
      },
      isRefreshing: false,
      nowMs,
      reloadAll: async () => {},
      applySettingsFromBackend: () => {},
      updateSettings: async (patch) => ({ ...DEFAULT_SETTINGS, ...patch }),
      toggleCompactResetMode: () => {},
      toggleQuotaDisplayMode: () => {},
      triggerRefreshAll: async () => {},
      triggerRefreshAccount: async () => {},
    });

    act(() => {
      root.render(<FloatingWidgetView pulse={makeWidgetPulse(false)} />);
    });
    expect(
      container.querySelector('[data-testid="widget-stale-badge-claude-cli-1"]')
        ?.textContent,
    ).toBe("429");
    expect(container.textContent).toContain("리셋 지남");

    // Floating widget expanded card shows 429 banner even though authStatus !== "active"
    act(() => {
      root.render(<FloatingWidgetView pulse={makeWidgetPulse(true)} />);
    });
    const widgetBanner = container.querySelector(
      '[data-testid="widget-stale-banner-claude-cli-1"]',
    );
    expect(widgetBanner?.textContent).toContain("429 요청 제한");
    expect(container.textContent).toContain("리셋 지남");
    expect(container.textContent).toContain("마지막 50%");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("renders '리셋 시각 미정' from core formatter when resetsAt is null and shows 5초 쿨다운 tooltip (B7 / B8)", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);

    const extraOnlySnap: AccountQuotaSnapshot = {
      accountId: "acct-1",
      provider: "claude",
      fetchedAt: "2026-12-09T00:00:00Z",
      peakUsedPercent: 25,
      isStale: false,
      windows: [
        {
          windowId: "extra_usage",
          label: "추가 사용량 (Extra)",
          shortLabel: "Extra",
          windowKind: "monthly_extra",
          cycleDurationSeconds: 2_592_000,
          usedPercent: 25,
          remainingPercent: 75,
          resetsAt: null,
          extraCreditsUsedUsd: 12.5,
          extraCreditsLimitUsd: 50,
        },
      ],
    };

    act(() => {
      root.render(
        <AccountQuotaCard
          account={mockAccount}
          snapshot={extraOnlySnap}
          displayMode="used"
          compactResetMode="datetime"
          onToggleCompactResetMode={() => {}}
          onRefreshAccount={() => {}}
          nowMs={Date.parse("2026-12-09T00:00:00Z")}
          timeZone="Asia/Seoul"
        />,
      );
    });

    expect(container.textContent).toContain("리셋 시각 미정");
    const refreshBtn = container.querySelector(
      '[data-testid="refresh-account-acct-1"]',
    ) as HTMLButtonElement | null;
    expect(refreshBtn?.title).toContain("5초 쿨다운");
    expect(refreshBtn?.title).not.toContain("15초 쿨다운");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("useTauriEvent unsubscribes immediately if unmounted before listen() resolves (W5 StrictMode leak fix)", async () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);

    let resolveSubscribe: ((fn: () => void) => void) | null = null;
    const unlistenSpy = vi.fn();
    const handlerSpy = vi.fn();
    const fakeSubscribe = vi.fn(
      () =>
        new Promise<() => void>((resolve) => {
          resolveSubscribe = resolve;
        }),
    );

    function Harness() {
      useTauriEvent(
        TAURI_EVENTS.SETTINGS_UPDATED,
        handlerSpy,
        fakeSubscribe as never,
      );
      return null;
    }

    act(() => {
      root.render(<Harness />);
    });
    expect(fakeSubscribe).toHaveBeenCalledTimes(1);

    // Unmount BEFORE subscribe resolves (simulating React StrictMode double-mount cleanup)
    act(() => {
      root.unmount();
    });
    container.remove();

    await act(async () => {
      resolveSubscribe?.(unlistenSpy);
      await Promise.resolve();
    });

    expect(unlistenSpy).toHaveBeenCalledTimes(1);
    expect(handlerSpy).not.toHaveBeenCalled();
  });
});
