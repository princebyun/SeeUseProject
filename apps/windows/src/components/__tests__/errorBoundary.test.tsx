import { invoke } from "@tauri-apps/api/core";
import { afterEach, expect, it, vi } from "vitest";
import { ErrorBoundary } from "../ErrorBoundary";
import { mount } from "./testHelpers";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => undefined) }));

afterEach(() => {
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

it("replaces a view that fails to render and records the cause", () => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
  vi.spyOn(console, "error").mockImplementation(() => {});
  const Broken = () => {
    throw new Error("windows is undefined");
  };

  const view = mount(
    <ErrorBoundary>
      <Broken />
    </ErrorBoundary>,
  );

  expect(view.container.querySelector('[role="alert"]')?.textContent).toBe(
    "화면을 표시하지 못했습니다.다시 불러오기진단 로그 열기",
  );
  expect(invoke).toHaveBeenCalledWith("report_ui_error", {
    message: expect.stringContaining("windows is undefined"),
  });
  view.unmount();
});
