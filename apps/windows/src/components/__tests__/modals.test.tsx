import { act } from "react";
import ReactDOM from "react-dom/client";
import { describe, expect, it, vi } from "vitest";
import {
  DEFAULT_SETTINGS,
  type PricingCatalogPayload,
} from "../../services/tauriBridge";
import type { AppSettings, ProviderAccount } from "../../types/models";
import { AccountManagerModal } from "../AccountManagerModal";
import { PricingSettingsModal } from "../PricingSettingsModal";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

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
    { id: "claude_pro", provider: "claude", label: "Claude Pro", monthlyUsd: 20 },
    { id: "claude_max_5x", provider: "claude", label: "Claude Max (5x)", monthlyUsd: 100 },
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
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);

    const savedPatches: Array<Partial<AppSettings>> = [];
    const onClose = vi.fn();
    const onSave = async (patch: Partial<AppSettings>) => {
      savedPatches.push(patch);
      return { ...DEFAULT_SETTINGS, ...patch };
    };

    // 1. Mount closed with initial defaults
    act(() => {
      root.render(
        <PricingSettingsModal
          open={false}
          settings={{ ...DEFAULT_SETTINGS, pollingIntervalSeconds: 30, usdToKrwRate: 1420 }}
          catalog={MOCK_CATALOG}
          onSave={onSave}
          onClose={onClose}
        />,
      );
    });
    expect(container.querySelector('[role="dialog"]')).toBeNull();

    // 2. Open later after settings updated on backend (KRW 1510, saved model price override 12)
    const updatedSettings: AppSettings = {
      ...DEFAULT_SETTINGS,
      pollingIntervalSeconds: 30,
      usdToKrwRate: 1510,
      customModelPricing: {
        "claude-opus-5-5": { inputPerMillionUsd: 12 },
      },
    };
    act(() => {
      root.render(
        <PricingSettingsModal
          open
          settings={updatedSettings}
          catalog={MOCK_CATALOG}
          onSave={onSave}
          onClose={onClose}
        />,
      );
    });

    const dialog = container.querySelector('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(container.textContent).not.toContain("폴링 간격");

    const krwInput = container.querySelector(
      '[data-testid="pricing-krw-input"]',
    ) as HTMLInputElement;
    expect(krwInput.value).toBe("1510");

    const modelInInput = container.querySelector(
      '[data-testid="pricing-input-claude-opus-5-5"]',
    ) as HTMLInputElement;
    expect(modelInInput.value).toBe("12");

    // 3. Submit form and confirm pollingIntervalSeconds is NOT touched and saved override is preserved
    const form = container.querySelector("form")!;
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

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("AccountManagerModal opens directly into initialEditingAccount's edit row even after mounting closed (B2)", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = ReactDOM.createRoot(container);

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
      detectedCli: { claudeCliFound: false, geminiCliFound: false },
      antigravityDetection: { installed: false, running: false, lsVersion: null },
      catalog: MOCK_CATALOG,
      onChanged: async () => {},
      onClose: () => {},
    };

    // Mount closed with null initialEditingAccount (exact DashboardView mount state)
    act(() => {
      root.render(
        <AccountManagerModal
          {...baseProps}
          open={false}
          initialEditingAccount={null}
        />,
      );
    });
    expect(container.querySelector('[role="dialog"]')).toBeNull();

    // Open targeting acctB -> acctB's edit row opens immediately with its values
    act(() => {
      root.render(
        <AccountManagerModal
          {...baseProps}
          open
          initialEditingAccount={acctB}
        />,
      );
    });
    expect(
      container.querySelector('[data-testid="account-edit-row-acct-b"]'),
    ).not.toBeNull();
    expect(
      container.querySelector('[data-testid="account-edit-row-acct-a"]'),
    ).toBeNull();
    expect(
      (container.querySelector('[data-testid="edit-account-alias"]') as HTMLInputElement).value,
    ).toBe("Antigravity");
    expect(
      (container.querySelector('[data-testid="edit-account-usd"]') as HTMLInputElement).value,
    ).toBe("19.99");

    // Close and reopen targeting acctA -> switches cleanly to acctA
    act(() => {
      root.render(
        <AccountManagerModal
          {...baseProps}
          open={false}
          initialEditingAccount={null}
        />,
      );
    });
    act(() => {
      root.render(
        <AccountManagerModal
          {...baseProps}
          open
          initialEditingAccount={acctA}
        />,
      );
    });
    expect(
      container.querySelector('[data-testid="account-edit-row-acct-a"]'),
    ).not.toBeNull();
    expect(
      (container.querySelector('[data-testid="edit-account-alias"]') as HTMLInputElement).value,
    ).toBe("Personal");

    act(() => {
      root.unmount();
    });
    container.remove();
  });
});
