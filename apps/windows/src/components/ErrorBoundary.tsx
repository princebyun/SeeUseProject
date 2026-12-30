import { Component, type ErrorInfo, type ReactNode } from "react";
import { toErrorMessage } from "../core/errors";
import { openDiagnosticLog, reportUiError } from "../services/tauriBridge";

const BUTTON_CLASS =
  "rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 font-medium text-white hover:bg-slate-700";

/** Shows a way back instead of an empty window when a component fails to render. */
export class ErrorBoundary extends Component<
  { children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    reportUiError(`${toErrorMessage(error)}${info.componentStack ?? ""}`);
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <div
        role="alert"
        className="flex h-screen flex-col items-center justify-center gap-2 overflow-auto bg-slate-950 p-3 text-center text-xs text-slate-300"
      >
        <p>화면을 표시하지 못했습니다.</p>
        <div className="flex gap-2">
          <button
            type="button"
            className={BUTTON_CLASS}
            onClick={() => window.location.reload()}
          >
            다시 불러오기
          </button>
          <button
            type="button"
            className={BUTTON_CLASS}
            onClick={() => void openDiagnosticLog().catch(() => {})}
          >
            진단 로그 열기
          </button>
        </div>
      </div>
    );
  }
}
