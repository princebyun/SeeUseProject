import { act } from "react";
import ReactDOM from "react-dom/client";
import { describe, expect, it } from "vitest";
import type { AccountQuotaSnapshot, ProviderAccount } from "../../types/models";
import { AccountQuotaCard } from "../AccountQuotaCard";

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
});
