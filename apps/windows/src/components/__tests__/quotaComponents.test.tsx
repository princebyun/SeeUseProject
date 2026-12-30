import { act } from "react";
import { describe, expect, it, vi } from "vitest";
import { useTauriEvent } from "../../hooks/useUsagePulseState";
import { DEFAULT_SETTINGS } from "../../services/tauriBridge";
import {
  TAURI_EVENTS,
  type AccountQuotaSnapshot,
  type SettingsPatch,
  type LocalTokenAnalytics,
  type ProviderAccount,
} from "../../types/models";
import { AccountQuotaCard } from "../AccountQuotaCard";
import { DashboardView } from "../DashboardView";
import { FloatingWidgetView } from "../FloatingWidgetView";
import { QuotaBarWithPace } from "../QuotaBarWithPace";
import { TokenAnalyticsPanel } from "../TokenAnalyticsPanel";
import { changeSelect, makePeriod, makePulse, mount } from "./testHelpers";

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
    const nowMs = Date.parse("2026-12-07T05:48:00Z"); // 14:48 KST
    const view = mount(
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

    const text = view.container.textContent ?? "";
    expect(text).toContain("Personal");
    expect(text).toContain("경고"); // Peak 88% -> critical badge even in remaining mode!
    expect(text).toContain("12% 남음");
    expect(text).toContain("오늘 오후 4:30 (1h 42m 후)");
    expect(text).toContain("12/11(금) 오전 10:00");
    expect(
      view.container.querySelector('[data-testid="pace-marker-five_hour"]'),
    ).not.toBeNull();

    view.unmount();
  });

  it("hides Pace Marker tick, verdict badge, and elapsed % when showPaceMarker is false", () => {
    const nowMs = Date.parse("2026-12-07T05:48:00Z"); // 14:48 KST
    const verdictLabels = ["안정적 여유", "적정 속도", "소진 빠름"];

    const card = (showPaceMarker: boolean) => (
      <AccountQuotaCard
        account={mockAccount}
        snapshot={mockSnapshot}
        displayMode="used"
        compactResetMode="datetime"
        onToggleCompactResetMode={() => {}}
        nowMs={nowMs}
        timeZone="Asia/Seoul"
        showPaceMarker={showPaceMarker}
      />
    );

    // Baseline: setting on -> all three pace elements present for 5h & 7d.
    const view = mount(card(true));
    let text = view.container.textContent ?? "";
    expect(
      view.container.querySelectorAll('[data-testid^="pace-marker-"]').length,
    ).toBe(2);
    expect(text).toContain("시간 경과");
    expect(verdictLabels.some((label) => text.includes(label))).toBe(true);

    // Setting off -> tick, verdict badge, and elapsed % all hidden.
    view.rerender(card(false));
    text = view.container.textContent ?? "";
    expect(view.container.querySelector('[data-testid^="pace-marker-"]')).toBeNull();
    expect(text).not.toContain("시간 경과");
    for (const label of verdictLabels) {
      expect(text).not.toContain(label);
    }
    // Quota values and reset times are unaffected.
    expect(text).toContain("88% 사용");
    expect(text).toContain("오늘 오후 4:30 (1h 42m 후)");

    view.unmount();
  });

  it("renders WTFSSMT 7-day bars, USD & KRW API equivalent costs, and ROI badge", () => {
    const monthPeriod = makePeriod(
      {
        inputTokens: 4_000_000,
        outputTokens: 1_200_000,
        cacheReadTokens: 20_000_000,
        thinkingTokens: 400_000,
      },
      342.0,
      485_640,
    );
    const mockAnalytics: LocalTokenAnalytics = {
      scannedAt: "2026-12-08T03:00:00Z",
      todayDateKey: "2026-12-08",
      weekStartDateKey: "2026-12-07",
      currentMonthKey: "2026-12",
      selectedMonthKey: "2026-12",
      availableMonths: ["2026-12"],
      today: makePeriod(
        {
          inputTokens: 120_000,
          outputTokens: 45_000,
          cacheReadTokens: 800_000,
          thinkingTokens: 15_000,
        },
        14.5,
        20_590,
      ),
      week7d: makePeriod(
        {
          inputTokens: 900_000,
          outputTokens: 300_000,
          cacheReadTokens: 4_000_000,
          thinkingTokens: 100_000,
        },
        88.25,
        125_315,
      ),
      month30d: monthPeriod,
      currentMonth: monthPeriod,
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
          tokens: makePeriod(
            {
              inputTokens: 2_000_000,
              outputTokens: 500_000,
              cacheReadTokens: 10_000_000,
              thinkingTokens: 500_000,
            },
            30.0,
            42_600,
          ).tokens,
          costUsd: 30.0,
          costKrw: 42_600,
          isEstimatedRate: false,
        },
        {
          modelId: "claude-opus-9",
          displayName: "claude-opus-9",
          provider: "claude",
          tokens: makePeriod({ inputTokens: 1_000 }, 1.0, 1_420).tokens,
          costUsd: 1.0,
          costKrw: 1_420,
          isEstimatedRate: true,
        },
      ],
      monthlySubscriptionTotalUsd: 100,
      roiMultiplier: 3.42,
    };

    const view = mount(
      <TokenAnalyticsPanel
        analytics={mockAnalytics}
        usdToKrwRate={1420}
        pricingUpdatedAt="2026-12-30"
        onOpenPricingModal={() => {}}
      />,
    );

    const text = view.container.textContent ?? "";
    expect(text).toContain("구독 ROI 3.42x");
    expect(text).toContain("$342.00");
    expect(text).toContain("₩485,640");
    expect(text).toContain("Gemini 4 Carbon");
    expect(text).toContain("단가표 기준일 2026-12-30");
    // Only the model that is missing from the price table is marked.
    expect(text.match(/추정 단가/g)).toHaveLength(1);
    expect(text).toContain("claude-opus-9추정 단가");
    expect(text).toContain(
      "다른 기기와 연동되지 않으며, 현재 장비에서 사용한 로컬 토큰만 집계·환산합니다.",
    );
    const weekdayStrip = Array.from(
      view.container.querySelectorAll('[data-testid="weekday-initial"]'),
    )
      .map((el) => el.textContent)
      .join("");
    expect(weekdayStrip).toBe("WTFSSMT");

    view.unmount();
  });

  it("renders Antigravity stale snapshot with last known Gemini pool, notice banner, and no Pace Marker", () => {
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

    const view = mount(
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

    const text = view.container.textContent ?? "";
    expect(text).toContain("Antigravity");
    expect(text).toContain("Gemini 통합 한도");
    expect(text).toContain("67.5% 사용");
    expect(text).toContain("Antigravity를 실행하면 갱신됩니다");
    expect(view.container.querySelector('[data-testid^="pace-marker-"]')).toBeNull();

    view.unmount();
  });

  it("renders scan error instead of empty-state text when local token analytics fails", () => {
    const view = mount(
      <TokenAnalyticsPanel
        analytics={null}
        errorMessage="JSON serialization error: expected value"
        usdToKrwRate={1420}
        onOpenPricingModal={() => {}}
      />,
    );

    const text = view.container.textContent ?? "";
    expect(text).toContain(
      "로컬 토큰 집계 실패: JSON serialization error: expected value",
    );
    expect(text).not.toContain(
      "아직 감지된 로컬 Claude Code / Gemini CLI 토큰 로그가 없습니다.",
    );
    expect(
      view.container.querySelector('[data-testid="token-analytics-error"]'),
    ).not.toBeNull();

    view.unmount();
  });

  it("renders 위치 잠금 button on dashboard and toggles FloatingWidgetView resize handles on lock", () => {
    const lockedPulse = (locked: boolean) =>
      makePulse({
        accounts: [mockAccount],
        snapshots: { [mockAccount.accountId]: mockSnapshot },
        settings: { ...DEFAULT_SETTINGS, widgetClickThrough: locked },
      });

    // Dashboard: unlocked -> "위치 잠금" (never "위젯 투과")
    const view = mount(<DashboardView pulse={lockedPulse(false)} />);
    expect(
      view.container.querySelector('[data-testid="widget-position-lock-button"]')
        ?.textContent,
    ).toBe("위치 잠금");
    expect(view.container.textContent).not.toContain("위젯 투과");

    // Dashboard: locked -> "위치 잠금중"
    view.rerender(<DashboardView pulse={lockedPulse(true)} />);
    expect(
      view.container.querySelector('[data-testid="widget-position-lock-button"]')
        ?.textContent,
    ).toBe("위치 잠금중");

    // FloatingWidget: unlocked -> 8 mouse resize handles present
    view.rerender(<FloatingWidgetView pulse={lockedPulse(false)} />);
    expect(
      view.container.querySelectorAll('[data-testid^="widget-resize-"]').length,
    ).toBe(8);

    // FloatingWidget: locked -> 0 resize handles, position lock badge shown
    view.rerender(<FloatingWidgetView pulse={lockedPulse(true)} />);
    expect(
      view.container.querySelectorAll('[data-testid^="widget-resize-"]').length,
    ).toBe(0);
    expect(view.container.textContent).toContain("위치 잠금 (Ctrl+Shift+U)");

    view.unmount();
  });

  it("keeps setting controls disabled until the saved settings are loaded", () => {
    const view = mount(
      <DashboardView pulse={makePulse({ settingsReady: false })} />,
    );
    const controls = () =>
      view.container.querySelector<HTMLFieldSetElement>(
        '[data-testid="settings-controls"]',
      );
    expect(controls()?.disabled).toBe(true);
    view.rerender(<DashboardView pulse={makePulse()} />);
    expect(controls()?.disabled).toBe(false);
    view.unmount();
  });

  it("tells loading, failure and an empty account list apart (T23.6)", () => {
    const NO_ACCOUNTS = "연결된 AI 계정이 없습니다";
    const reloadAll = vi.fn().mockResolvedValue(undefined);
    const view = mount(
      <DashboardView pulse={makePulse({ accountsReady: false })} />,
    );
    const text = () => view.container.textContent ?? "";
    expect(text()).toContain("계정과 한도를 불러오는 중입니다");
    expect(text()).not.toContain(NO_ACCOUNTS);
    // Tokens are still being counted: no "$0.00" that looks like a result.
    expect(text()).toContain("로컬 토큰을 집계하는 중입니다");
    expect(text()).not.toContain("$0.00");

    const failed = { accountsReady: false, loadError: "disk error", reloadAll };
    view.rerender(<DashboardView pulse={makePulse(failed)} />);
    expect(text()).toContain("계정과 한도를 불러오지 못했습니다. (disk error)");
    expect(text()).not.toContain(NO_ACCOUNTS);
    const retry = view.container.querySelector<HTMLButtonElement>(
      '[data-testid="dashboard-load-error"] button',
    );
    act(() => retry?.click());
    expect(reloadAll).toHaveBeenCalledTimes(1);

    view.rerender(<DashboardView pulse={makePulse()} />);
    expect(text()).toContain(NO_ACCOUNTS);

    view.rerender(<FloatingWidgetView pulse={makePulse({ accountsReady: false })} />);
    expect(text()).toContain("한도를 불러오는 중입니다");
    view.rerender(<FloatingWidgetView pulse={makePulse(failed)} />);
    act(() =>
      view.container
        .querySelector<HTMLButtonElement>('[data-testid="widget-load-retry"]')
        ?.click(),
    );
    expect(reloadAll).toHaveBeenCalledTimes(2);
    view.rerender(
      <FloatingWidgetView
        pulse={makePulse({
          accounts: [{ ...mockAccount, enabled: false }],
          actionStatus: { tone: "error", text: "설정을 저장하지 못했습니다." },
        })}
      />,
    );
    expect(text()).toContain("모든 계정이 일시 중지되었습니다");
    expect(
      view.container.querySelector('[data-testid="widget-action-status"]')
        ?.getAttribute("title"),
    ).toContain("저장하지 못했습니다");

    view.unmount();
  });

  it("renders dashboard polling interval selector with 30s default and saves customized selection", () => {
    const updates: SettingsPatch[] = [];
    const pulse = makePulse({
      accounts: [mockAccount],
      snapshots: { [mockAccount.accountId]: mockSnapshot },
      changeSettings: (patch) => {
        updates.push(patch);
      },
    });

    const view = mount(<DashboardView pulse={pulse} />);
    const select = view.container.querySelector(
      '[data-testid="polling-interval-select"]',
    ) as HTMLSelectElement | null;
    expect(select).not.toBeNull();
    expect(select?.value).toBe("30");
    // T14.1: the `15초` option is gone; 30s is the shortest selectable interval.
    expect(Array.from(select?.options ?? []).map((o) => o.textContent)).toEqual(
      ["30초", "60초", "3분"],
    );

    changeSelect(select!, "60");
    expect(updates).toEqual([
      { pollingIntervalSeconds: 60, pollingIntervalCustomized: true },
    ]);

    view.unmount();
  });

  it("supports switching calendar months in TokenAnalyticsPanel while FloatingWidgetView stays pinned to currentMonth", () => {
    const selectedMonths: Array<string | null> = [];
    const octAnalytics: LocalTokenAnalytics = {
      scannedAt: "2026-12-08T03:00:00Z",
      todayDateKey: "2026-12-08",
      weekStartDateKey: "2026-12-07",
      currentMonthKey: "2026-12",
      selectedMonthKey: "2026-10",
      availableMonths: ["2026-12", "2026-11", "2026-10", "2026-09"],
      today: makePeriod({ inputTokens: 1000, outputTokens: 200 }, 1.5, 2_130),
      week7d: makePeriod({ inputTokens: 5000, outputTokens: 1000 }, 7.25, 10_295),
      // Selected month = October ($50)
      month30d: makePeriod({ inputTokens: 100_000, outputTokens: 20_000 }, 50.0, 71_000),
      // Current month = December ($342) — widget MUST pin to this!
      currentMonth: makePeriod(
        { inputTokens: 900_000, outputTokens: 200_000 },
        342.0,
        485_640,
      ),
      dailyBars7d: [],
      byModel30d: [],
      monthlySubscriptionTotalUsd: 100,
      roiMultiplier: 0.5,
      currentMonthRoiMultiplier: 3.42,
    };

    const view = mount(
      <TokenAnalyticsPanel
        analytics={octAnalytics}
        selectedMonthKey="2026-10"
        onSelectMonth={(m) => selectedMonths.push(m)}
        usdToKrwRate={1420}
        onOpenPricingModal={() => {}}
      />,
    );

    const panelText = view.container.textContent ?? "";
    expect(panelText).toContain("오늘 (12/08)");
    expect(panelText).toContain("이번 주 (12/07~)");
    expect(panelText).toContain("2026년 10월");
    expect(panelText).toContain("10월 구독 ROI 0.50x");
    expect(panelText).toContain("$50.00");

    const monthSelect = view.container.querySelector(
      '[data-testid="token-month-select"]',
    ) as HTMLSelectElement | null;
    expect(monthSelect).not.toBeNull();
    expect(monthSelect?.value).toBe("2026-10");
    expect(
      Array.from(monthSelect?.options ?? []).map((o) => o.textContent),
    ).toEqual(["2026년 12월 (당월)", "2026년 11월", "2026년 10월", "2026년 9월"]);

    // Switching back to current month ("2026-12") passes null (default current month)
    changeSelect(monthSelect!, "2026-12");
    expect(selectedMonths).toEqual([null]);

    // Expanded FloatingWidgetView MUST display December's currentMonth ($342.00 / ROI 3.42x), NOT October ($50.00)
    const widgetPulse = makePulse({
      accounts: [mockAccount],
      snapshots: { [mockAccount.accountId]: mockSnapshot },
      settings: { ...DEFAULT_SETTINGS, widgetExpanded: true },
      tokenAnalytics: octAnalytics,
      selectedTokenMonth: "2026-10",
      nowMs: Date.parse("2026-12-08T03:00:00Z"),
    });

    view.rerender(<FloatingWidgetView pulse={widgetPulse} />);
    const widgetText = view.container.textContent ?? "";
    expect(widgetText).toContain("12월 누적 API 환산:");
    expect(widgetText).toContain("$342.00");
    expect(widgetText).toContain("ROI 3.42x");
    expect(widgetText).not.toContain("$50.00");

    view.unmount();
  });

  it("renders 429 staleness details, disabled refresh during backoff, dimmed past-reset bar, and widget warnings (F2 / D9)", () => {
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

    const view = mount(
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

    const cardText = view.container.textContent ?? "";
    expect(cardText).toContain("429 요청 제한 — 마지막 성공 12/08 14:00 · 08:58 이후 재시도");
    expect(cardText).toContain("리셋 지남 · 08:58 자동 재시도");
    expect(cardText).not.toContain("곧 리셋");
    expect(cardText).toContain("마지막 값 50% 사용");
    expect(
      view.container.querySelector('[data-testid="threshold-badge-claude-cli-1"]')
        ?.textContent,
    ).toBe("리셋 지남");
    expect(
      view.container.querySelector('[data-testid="pace-marker-five_hour"]'),
    ).toBeNull();
    expect(
      view.container.querySelector('[data-testid="quota-bar-fill-five_hour"]')
        ?.className,
    ).toContain("bg-slate-600/60");
    expect(
      (
        view.container.querySelector(
          '[data-testid="refresh-account-claude-cli-1"]',
        ) as HTMLButtonElement | null
      )?.disabled,
    ).toBe(true);

    const makeWidgetPulse = (expanded: boolean) =>
      makePulse({
        accounts: [rlAccount],
        snapshots: { [rlAccount.accountId]: stalePastSnap },
        settings: { ...DEFAULT_SETTINGS, widgetExpanded: expanded },
        nowMs,
      });

    // Floating widget compact bar shows stale badge + 리셋 지남
    view.rerender(<FloatingWidgetView pulse={makeWidgetPulse(false)} />);
    expect(
      view.container.querySelector('[data-testid="widget-stale-badge-claude-cli-1"]')
        ?.textContent,
    ).toBe("429");
    expect(view.container.textContent).toContain("리셋 지남");

    // Floating widget expanded card shows 429 banner even though authStatus !== "active"
    view.rerender(<FloatingWidgetView pulse={makeWidgetPulse(true)} />);
    expect(
      view.container.querySelector('[data-testid="widget-stale-banner-claude-cli-1"]')
        ?.textContent,
    ).toContain("429 요청 제한");
    expect(view.container.textContent).toContain("리셋 지남");
    expect(view.container.textContent).toContain("마지막 50%");

    view.unmount();
  });

  it("renders '리셋 시각 미정' from core formatter when resetsAt is null and shows 5초 쿨다운 tooltip (B7 / B8)", () => {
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

    const view = mount(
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

    expect(view.container.textContent).toContain("리셋 시각 미정");
    const refreshBtn = view.container.querySelector(
      '[data-testid="refresh-account-acct-1"]',
    ) as HTMLButtonElement | null;
    expect(refreshBtn?.title).toContain("5초 쿨다운");
    expect(refreshBtn?.title).not.toContain("15초 쿨다운");

    view.unmount();
  });

  it("useTauriEvent unsubscribes immediately if unmounted before listen() resolves (W5 StrictMode leak fix)", async () => {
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

    const view = mount(<Harness />);
    expect(fakeSubscribe).toHaveBeenCalledTimes(1);

    // Unmount BEFORE subscribe resolves (simulating React StrictMode double-mount cleanup)
    view.unmount();

    await act(async () => {
      resolveSubscribe?.(unlistenSpy);
      await Promise.resolve();
    });

    expect(unlistenSpy).toHaveBeenCalledTimes(1);
    expect(handlerSpy).not.toHaveBeenCalled();
  });

  it("renders exhaustion forecast on over-pace QuotaBarWithPace (full & compact) and hides when showPaceMarker=false (T19.5)", () => {
    const nowMs = Date.parse("2026-12-07T05:00:00Z"); // 14:00 KST
    const overPaceWindow = {
      windowId: "five_hour",
      label: "5h 세션 한도",
      shortLabel: "5h",
      windowKind: "rolling_5h" as const,
      cycleDurationSeconds: 18_000,
      usedPercent: 75,
      remainingPercent: 25,
      resetsAt: "2026-12-07T07:30:00Z", // 16:30 KST
      modelTag: null,
    };

    const view = mount(
      <QuotaBarWithPace
        window={overPaceWindow}
        displayMode="used"
        nowMs={nowMs}
        timeZone="Asia/Seoul"
        showPaceMarker
      />,
    );
    const fullForecast = view.container.querySelector(
      '[data-testid="exhaustion-forecast-five_hour"]',
    );
    expect(fullForecast?.textContent).toBe(
      "이 속도면 14:50 소진 (리셋 1h 40m 전)",
    );

    // Compact mode (Floating Widget expanded card) shows concise forecast with full tooltip.
    view.rerender(
      <QuotaBarWithPace
        window={overPaceWindow}
        displayMode="used"
        nowMs={nowMs}
        compact
        timeZone="Asia/Seoul"
        showPaceMarker
      />,
    );
    const compactForecast = view.container.querySelector(
      '[data-testid="exhaustion-forecast-compact-five_hour"]',
    ) as HTMLElement | null;
    expect(compactForecast?.textContent).toBe("이 속도면 14:50 소진");
    expect(compactForecast?.title).toBe("이 속도면 14:50 소진 (리셋 1h 40m 전)");

    // Turning off showPaceMarker hides forecast together with pace marker (§4.3).
    view.rerender(
      <QuotaBarWithPace
        window={overPaceWindow}
        displayMode="used"
        nowMs={nowMs}
        timeZone="Asia/Seoul"
        showPaceMarker={false}
      />,
    );
    expect(
      view.container.querySelector('[data-testid="exhaustion-forecast-five_hour"]'),
    ).toBeNull();

    view.unmount();
  });
});
