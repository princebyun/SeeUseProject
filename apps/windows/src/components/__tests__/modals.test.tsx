import { act } from "react";
import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { useAsyncAction } from "../../hooks/useAsyncAction";
import {
  DEFAULT_SETTINGS,
  EMPTY_ANTIGRAVITY_DETECTION,
  EMPTY_DETECTED_CLI,
  normalizeSettings,
  type PricingCatalogPayload,
} from "../../services/tauriBridge";
import type { AppSettings, ProviderAccount } from "../../types/models";
import { AccountManagerModal } from "../AccountManagerModal";
import { AlertSettingsModal } from "../AlertSettingsModal";
import { AutostartButton } from "../AutostartButton";
import { DashboardView } from "../DashboardView";
import { PricingSettingsModal } from "../PricingSettingsModal";
import { makePulse, mount } from "./testHelpers";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue(undefined),
}));

const MOCK_CATALOG: PricingCatalogPayload = {
  schemaVersion: 1,
  updatedAt: "2026-12-09",
  currencyDefaults: { usdToKrw: 1420 },
  models: [
    {
      id: "claude-opus-5-5",
      provider: "claude",
      displayName: "Claude Opus 5.5",
      inputPerMillionUsd: 15,
      outputPerMillionUsd: 75,
      cacheWritePerMillionUsd: 18.75,
      cacheReadPerMillionUsd: 1.5,
      matchPrefixes: ["claude-opus-5-5"],
    },
  ],
  subscriptionPresets: [
    { id: "claude_pending", provider: "claude", label: "Claude Pro / Max", monthlyUsd: 20, isPlaceholder: true },
    { id: "claude_pro", provider: "claude", label: "Claude Pro", monthlyUsd: 20 },
    { id: "claude_team", provider: "claude", label: "Claude Team", monthlyUsd: 30 },
    { id: "claude_max_5x", provider: "claude", label: "Claude Max (5x)", monthlyUsd: 100 },
    { id: "gemini_ai_pro", provider: "gemini", label: "Google AI Pro", monthlyUsd: 19.99 },
    { id: "gemini_ai_ultra", provider: "gemini", label: "Google AI Ultra", monthlyUsd: 249.99 },
  ],
  fallbackPricing: {
    claude: {
      inputPerMillionUsd: 3,
      outputPerMillionUsd: 15,
      cacheWritePerMillionUsd: 3.75,
      cacheReadPerMillionUsd: 0.3,
    },
    gemini: {
      inputPerMillionUsd: 1.25,
      outputPerMillionUsd: 10,
      cacheWritePerMillionUsd: 0.31,
      cacheReadPerMillionUsd: 0.31,
    },
  },
};

describe("Modal shell & form re-seeding fixes (B1, B2, D5, W1)", () => {
  it("PricingSettingsModal seeds fresh settings on open, removes polling input, and never overwrites pollingIntervalSeconds (B1 / D5)", async () => {
    const savedPatches: Array<Partial<AppSettings>> = [];
    const onClose = vi.fn();
    const onSave = async (patch: Partial<AppSettings>) => {
      savedPatches.push(patch);
      return { ...DEFAULT_SETTINGS, ...patch };
    };

    // 1. Mount closed with initial defaults
    const view = mount(
      <PricingSettingsModal
        open={false}
        settings={{ ...DEFAULT_SETTINGS, pollingIntervalSeconds: 30, usdToKrwRate: 1420 }}
        catalog={MOCK_CATALOG}
        onSave={onSave}
        onClose={onClose}
      />,
    );
    expect(view.container.querySelector('[role="dialog"]')).toBeNull();

    // 2. Open later after settings updated on backend (KRW 1510, saved model price override 12)
    const updatedSettings: AppSettings = {
      ...DEFAULT_SETTINGS,
      pollingIntervalSeconds: 30,
      usdToKrwRate: 1510,
      customModelPricing: {
        "claude-opus-5-5": { inputPerMillionUsd: 12 },
      },
    };
    view.rerender(
      <PricingSettingsModal
        open
        settings={updatedSettings}
        catalog={MOCK_CATALOG}
        onSave={onSave}
        onClose={onClose}
      />,
    );

    expect(view.container.querySelector('[role="dialog"]')).not.toBeNull();
    expect(view.container.textContent).not.toContain("폴링 간격");

    const krwInput = view.container.querySelector(
      '[data-testid="pricing-krw-input"]',
    ) as HTMLInputElement;
    expect(krwInput.value).toBe("1510");

    const modelInInput = view.container.querySelector(
      '[data-testid="pricing-input-claude-opus-5-5"]',
    ) as HTMLInputElement;
    expect(modelInInput.value).toBe("12");

    // 3. Submit form and confirm pollingIntervalSeconds is NOT touched and saved override is preserved
    const form = view.container.querySelector("form")!;
    await act(async () => {
      form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });

    expect(savedPatches).toEqual([
      {
        usdToKrwRate: 1510,
        customModelPricing: {
          "claude-opus-5-5": { inputPerMillionUsd: 12 },
        },
      },
    ]);
    expect("pollingIntervalSeconds" in savedPatches[0]).toBe(false);
    expect(onClose).toHaveBeenCalledTimes(1);

    // 4. Escape key triggers onClose
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    });
    expect(onClose).toHaveBeenCalledTimes(2);

    view.unmount();
  });

  it("AccountManagerModal opens directly into initialEditingAccount's edit row even after mounting closed (B2)", () => {
    const acctA: ProviderAccount = {
      accountId: "acct-a",
      provider: "claude",
      alias: "Personal",
      authMethod: "web_session",
      planLabel: "Claude Pro",
      monthlySubscriptionUsd: 20,
      enabled: true,
      authStatus: "active",
      createdAt: "2026-12-08T00:00:00Z",
    };
    const acctB: ProviderAccount = {
      accountId: "acct-b",
      provider: "gemini",
      alias: "Antigravity",
      authMethod: "antigravity_local",
      planLabel: "Google AI Pro",
      monthlySubscriptionUsd: 19.99,
      enabled: true,
      authStatus: "active",
      createdAt: "2026-12-08T00:00:00Z",
    };

    const baseProps = {
      accounts: [acctA, acctB],
      detectedCli: { ...EMPTY_DETECTED_CLI },
      antigravityDetection: { ...EMPTY_ANTIGRAVITY_DETECTION },
      catalog: MOCK_CATALOG,
      onChanged: async () => {},
      onClose: () => {},
    };

    // Mount closed with null initialEditingAccount (exact DashboardView mount state)
    const view = mount(
      <AccountManagerModal
        {...baseProps}
        open={false}
        initialEditingAccount={null}
      />,
    );
    expect(view.container.querySelector('[role="dialog"]')).toBeNull();

    // Open targeting acctB -> acctB's edit row opens immediately with its values
    view.rerender(
      <AccountManagerModal
        {...baseProps}
        open
        initialEditingAccount={acctB}
      />,
    );
    expect(
      view.container.querySelector('[data-testid="account-edit-row-acct-b"]'),
    ).not.toBeNull();
    expect(
      view.container.querySelector('[data-testid="account-edit-row-acct-a"]'),
    ).toBeNull();
    expect(
      (view.container.querySelector('[data-testid="edit-account-alias"]') as HTMLInputElement).value,
    ).toBe("Antigravity");
    expect(
      (view.container.querySelector('[data-testid="edit-account-usd"]') as HTMLInputElement).value,
    ).toBe("19.99");

    // Close and reopen targeting acctA -> switches cleanly to acctA
    view.rerender(
      <AccountManagerModal
        {...baseProps}
        open={false}
        initialEditingAccount={null}
      />,
    );
    view.rerender(
      <AccountManagerModal
        {...baseProps}
        open
        initialEditingAccount={acctA}
      />,
    );
    expect(
      view.container.querySelector('[data-testid="account-edit-row-acct-a"]'),
    ).not.toBeNull();
    expect(
      (view.container.querySelector('[data-testid="edit-account-alias"]') as HTMLInputElement).value,
    ).toBe("Personal");

    view.unmount();
  });

  it("AccountManagerModal lists only non-placeholder Claude presets and forwards selected preset to WebView login (WC-2)", async () => {
    const invokeMock = vi.mocked(invoke);
    invokeMock.mockClear();

    const view = mount(
      <AccountManagerModal
        open
        accounts={[]}
        detectedCli={{ ...EMPTY_DETECTED_CLI }}
        antigravityDetection={{ ...EMPTY_ANTIGRAVITY_DETECTION }}
        catalog={MOCK_CATALOG}
        initialEditingAccount={null}
        onChanged={async () => {}}
        onClose={() => {}}
      />,
    );

    const select = view.container.querySelector(
      '[data-testid="claude-plan-preset-select"]',
    ) as HTMLSelectElement;
    const optionValues = Array.from(select.options).map((o) => o.value);
    expect(optionValues).toEqual([
      "auto",
      "claude_pro",
      "claude_team",
      "claude_max_5x",
    ]);
    expect(select.value).toBe("auto");
    expect(optionValues).not.toContain("gemini_ai_pro");
    expect(optionValues).not.toContain("claude_pending");

    // Untouched select -> no preset, so the first poll detects the plan (T22.6).
    const loginBtn = view.container.querySelector(
      '[data-testid="claude-webview-login-btn"]',
    ) as HTMLButtonElement;
    await act(async () => {
      loginBtn.click();
    });
    expect(invokeMock).toHaveBeenCalledWith("open_claude_webview_login", {
      alias: "Personal",
      planPresetId: null,
      accountId: null,
    });

    // Pick `claude_team` and click WebView login -> forwards `{ alias, planPresetId: "claude_team" }`
    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(
        HTMLSelectElement.prototype,
        "value",
      )?.set;
      setter?.call(select, "claude_team");
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(select.value).toBe("claude_team");

    await act(async () => {
      loginBtn.click();
    });

    expect(invokeMock).toHaveBeenCalledWith("open_claude_webview_login", {
      alias: "Personal",
      planPresetId: "claude_team",
      accountId: null,
    });

    view.unmount();
  });

  it("an expired web account logs in again as the same account (T23.1)", async () => {
    const invokeMock = vi.mocked(invoke);
    invokeMock.mockClear();
    const expired: ProviderAccount = {
      accountId: "acct-exp",
      provider: "claude",
      alias: "Work",
      authMethod: "web_session",
      planLabel: "Claude Pro",
      monthlySubscriptionUsd: 20,
      enabled: true,
      authStatus: "auth_expired",
      createdAt: "2026-12-08T00:00:00Z",
    };
    const pulse = makePulse({
      accounts: [expired, { ...expired, accountId: "ok", authStatus: "active" }],
    });
    function Dashboard() {
      const { status, run } = useAsyncAction();
      return (
        <DashboardView pulse={{ ...pulse, actionStatus: status, runAction: run }} />
      );
    }
    const view = mount(<Dashboard />);
    expect(view.container.querySelector('[data-testid="relogin-ok"]')).toBeNull();
    const relogin = view.container.querySelector(
      '[data-testid="relogin-acct-exp"]',
    ) as HTMLButtonElement;
    await act(async () => relogin.click());
    expect(invokeMock).toHaveBeenCalledWith("open_claude_webview_login", {
      alias: "Work",
      planPresetId: null,
      accountId: "acct-exp",
    });

    // A failure (for example a login window that is already open) is shown, not swallowed.
    invokeMock.mockRejectedValueOnce("이미 열려 있는 Claude 로그인 창이 있습니다.");
    await act(async () => relogin.click());
    expect(
      view.container.querySelector('[data-testid="dashboard-action-status"]')
        ?.textContent,
    ).toContain("이미 열려 있는");

    view.unmount();
  });

  it("an account card pauses, resumes and switches the organization (T23.5)", async () => {
    const invokeMock = vi.mocked(invoke);
    const byTestId = (id: string) =>
      document.querySelector(`[data-testid="${id}"]`) as HTMLButtonElement | null;
    const web: ProviderAccount = {
      accountId: "web",
      provider: "claude",
      alias: "Work",
      organizationId: "org-1",
      authMethod: "web_session",
      planLabel: "Claude Pro",
      monthlySubscriptionUsd: 20,
      enabled: true,
      authStatus: "active",
      createdAt: "2026-12-08T00:00:00Z",
    };
    const paused: ProviderAccount = {
      ...web,
      accountId: "paused",
      authMethod: "cli_oauth",
      enabled: false,
    };
    const view = mount(
      <DashboardView pulse={makePulse({ accounts: [web, paused] })} />,
    );

    expect(byTestId("threshold-badge-paused")?.textContent).toBe("일시 중지");
    expect(byTestId("refresh-account-paused")?.disabled).toBe(true);
    expect(byTestId("select-organization-paused")).toBeNull();
    expect(view.container.textContent).toContain("자동 갱신과 알림이 멈춰 있습니다");

    invokeMock.mockClear();
    await act(async () => byTestId("toggle-enabled-web")?.click());
    expect(invokeMock).toHaveBeenLastCalledWith("set_account_enabled", {
      accountId: "web",
      enabled: false,
    });
    await act(async () => byTestId("toggle-enabled-paused")?.click());
    expect(invokeMock).toHaveBeenLastCalledWith("set_account_enabled", {
      accountId: "paused",
      enabled: true,
    });

    // The list failed to load: the reason is shown and the user can retry.
    invokeMock.mockRejectedValueOnce("조직 목록을 불러오지 못했습니다.");
    await act(async () => byTestId("select-organization-web")?.click());
    expect(byTestId("organization-error")?.textContent).toContain("불러오지 못했습니다");

    const team = { id: "org-2", name: "Team", planLabel: "Claude Team" };
    invokeMock.mockResolvedValueOnce([
      { id: "org-1", name: "Personal", planLabel: null },
      team,
    ]);
    await act(async () => byTestId("organization-error")?.querySelector("button")?.click());
    expect(byTestId("organization-org-1")?.disabled).toBe(true);
    await act(async () => byTestId("organization-org-2")?.click());
    expect(invokeMock).toHaveBeenLastCalledWith("select_claude_organization", {
      accountId: "web",
      organization: team,
    });
    expect(byTestId("organization-org-2")).toBeNull();

    view.unmount();
  });

  it("AutostartButton shows what Windows has registered and keeps it when a change fails", async () => {
    const invokeMock = vi.mocked(invoke);
    let registered = true;
    let broken = false;
    invokeMock.mockImplementation(async (command, args) => {
      if (command === "set_autostart") {
        if (broken) throw new Error("denied");
        registered = (args as { enabled: boolean }).enabled;
      }
      return registered;
    });
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const failures: string[] = [];
    const view = mount(
      <AutostartButton
        runAction={async (fn) => {
          await fn().catch((err: Error) => failures.push(err.message));
        }}
      />,
    );
    try {
      const button = view.container.querySelector("button")!;
      const click = () => act(async () => button.click());
      expect(button.disabled).toBe(true);
      await act(async () => {});
      expect(button.disabled).toBe(false);
      expect(button.textContent).toBe("자동 시작 켜짐");

      await click();
      expect(registered).toBe(false);
      expect(button.getAttribute("aria-pressed")).toBe("false");

      broken = true;
      await click();
      expect(failures).toEqual(["denied"]);
      expect(button.getAttribute("aria-pressed")).toBe("false");
    } finally {
      view.unmount();
      delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
      invokeMock.mockReset().mockResolvedValue(undefined);
    }
  });

  it("AccountManagerModal deletes an account only after confirmation and blocks repeat clicks while busy (T20.2)", async () => {
    const invokeMock = vi.mocked(invoke);
    invokeMock.mockClear();
    const account: ProviderAccount = {
      accountId: "acct-del",
      provider: "claude",
      alias: "Work",
      authMethod: "web_session",
      planLabel: "Claude Pro",
      monthlySubscriptionUsd: 20,
      enabled: true,
      authStatus: "active",
      createdAt: "2026-12-08T00:00:00Z",
    };
    const onChanged = vi.fn().mockResolvedValue(undefined);
    const view = mount(
      <AccountManagerModal
        open
        accounts={[account]}
        detectedCli={{ ...EMPTY_DETECTED_CLI }}
        antigravityDetection={{ ...EMPTY_ANTIGRAVITY_DETECTION }}
        catalog={MOCK_CATALOG}
        initialEditingAccount={null}
        onChanged={onChanged}
        onClose={() => {}}
      />,
    );
    const button = (testId: string) =>
      view.container.querySelector(
        `[data-testid="${testId}"]`,
      ) as HTMLButtonElement;

    // Trash button only asks; cancel leaves the account alone
    act(() => button("delete-account-acct-del").click());
    expect(button("confirm-delete-row-acct-del").textContent).toContain("Work");
    act(() => button("confirm-delete-cancel").click());
    expect(button("confirm-delete-row-acct-del")).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();

    // Confirm deletes once; buttons stay disabled until the request settles
    let finishDelete!: () => void;
    invokeMock.mockImplementationOnce(
      () => new Promise<void>((resolve) => (finishDelete = resolve)),
    );
    act(() => button("delete-account-acct-del").click());
    act(() => button("confirm-delete-submit").click());
    expect(button("confirm-delete-submit").disabled).toBe(true);
    expect(button("delete-account-acct-del").disabled).toBe(true);
    act(() => button("confirm-delete-submit").click());

    await act(async () => finishDelete());
    expect(invokeMock.mock.calls).toEqual([
      ["delete_account", { accountId: "acct-del" }],
    ]);
    expect(onChanged).toHaveBeenCalledTimes(1);
    expect(button("confirm-delete-row-acct-del")).toBeNull();

    view.unmount();
  });

  it("AlertSettingsModal toggles threshold & reset alerts and normalizeSettings defaults missing legacy flags to true (T19.2)", async () => {
    const legacy = normalizeSettings({ pollingIntervalSeconds: 30 });
    expect(legacy.thresholdAlertsEnabled).toBe(true);
    expect(legacy.resetCompletedAlertsEnabled).toBe(true);

    const patches: Array<Partial<AppSettings>> = [];
    const onUpdate = async (patch: Partial<AppSettings>) => {
      patches.push(patch);
      return { ...DEFAULT_SETTINGS, ...patch };
    };
    const onClose = vi.fn();

    const view = mount(
      <AlertSettingsModal
        open
        settings={DEFAULT_SETTINGS}
        onUpdate={onUpdate}
        onClose={onClose}
      />,
    );

    const thresholdSwitch = view.container.querySelector(
      '[data-testid="toggle-threshold-alerts"]',
    ) as HTMLButtonElement;
    const resetSwitch = view.container.querySelector(
      '[data-testid="toggle-reset-alerts"]',
    ) as HTMLButtonElement;
    expect(thresholdSwitch.getAttribute("aria-checked")).toBe("true");
    expect(resetSwitch.getAttribute("aria-checked")).toBe("true");

    await act(async () => {
      thresholdSwitch.click();
      resetSwitch.click();
    });

    expect(patches).toEqual([
      { thresholdAlertsEnabled: false },
      { resetCompletedAlertsEnabled: false },
    ]);

    view.unmount();
  });
});
