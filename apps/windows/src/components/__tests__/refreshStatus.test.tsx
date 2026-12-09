import { act } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountPollStatus,
  AccountQuotaSnapshot,
  ProviderAccount,
} from "../../types/models";
import { AccountQuotaCard } from "../AccountQuotaCard";
import { DashboardView } from "../DashboardView";
import { FloatingWidgetView } from "../FloatingWidgetView";
import { makePulse, mount } from "./testHelpers";

const NOW = "2026-12-07T05:48:00Z"; // 14:48 KST

const account: ProviderAccount = {
  accountId: "acct-1",
  provider: "claude",
  alias: "Personal",
  authMethod: "web_session",
  planLabel: "Claude Max (5x)",
  monthlySubscriptionUsd: 100,
  enabled: true,
  authStatus: "active",
  createdAt: "2026-12-07T00:00:00Z",
};

const snapshot: AccountQuotaSnapshot = {
  accountId: "acct-1",
  provider: "claude",
  fetchedAt: "2026-12-07T05:47:48Z", // 12s before NOW
  peakUsedPercent: 40,
  isStale: false,
  windows: [],
};

function makeStatus(overrides: Partial<AccountPollStatus> = {}): AccountPollStatus {
  return {
    accountId: "acct-1",
    configuredIntervalSeconds: 15,
    effectiveIntervalSeconds: 30,
    intervalFloorApplied: true,
    lastAttemptAt: "2026-12-07T05:47:48Z",
    nextPollAt: "2026-12-07T05:48:18Z", // 18s after NOW
    pollState: "scheduled",
    manualRefreshCooldownSeconds: 5,
    ...overrides,
  };
}

function renderCard(pollStatus?: AccountPollStatus) {
  return (
    <AccountQuotaCard
      account={account}
      snapshot={snapshot}
      displayMode="used"
      compactResetMode="datetime"
      onToggleCompactResetMode={() => {}}
      nowMs={Date.parse(NOW)}
      timeZone="Asia/Seoul"
      pollStatus={pollStatus}
    />
  );
}

describe("AccountQuotaCard refresh status line (UI_DATA_SPEC.md §7.2)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(NOW));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows refreshed-ago, live next-check countdown, and the floored interval", () => {
    const view = mount(renderCard(makeStatus()));
    const line = () =>
      view.container.querySelector('[data-testid="refresh-status-acct-1"]');

    expect(line()?.textContent).toContain("12초 전 갱신");
    expect(line()?.textContent).toContain("다음 확인 18초 후");
    expect(line()?.textContent).toContain("30초 주기(최소)");
    expect(line()?.getAttribute("title")).toContain("마지막 갱신 14:47");
    expect(line()?.getAttribute("title")).toContain("선택한 15초 대신 30초마다");

    act(() => {
      vi.advanceTimersByTime(5000);
    });
    expect(line()?.textContent).toContain("17초 전 갱신");
    expect(line()?.textContent).toContain("다음 확인 13초 후");

    act(() => {
      vi.advanceTimersByTime(14_000);
    });
    expect(line()?.textContent).toContain("확인 중…");

    view.unmount();
  });

  it("pings the status dot when a new poll attempt is reported", () => {
    const view = mount(renderCard(makeStatus()));
    const pulse = () =>
      view.container.querySelector('[data-testid="refresh-pulse-acct-1"]');
    expect(pulse()).toBeNull();

    view.rerender(
      renderCard(
        makeStatus({
          lastAttemptAt: "2026-12-07T05:48:18Z",
          nextPollAt: "2026-12-07T05:48:48Z",
        }),
      ),
    );
    expect(pulse()).not.toBeNull();

    act(() => {
      vi.advanceTimersByTime(1600);
    });
    expect(pulse()).toBeNull();

    view.unmount();
  });

  it("shows paused and backoff states without a countdown", () => {
    const view = mount(
      renderCard(makeStatus({ pollState: "paused", nextPollAt: null })),
    );
    const text = () =>
      view.container.querySelector('[data-testid="refresh-status-acct-1"]')
        ?.textContent ?? "";
    expect(text()).toContain("자동 갱신 중지");
    expect(text()).not.toContain("주기");

    view.rerender(
      renderCard(
        makeStatus({ pollState: "backoff", nextPollAt: "2026-12-07T06:10:00Z" }),
      ),
    );
    expect(text()).toContain("15:10 재시도 대기");

    view.unmount();
  });

  it("still shows the last refreshed time when no poll status is available", () => {
    const view = mount(renderCard(undefined));
    const text =
      view.container.querySelector('[data-testid="refresh-status-acct-1"]')
        ?.textContent ?? "";
    expect(text).toContain("12초 전 갱신");
    expect(text).not.toContain("다음 확인");
    view.unmount();
  });
});

describe("Dashboard polling selector floor hint (UI_DATA_SPEC.md §7.2.5)", () => {
  it("shows 'Claude 최소 30초' only while an active account is floored", () => {
    const floored = mount(
      <DashboardView
        pulse={makePulse({
          accounts: [account],
          snapshots: { "acct-1": snapshot },
          pollStatuses: { "acct-1": makeStatus() },
        })}
      />,
    );
    const hint = floored.container.querySelector(
      '[data-testid="polling-floor-hint"]',
    );
    expect(hint?.textContent).toBe("Claude 최소 30초");
    floored.unmount();

    const normal = mount(
      <DashboardView
        pulse={makePulse({
          accounts: [account],
          snapshots: { "acct-1": snapshot },
          pollStatuses: {
            "acct-1": makeStatus({
              configuredIntervalSeconds: 60,
              effectiveIntervalSeconds: 60,
              intervalFloorApplied: false,
            }),
          },
        })}
      />,
    );
    expect(
      normal.container.querySelector('[data-testid="polling-floor-hint"]'),
    ).toBeNull();
    normal.unmount();
  });
});

describe("Floating widget refresh status (T13.3)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(NOW));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  const basePulse = (widgetExpanded: boolean) =>
    makePulse({
      accounts: [account],
      snapshots: { "acct-1": snapshot },
      pollStatuses: { "acct-1": makeStatus() },
      nowMs: Date.parse(NOW),
      settings: {
        ...makePulse().settings,
        widgetExpanded,
      },
    });

  it("expanded cards show a live '12초 전 갱신' badge with next-check tooltip", () => {
    const view = mount(<FloatingWidgetView pulse={basePulse(true)} />);
    const badge = () =>
      view.container.querySelector('[data-testid="widget-refresh-acct-1"]');
    expect(badge()?.textContent).toContain("12초 전 갱신");
    const title = badge()?.getAttribute("title") ?? "";
    expect(title).toContain("마지막 갱신 ");
    expect(title).toContain("다음 확인 18초 후");
    expect(title).toContain("30초 주기(최소)");

    act(() => {
      vi.advanceTimersByTime(3000);
    });
    expect(badge()?.textContent).toContain("15초 전 갱신");
    view.unmount();
  });

  it("compact rows expose last refreshed / next check / interval on hover", () => {
    const view = mount(<FloatingWidgetView pulse={basePulse(false)} />);
    const row = view.container.querySelector(
      '[data-testid="widget-compact-row-acct-1"]',
    );
    const title = row?.getAttribute("title") ?? "";
    expect(title).toContain("마지막 갱신 ");
    expect(title).toContain("다음 확인 18초 후");
    expect(title).toContain("30초 주기(최소)");
    view.unmount();
  });
});