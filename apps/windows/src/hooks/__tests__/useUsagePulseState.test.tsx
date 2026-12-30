import { act } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, type MountedHarness } from "../../components/__tests__/testHelpers";
import { DEFAULT_SETTINGS } from "../../services/tauriBridge";
import { TAURI_EVENTS, type AppSettings } from "../../types/models";
import { useUsagePulseState, type UsagePulseState } from "../useUsagePulseState";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

const SAVED: AppSettings = {
  ...DEFAULT_SETTINGS,
  usdToKrwRate: 1385,
  widgetOpacity: 0.5,
  quotaDisplayMode: "remaining",
};

type Handler = (args?: Record<string, unknown>) => unknown;

/** Never settles: stands for a slow backend call (e.g. the first local token scan). */
const pending = () => new Promise<never>(() => {});

let view: MountedHarness | null = null;
let pulse: UsagePulseState;

function Probe() {
  pulse = useUsagePulseState();
  return null;
}

function mockBackend(overrides: Record<string, Handler>) {
  const handlers: Record<string, Handler> = {
    get_persisted_state: () => ({ accounts: [], snapshots: {}, settings: SAVED }),
    get_pricing_catalog: () => null,
    get_local_token_analytics: pending,
    detect_local_cli_credentials: () => ({}),
    detect_antigravity: () => ({}),
    get_poll_status: () => [],
    ...overrides,
  };
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    const handler = handlers[command];
    if (!handler) throw new Error(`unexpected command ${command}`);
    return handler(args as Record<string, unknown> | undefined);
  });
}

async function renderHook() {
  view = mount(<Probe />);
  await act(async () => {});
}

describe("useUsagePulseState settings", () => {
  beforeEach(() => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
  });
  afterEach(() => {
    view?.unmount();
    view = null;
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    vi.mocked(invoke).mockReset();
  });

  it("applies saved settings without waiting for the token scan", async () => {
    mockBackend({});
    await renderHook();
    expect(pulse.settingsReady).toBe(true);
    expect(pulse.settings.usdToKrwRate).toBe(1385);
  });

  it("stays not ready while the saved state has not arrived", async () => {
    mockBackend({ get_persisted_state: pending });
    await renderHook();
    expect(pulse.settingsReady).toBe(false);
  });

  it("reports a failed load and recovers on retry without waiting for optional parts", async () => {
    let broken = true;
    mockBackend({
      get_persisted_state: () => {
        if (broken) throw new Error("state locked");
        return { accounts: [], snapshots: {}, settings: SAVED };
      },
      get_pricing_catalog: pending,
      detect_antigravity: pending,
    });
    await renderHook();
    expect(pulse.accountsReady).toBe(false);
    expect(pulse.loadError).toContain("state locked");

    broken = false;
    await act(async () => pulse.reloadAll());
    expect(pulse.accountsReady).toBe(true);
    expect(pulse.loadError).toBeNull();
  });

  it("shows why a control without its own error text failed", async () => {
    mockBackend({
      patch_app_settings: () => {
        throw new Error("disk full");
      },
      refresh_all_quotas: () => {
        throw new Error("backend stopped");
      },
    });
    await renderHook();
    await act(async () => pulse.toggleQuotaDisplayMode());
    expect(pulse.actionStatus).toEqual({
      tone: "error",
      text: "설정을 저장하지 못했습니다. (disk full)",
    });
    expect(pulse.settings.quotaDisplayMode).toBe("remaining");

    await act(async () => pulse.runAction(pulse.triggerRefreshAll));
    expect(pulse.actionStatus?.text).toBe("backend stopped");
    expect(pulse.isRefreshing).toBe(false);
  });

  it("applies events of the backend and keeps token values when a later scan fails", async () => {
    const handlers = new Map<string, (event: { payload: unknown }) => void>();
    vi.mocked(listen).mockImplementation(async (name, handler) => {
      handlers.set(name, handler as (event: { payload: unknown }) => void);
      return () => handlers.delete(name);
    });
    const emit = (name: string, payload: unknown) =>
      act(async () => handlers.get(name)?.({ payload }));
    let scan: Handler = () => ({ selectedMonthKey: "2026-12" });
    const months: unknown[] = [];
    mockBackend({
      get_persisted_state: pending,
      get_local_token_analytics: (args) => {
        months.push(args?.monthKey);
        return scan();
      },
    });
    await renderHook();
    expect(pulse.accountsReady).toBe(false);

    const account = { accountId: "a", alias: "Work" };
    await emit(TAURI_EVENTS.QUOTAS_UPDATED, {
      accounts: [account],
      snapshots: {},
      settings: SAVED,
    });
    expect(pulse.accountsReady).toBe(true);
    expect(pulse.accounts).toEqual([account]);
    await emit(TAURI_EVENTS.POLL_STATUS_UPDATED, [{ accountId: "a", pollState: "paused" }]);
    expect(pulse.pollStatuses.a.pollState).toBe("paused");

    scan = () => {
      throw new Error("log unreadable");
    };
    await act(async () => pulse.selectTokenMonth("2026-10"));
    expect(months.at(-1)).toBe("2026-10");
    expect(pulse.tokenAnalyticsError).toContain("log unreadable");
    expect(pulse.tokenAnalytics?.selectedMonthKey).toBe("2026-12");

    vi.mocked(listen).mockResolvedValue(() => {});
  });

  it("sends only the changed fields and keeps the backend's merged result", async () => {
    const patches: unknown[] = [];
    mockBackend({
      patch_app_settings: (args) => {
        patches.push(args?.patch);
        return { ...SAVED, ...(args?.patch as object) };
      },
    });
    await renderHook();
    await act(async () => {
      await pulse.updateSettings({ showPaceMarker: false });
    });
    expect(patches).toEqual([{ showPaceMarker: false }]);
    expect(pulse.settings.showPaceMarker).toBe(false);
    expect(pulse.settings.usdToKrwRate).toBe(1385);
  });

  it("restores the previous value when saving fails", async () => {
    mockBackend({
      patch_app_settings: () => {
        throw new Error("disk full");
      },
    });
    await renderHook();
    let failure: unknown;
    await act(async () => {
      failure = await pulse
        .updateSettings({ quotaDisplayMode: "used" })
        .catch((err: unknown) => err);
    });
    expect(String(failure)).toContain("disk full");
    expect(pulse.settings.quotaDisplayMode).toBe("remaining");
  });
});
