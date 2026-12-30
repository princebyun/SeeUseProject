import { act } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountPollStatus,
  AccountQuotaSnapshot,
  ProviderAccount,
} from "../../types/models";
import { formatSkippedRefreshes, resolveAccountStatus } from "../../core";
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
    configuredIntervalSeconds: 30,
    effectiveIntervalSeconds: 30,
    intervalFloorApplied: false,
    lastAttemptAt: "2026-12-07T05:47:48Z",
    nextPollAt: "2026-12-07T05:48:18Z", // 18s after NOW
    pollState: "scheduled",
    manualRefreshCooldownSeconds: 5,
    ...overrides,
  };
}

/** Claude Code (`cli_oauth`): 30s selected, floored to 1 minute, 60s manual cooldown (T15.1). */
const cliAccount: ProviderAccount = {
  ...account,
  accountId: "cli-1",
  alias: "Claude Code",
  authMethod: "cli_oauth",
};

function makeCliStatus(overrides: Partial<AccountPollStatus> = {}): AccountPollStatus {
  return makeStatus({
    accountId: "cli-1",
    effectiveIntervalSeconds: 60,
    intervalFloorApplied: true,
    nextPollAt: "2026-12-07T05:48:48Z", // 48s after NOW
    manualRefreshCooldownSeconds: 60,
    ...overrides,
  });
}

function renderCard(
  pollStatus?: AccountPollStatus,
  cardAccount: ProviderAccount = account,
) {
  return (
    <AccountQuotaCard
      account={cardAccount}
      snapshot={{ ...snapshot, accountId: cardAccount.accountId }}
      displayMode="used"
      compactResetMode="datetime"
      onToggleCompactResetMode={() => {}}
      nowMs={Date.parse(NOW)}
      timeZone="Asia/Seoul"
      pollStatus={pollStatus}
      onRefreshAccount={() => {}}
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

  it("shows refreshed-ago, live next-check countdown, and the selected interval", () => {
    const view = mount(renderCard(makeStatus()));
    const line = () =>
      view.container.querySelector('[data-testid="refresh-status-acct-1"]');

    expect(line()?.textContent).toContain("12초 전 갱신");
    expect(line()?.textContent).toContain("다음 확인 18초 후");
    expect(line()?.textContent).toContain("30초 주기");
    expect(line()?.textContent).not.toContain("(최소)");
    expect(line()?.getAttribute("title")).toBe("마지막 갱신 14:47");
    expect(
      view.container
        .querySelector('[data-testid="refresh-account-acct-1"]')
        ?.getAttribute("title"),
    ).toBe("이 계정 즉시 새로고침 (5초 쿨다운)");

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

  it("explains the Claude Code 1-minute floor and its 1-minute manual cooldown (T14.3)", () => {
    const view = mount(renderCard(makeCliStatus(), cliAccount));
    const line = view.container.querySelector('[data-testid="refresh-status-cli-1"]');

    expect(line?.textContent).toContain("다음 확인 48초 후");
    expect(line?.textContent).toContain("1분 주기(최소)");
    expect(line?.getAttribute("title")).toContain(
      "선택한 30초 대신 1분마다 조회합니다 (요청 제한(429) 보호를 위한 최소 간격)",
    );
    expect(
      view.container
        .querySelector('[data-testid="refresh-account-cli-1"]')
        ?.getAttribute("title"),
    ).toBe("이 계정 즉시 새로고침 (1분 쿨다운)");
    view.unmount();
  });

  it("adds the claude.ai login tip only to rate-limited Claude Code cards", () => {
    const backoffUntil = "2026-12-07T06:10:00Z";
    const limitedCli: ProviderAccount = {
      ...cliAccount,
      authStatus: "rate_limited",
      backoffUntil,
    };
    const view = mount(
      renderCard(
        makeCliStatus({ pollState: "backoff", nextPollAt: backoffUntil }),
        limitedCli,
      ),
    );
    const tip = view.container.querySelector('[data-testid="rate-limit-tip-cli-1"]');
    expect(view.container.textContent).toContain("429 요청 제한");
    expect(tip?.textContent).toContain("최소 1분 간격으로 조회합니다");
    expect(tip?.textContent).toContain("Claude 내장 WebView 로그인(claude.ai)");
    view.unmount();

    const limitedWeb: ProviderAccount = {
      ...account,
      authStatus: "rate_limited",
      backoffUntil,
    };
    const web = mount(renderCard(makeStatus({ pollState: "backoff" }), limitedWeb));
    expect(web.container.textContent).toContain("429 요청 제한");
    expect(
      web.container.querySelector('[data-testid="rate-limit-tip-acct-1"]'),
    ).toBeNull();
    web.unmount();
  });

  it("points to the security program only below a connection failure of a remote account", () => {
    const tipOf = (target: ProviderAccount, errorMessage: string) => {
      const view = mount(
        <AccountQuotaCard
          account={{ ...target, authStatus: "error" }}
          snapshot={{ ...snapshot, isStale: true, errorMessage }}
          displayMode="used"
          compactResetMode="datetime"
          onToggleCompactResetMode={() => {}}
          nowMs={Date.parse(NOW)}
          timeZone="Asia/Seoul"
        />,
      );
      const text = view.container.querySelector(
        `[data-testid="connection-tip-${target.accountId}"]`,
      )?.textContent;
      view.unmount();
      return text;
    };

    expect(tipOf(cliAccount, "네트워크 연결 실패")).toBe(
      "인터넷이 되는데도 계속 실패하면, 보안 프로그램이 띄운 연결 허용 창에서 UsagePulse를 허용하세요. 새 버전은 처음 켤 때 다시 물어볼 수 있습니다.",
    );
    expect(tipOf(cliAccount, "서버 오류 (HTTP 503)")).toBeUndefined();
    expect(
      tipOf(
        { ...account, provider: "gemini", authMethod: "antigravity_local" },
        "네트워크 연결 실패",
      ),
    ).toBeUndefined();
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

  it("omits '방금 갱신' / '마지막 갱신' for never-succeeded stale_empty snapshots (RS-2 / §7.1)", () => {
    const staleEmpty: AccountQuotaSnapshot = {
      accountId: "acct-1",
      provider: "claude",
      fetchedAt: "",
      peakUsedPercent: 0,
      isStale: true,
      errorMessage: "Antigravity를 실행하면 갱신됩니다",
      windows: [],
    };
    const view = mount(
      <AccountQuotaCard
        account={account}
        snapshot={staleEmpty}
        displayMode="used"
        compactResetMode="datetime"
        onToggleCompactResetMode={() => {}}
        nowMs={Date.parse(NOW)}
        timeZone="Asia/Seoul"
        pollStatus={makeStatus()}
      />,
    );
    const line = view.container.querySelector('[data-testid="refresh-status-acct-1"]');
    expect(line?.textContent).not.toContain("갱신");
    expect(line?.textContent).toContain("다음 확인 18초 후");
    expect(line?.getAttribute("title")).toBeNull();

    // Legacy on-disk stale_empty snapshots with a stamped timestamp are also suppressed.
    view.rerender(
      <AccountQuotaCard
        account={account}
        snapshot={{ ...staleEmpty, fetchedAt: NOW }}
        displayMode="used"
        compactResetMode="datetime"
        onToggleCompactResetMode={() => {}}
        nowMs={Date.parse(NOW)}
        timeZone="Asia/Seoul"
        pollStatus={makeStatus()}
      />,
    );
    expect(line?.textContent).not.toContain("방금 갱신");
    expect(line?.getAttribute("title")).toBeNull();
    view.unmount();
  });
});

describe("Dashboard polling selector floor hint (UI_DATA_SPEC.md §7.2.5)", () => {
  it("shows 'Claude Code 최소 1분' only while an active account is floored", () => {
    const floored = mount(
      <DashboardView
        pulse={makePulse({
          accounts: [account, cliAccount],
          snapshots: {
            "acct-1": snapshot,
            "cli-1": { ...snapshot, accountId: "cli-1" },
          },
          pollStatuses: { "acct-1": makeStatus(), "cli-1": makeCliStatus() },
        })}
      />,
    );
    const hint = floored.container.querySelector(
      '[data-testid="polling-floor-hint"]',
    );
    expect(hint?.textContent).toBe("Claude Code 최소 1분");
    floored.unmount();

    const paused = mount(
      <DashboardView
        pulse={makePulse({
          accounts: [cliAccount],
          snapshots: { "cli-1": { ...snapshot, accountId: "cli-1" } },
          pollStatuses: {
            "cli-1": makeCliStatus({ pollState: "paused", nextPollAt: null }),
          },
        })}
      />,
    );
    expect(
      paused.container.querySelector('[data-testid="polling-floor-hint"]'),
    ).toBeNull();
    paused.unmount();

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
    expect(title).toContain("30초 주기");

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
    expect(title).toContain("30초 주기");
    view.unmount();
  });
});

describe("refresh explanations (UI_DATA_SPEC §7.2.8 & §7.5)", () => {
  const state = {
    accounts: [account, { ...account, accountId: "acct-2", alias: "Work" }],
    revision: 1, snapshots: {},
    settings: makePulse().settings,
  };

  it("names the skipped accounts, the reason and when a refresh is possible", () => {
    const explain = (skipped: Parameters<typeof formatSkippedRefreshes>[0]["skipped"]) =>
      formatSkippedRefreshes({ state, skipped }, NOW, "Asia/Seoul");

    expect(explain([])).toBeNull();
    expect(
      explain([
        { accountId: "acct-1", reason: "rate_limited", retryAt: "2026-12-07T05:53:00Z" },
        { accountId: "acct-2", reason: "cooldown", retryAt: "2026-12-07T05:48:41.500Z" },
      ]),
    ).toBe(
      "새로고침을 건너뛰었습니다: Personal (요청 제한 중 · 14:53 이후 가능), Work (방금 조회함 · 42초 뒤 가능)",
    );
    expect(explain([{ accountId: "acct-1", reason: "in_progress", retryAt: null }])).toBe(
      "새로고침을 건너뛰었습니다: Personal (이미 조회하는 중)",
    );
  });

  it("puts the cause of a failure into the banner", () => {
    const { banner } = resolveAccountStatus(
      {
        ...account,
        authStatus: "error",
        lastSuccessAt: "2026-12-07T05:30:00Z",
        backoffUntil: "2026-12-07T05:49:00Z",
      },
      { ...snapshot, isStale: true, errorMessage: "네트워크 연결 실패" },
      Date.parse(NOW),
      "Asia/Seoul",
    );
    expect(banner?.cardText).toBe(
      "조회 오류 — 네트워크 연결 실패 · 마지막 성공 14:30 · 14:49 이후 자동 재시도",
    );
    expect(banner?.widgetBannerText).toBe(
      "조회 오류 · 네트워크 연결 실패 · 마지막 14:30 · 14:49 재시도",
    );
  });
});
