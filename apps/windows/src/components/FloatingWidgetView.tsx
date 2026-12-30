import {
  ChevronDown,
  ChevronUp,
  ExternalLink,
  GripVertical,
  Lock,
  Unlock,
} from "lucide-react";
import { useEffect } from "react";
import {
  DEFAULT_WIDGET_OPACITY,
  formatKoreanMonthOnly,
  formatTokenCount,
  formatUsd,
  MAX_WIDGET_OPACITY,
  MIN_WIDGET_OPACITY,
  WIDGET_RESIZE_GUARD_MIN_HEIGHT,
  WIDGET_RESIZE_GUARD_MIN_WIDTH,
} from "../core";
import type { UsagePulseState } from "../hooks/useUsagePulseState";
import {
  openDashboardWindow,
  saveWidgetSize,
  setWidgetClickThrough,
  setWidgetExpanded,
} from "../services/tauriBridge";
import { IconButton } from "./ui/IconButton";
import { WidgetCompactRow } from "./widget/WidgetCompactRow";
import { WidgetExpandedCard } from "./widget/WidgetExpandedCard";
import { WidgetExpandedFooter } from "./widget/WidgetExpandedFooter";
import { WidgetResizeHandles } from "./widget/WidgetResizeHandles";

interface FloatingWidgetViewProps {
  pulse: UsagePulseState;
}

export function FloatingWidgetView({ pulse }: FloatingWidgetViewProps) {
  const {
    accounts,
    snapshots,
    settings,
    settingsReady,
    accountsReady,
    loadError,
    actionStatus,
    runAction,
    reloadAll,
    tokenAnalytics,
    pollStatuses,
    isRefreshing,
    nowMs,
    applySettingsFromBackend,
    changeSettingsSoon,
    toggleCompactResetMode,
    toggleQuotaDisplayMode,
    triggerRefreshAll,
  } = pulse;

  const enabledAccounts = accounts.filter((a) => a.enabled);
  const emptyNotice = loadError ? (
    <button
      type="button"
      data-testid="widget-load-retry"
      title={loadError}
      onClick={() => void reloadAll()}
      className="text-[11px] text-rose-300 underline"
    >
      불러오지 못했습니다 · 다시 시도
    </button>
  ) : (
    <span className="text-[11px] text-slate-500">
      {!accountsReady
        ? "한도를 불러오는 중입니다..."
        : accounts.length > 0
          ? "모든 계정이 일시 중지되었습니다"
          : "대시보드에서 Claude · Gemini 계정을 연결하세요"}
    </span>
  );
  const expanded = settings.widgetExpanded;
  const isLocked = settings.widgetClickThrough;
  const opacity = Math.min(
    MAX_WIDGET_OPACITY,
    Math.max(MIN_WIDGET_OPACITY, settings.widgetOpacity || DEFAULT_WIDGET_OPACITY),
  );

  // Widget always displays the current calendar month's token cost & ROI (never switched by Dashboard).
  const currentMonthSummary = tokenAnalytics?.currentMonth;
  const currentMonthRoi = tokenAnalytics?.currentMonthRoiMultiplier ?? null;
  const currentMonthLabel = formatKoreanMonthOnly(
    tokenAnalytics?.currentMonthKey,
  );

  useEffect(() => {
    if (isLocked || !settingsReady) return;
    let timerId: number | undefined;
    const handleResize = () => {
      if (timerId !== undefined) {
        window.clearTimeout(timerId);
      }
      timerId = window.setTimeout(() => {
        const w = Math.round(window.innerWidth);
        const h = Math.round(window.innerHeight);
        if (
          w >= WIDGET_RESIZE_GUARD_MIN_WIDTH &&
          h >= WIDGET_RESIZE_GUARD_MIN_HEIGHT
        ) {
          void saveWidgetSize(w, h)
            .then((saved) => applySettingsFromBackend(saved))
            .catch(() => {});
        }
      }, 300);
    };
    window.addEventListener("resize", handleResize);
    return () => {
      window.removeEventListener("resize", handleResize);
      if (timerId !== undefined) {
        window.clearTimeout(timerId);
      }
    };
  }, [isLocked, settingsReady, applySettingsFromBackend]);

  const handleToggleExpand = () =>
    void runAction(async () => {
      applySettingsFromBackend(await setWidgetExpanded(!expanded));
    });

  const handleToggleClickThrough = () =>
    void runAction(async () => {
      applySettingsFromBackend(await setWidgetClickThrough(!isLocked));
    });

  return (
    <div
      style={{ opacity }}
      className="relative h-screen w-screen overflow-hidden p-1.5 select-none"
    >
      {/* 8-direction frameless resize handles (hidden and disabled when position lock is active) */}
      {!isLocked && <WidgetResizeHandles />}

      <div className="relative flex h-full w-full flex-col justify-between rounded-2xl border border-slate-700/80 bg-slate-950/92 px-3 py-2 text-slate-100 shadow-2xl backdrop-blur-md">
        {/* Top Bar (Draggable when unlocked + Controls) */}
        <div
          data-tauri-drag-region={!isLocked ? true : undefined}
          className="flex items-center justify-between gap-2"
        >
          <div
            data-tauri-drag-region={!isLocked ? true : undefined}
            className={`flex items-center gap-1.5 min-w-0 ${isLocked ? "" : "cursor-move"}`}
          >
            <GripVertical className="pointer-events-none h-3.5 w-3.5 shrink-0 text-slate-500" />
            <span className="pointer-events-none text-xs font-bold tracking-tight text-white">
              UsagePulse
            </span>
            {isLocked && (
              <span className="pointer-events-none rounded bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-amber-300">
                위치 잠금 (Ctrl+Shift+U)
              </span>
            )}
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {actionStatus && actionStatus.tone !== "success" && (
              <span
                role={actionStatus.tone === "error" ? "alert" : "status"}
                data-testid="widget-action-status"
                title={actionStatus.text}
                className={`rounded px-1.5 py-0.5 text-[10px] font-semibold ${
                  actionStatus.tone === "error"
                    ? "bg-rose-500/20 text-rose-300"
                    : "bg-sky-500/20 text-sky-300"
                }`}
              >
                {actionStatus.tone === "error" ? "오류" : "건너뜀"}
              </span>
            )}
            <span className="mr-1 text-[11px] tabular-nums text-slate-400">
              오늘{" "}
              {tokenAnalytics ? (
                <>
                  {formatTokenCount(tokenAnalytics.today.tokens.totalTokens)} ·{" "}
                  <span className="font-semibold text-emerald-400">
                    {formatUsd(tokenAnalytics.today.costUsd)}
                  </span>
                </>
              ) : (
                "—"
              )}
            </span>

            <IconButton
              size="sm"
              disabled={!settingsReady}
              onClick={handleToggleClickThrough}
              title="위치·크기 잠금 및 클릭 투과 (Ctrl+Shift+U)"
            >
              {isLocked ? (
                <Lock className="h-3.5 w-3.5 text-amber-400" />
              ) : (
                <Unlock className="h-3.5 w-3.5" />
              )}
            </IconButton>

            <IconButton
              size="sm"
              onClick={() => void openDashboardWindow()}
              title="전체 대시보드 열기"
            >
              <ExternalLink className="h-3.5 w-3.5" />
            </IconButton>

            <IconButton
              size="sm"
              disabled={!settingsReady}
              onClick={handleToggleExpand}
              title={expanded ? "컴팩트 바로 접기" : "상세 카드로 펼치기"}
            >
              {expanded ? (
                <ChevronUp className="h-3.5 w-3.5" />
              ) : (
                <ChevronDown className="h-3.5 w-3.5" />
              )}
            </IconButton>
          </div>
        </div>

        {/* COMPACT BAR VIEW */}
        {!expanded ? (
          <div
            data-tauri-drag-region={!isLocked ? true : undefined}
            className="mt-1 flex items-center gap-2 overflow-x-auto pb-0.5"
          >
            {enabledAccounts.length === 0 ? (
              emptyNotice
            ) : (
              enabledAccounts.map((acct) => (
                <WidgetCompactRow
                  key={acct.accountId}
                  account={acct}
                  snapshot={snapshots[acct.accountId]}
                  pollStatus={pollStatuses[acct.accountId]}
                  displayMode={settings.quotaDisplayMode}
                  compactResetMode={settings.compactResetMode}
                  onToggleCompactResetMode={toggleCompactResetMode}
                  nowMs={nowMs}
                />
              ))
            )}
          </div>
        ) : (
          /* EXPANDED CARD VIEW */
          <div className="mt-2 flex flex-1 flex-col justify-between overflow-hidden">
            <div className="flex-1 space-y-2.5 overflow-y-auto pr-1">
              {enabledAccounts.length === 0 && (
                <div className="py-4 text-center">{emptyNotice}</div>
              )}
              {enabledAccounts.map((acct) => (
                <WidgetExpandedCard
                  key={acct.accountId}
                  account={acct}
                  snapshot={snapshots[acct.accountId]}
                  pollStatus={pollStatuses[acct.accountId]}
                  displayMode={settings.quotaDisplayMode}
                  compactResetMode={settings.compactResetMode}
                  onToggleCompactResetMode={toggleCompactResetMode}
                  showPaceMarker={settings.showPaceMarker}
                  nowMs={nowMs}
                />
              ))}
            </div>

            <WidgetExpandedFooter
              currentMonthLabel={currentMonthLabel}
              currentMonthSummary={currentMonthSummary}
              currentMonthRoi={currentMonthRoi}
              opacity={opacity}
              quotaDisplayMode={settings.quotaDisplayMode}
              isRefreshing={isRefreshing}
              disabled={!settingsReady}
              onChangeOpacity={(next) => changeSettingsSoon({ widgetOpacity: next })}
              onToggleQuotaDisplayMode={toggleQuotaDisplayMode}
              onRefreshAll={() => void runAction(triggerRefreshAll)}
            />
          </div>
        )}

        {/* Subtle bottom-right resize grip visual indicator when unlocked */}
        {!isLocked && (
          <span
            aria-hidden="true"
            className="pointer-events-none absolute right-1.5 bottom-1.5 h-2.5 w-2.5 border-r-2 border-b-2 border-slate-600/70 rounded-br-sm"
          />
        )}
      </div>
    </div>
  );
}
