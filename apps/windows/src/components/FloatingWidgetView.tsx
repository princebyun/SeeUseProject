import {
  ChevronDown,
  ChevronUp,
  ExternalLink,
  GripVertical,
  Lock,
  RefreshCw,
  Unlock,
} from "lucide-react";
import { useEffect } from "react";
import {
  DEFAULT_WIDGET_OPACITY,
  formatKoreanMonthOnly,
  formatKrw,
  formatRoi,
  formatShortLocalTime,
  formatTokenCount,
  formatUsd,
  isResetPast,
  MAX_WIDGET_OPACITY,
  MIN_WIDGET_OPACITY,
  resolveDisplayPercentage,
  resolveEffectiveFetchedAt,
  SLIDER_MIN_WIDGET_OPACITY,
  WIDGET_RESIZE_GUARD_MIN_HEIGHT,
  WIDGET_RESIZE_GUARD_MIN_WIDTH,
  type StaleContext,
} from "../core";
import type { UsagePulseState } from "../hooks/useUsagePulseState";
import {
  openDashboardWindow,
  saveWidgetSize,
  setWidgetClickThrough,
  setWidgetExpanded,
  startWidgetResizeDragging,
  type WidgetResizeDirection,
} from "../services/tauriBridge";
import type { AccountQuotaSnapshot, ProviderAccount } from "../types/models";
import { QuotaBarWithPace } from "./QuotaBarWithPace";
import { buildRefreshTooltip, RefreshAgoBadge } from "./RefreshStatusLine";
import { ResetTimeDisplay } from "./ResetTimeDisplay";
import { IconButton } from "./ui/IconButton";
import { NoticeBanner, type NoticeTone } from "./ui/NoticeBanner";
import { isDeprecatedAuth, ProviderDot } from "./ui/ProviderMeta";

const RESIZE_HANDLES: ReadonlyArray<{
  dir: WidgetResizeDirection;
  className: string;
}> = [
  { dir: "North", className: "top-0 left-2.5 right-2.5 h-1.5 cursor-ns-resize" },
  { dir: "South", className: "bottom-0 left-2.5 right-2.5 h-1.5 cursor-ns-resize" },
  { dir: "West", className: "left-0 top-2.5 bottom-2.5 w-1.5 cursor-ew-resize" },
  { dir: "East", className: "right-0 top-2.5 bottom-2.5 w-1.5 cursor-ew-resize" },
  { dir: "NorthWest", className: "top-0 left-0 h-2.5 w-2.5 cursor-nwse-resize" },
  { dir: "NorthEast", className: "top-0 right-0 h-2.5 w-2.5 cursor-nesw-resize" },
  { dir: "SouthWest", className: "bottom-0 left-0 h-2.5 w-2.5 cursor-nesw-resize" },
  { dir: "SouthEast", className: "bottom-0 right-0 h-3 w-3 cursor-nwse-resize" },
];

interface FloatingWidgetViewProps {
  pulse: UsagePulseState;
}

interface WidgetStaleInfo {
  badgeText: string;
  bannerText: string;
  badgeClass: string;
  bannerTone: NoticeTone;
  staleContext: StaleContext;
}

function buildWidgetStaleInfo(
  acct: ProviderAccount,
  snap: AccountQuotaSnapshot | undefined,
  nowMs: number,
): WidgetStaleInfo | null {
  const isNonFresh = Boolean(snap?.isStale || acct.authStatus !== "active");
  if (!isNonFresh) return null;

  const lastSuccess = formatShortLocalTime(acct.lastSuccessAt, nowMs);
  const retryTime = formatShortLocalTime(acct.backoffUntil, nowMs);
  const staleContext: StaleContext = {
    isStale: true,
    authStatus: acct.authStatus,
    authMethod: acct.authMethod,
    provider: acct.provider,
    backoffUntil: acct.backoffUntil,
    errorMessage: snap?.errorMessage,
  };

  if (acct.authStatus === "rate_limited") {
    const parts = [
      lastSuccess ? `마지막 ${lastSuccess}` : null,
      retryTime ? `${retryTime} 재시도` : "자동 재시도 대기",
    ].filter(Boolean);
    return {
      badgeText: "429",
      bannerText: `429 요청 제한 · ${parts.join(" · ")}`,
      badgeClass: "border-amber-500/40 bg-amber-500/15 text-amber-300",
      bannerTone: "amber",
      staleContext,
    };
  }

  if (acct.authStatus === "auth_expired") {
    const msg = isDeprecatedAuth(acct.authMethod)
      ? "지원 종료 · 계정 삭제 필요"
      : "인증 만료 · 다시 로그인 필요";
    return {
      badgeText: "만료",
      bannerText: lastSuccess ? `${msg} · 마지막 ${lastSuccess}` : msg,
      badgeClass: "border-rose-500/40 bg-rose-500/15 text-rose-300",
      bannerTone: "rose",
      staleContext,
    };
  }

  if (acct.authStatus === "error") {
    const parts = [
      lastSuccess ? `마지막 ${lastSuccess}` : null,
      retryTime ? `${retryTime} 재시도` : "연결 확인 후 재시도",
    ].filter(Boolean);
    return {
      badgeText: "오류",
      bannerText: `조회 오류 · ${parts.join(" · ")}`,
      badgeClass: "border-rose-500/40 bg-rose-500/15 text-rose-300",
      bannerTone: "rose",
      staleContext,
    };
  }

  const baseMsg = snap?.errorMessage || "이전 스냅샷 표시 중";
  return {
    badgeText: "지연",
    bannerText: lastSuccess ? `${baseMsg} · 마지막 ${lastSuccess}` : baseMsg,
    badgeClass: "border-sky-500/40 bg-sky-500/15 text-sky-300",
    bannerTone: "sky",
    staleContext,
  };
}

export function FloatingWidgetView({ pulse }: FloatingWidgetViewProps) {
  const {
    accounts,
    snapshots,
    settings,
    tokenAnalytics,
    pollStatuses,
    isRefreshing,
    nowMs,
    applySettingsFromBackend,
    updateSettings,
    toggleCompactResetMode,
    toggleQuotaDisplayMode,
    triggerRefreshAll,
  } = pulse;

  const enabledAccounts = accounts.filter((a) => a.enabled);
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
    if (isLocked) return;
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
  }, [isLocked, applySettingsFromBackend]);

  const handleToggleExpand = async () => {
    const saved = await setWidgetExpanded(!expanded);
    applySettingsFromBackend(saved);
  };

  const handleToggleClickThrough = async () => {
    const saved = await setWidgetClickThrough(!isLocked);
    applySettingsFromBackend(saved);
  };

  return (
    <div
      style={{ opacity }}
      className="relative h-screen w-screen overflow-hidden p-1.5 select-none"
    >
      {/* 8-direction frameless resize handles (hidden and disabled when position lock is active) */}
      {!isLocked &&
        RESIZE_HANDLES.map((handle) => (
          <div
            key={handle.dir}
            data-testid={`widget-resize-${handle.dir}`}
            onMouseDown={(e) => {
              if (e.button !== 0) return;
              e.preventDefault();
              e.stopPropagation();
              void startWidgetResizeDragging(handle.dir);
            }}
            className={`fixed z-50 ${handle.className}`}
          />
        ))}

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
            <span className="mr-1 text-[11px] tabular-nums text-slate-400">
              오늘 {formatTokenCount(tokenAnalytics?.today.tokens.totalTokens ?? 0)} ·{" "}
              <span className="font-semibold text-emerald-400">
                {formatUsd(tokenAnalytics?.today.costUsd ?? 0)}
              </span>
            </span>

            <IconButton
              size="sm"
              onClick={() => void handleToggleClickThrough()}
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
              onClick={() => void handleToggleExpand()}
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
              <span className="text-[11px] text-slate-500">
                대시보드에서 Claude · Gemini 계정을 연결하세요
              </span>
            ) : (
              enabledAccounts.map((acct) => {
                const snap = snapshots[acct.accountId];
                const staleInfo = buildWidgetStaleInfo(acct, snap, nowMs);
                const win5h = snap?.windows[0];
                const win7d = snap?.windows[1];
                const p1 = win5h
                  ? resolveDisplayPercentage(
                      win5h.usedPercent,
                      settings.quotaDisplayMode,
                    )
                  : null;
                const p2 = win7d
                  ? resolveDisplayPercentage(
                      win7d.usedPercent,
                      settings.quotaDisplayMode,
                    )
                  : null;
                const win5hStalePast = Boolean(
                  staleInfo && win5h && isResetPast(win5h.resetsAt, nowMs),
                );
                const win7dStalePast = Boolean(
                  staleInfo && win7d && isResetPast(win7d.resetsAt, nowMs),
                );

                // T13.3: hover shows last refreshed / next check / interval (UI_DATA_SPEC.md §7).
                const rowTitle = [
                  staleInfo?.bannerText,
                  ...buildRefreshTooltip(
                    resolveEffectiveFetchedAt(snap),
                    pollStatuses[acct.accountId],
                    Date.now(), // `nowMs` only ticks every 15s; keep the countdown accurate at render.
                  ),
                ]
                  .filter(Boolean)
                  .join("\n");

                return (
                  <div
                    key={acct.accountId}
                    data-testid={`widget-compact-row-${acct.accountId}`}
                    title={rowTitle || undefined}
                    className="flex items-center gap-1.5 rounded-lg border border-slate-800 bg-slate-900/90 px-2 py-1 text-[11px] shrink-0"
                  >
                    <ProviderDot provider={acct.provider} size="sm" />
                    <span className="max-w-[68px] truncate font-medium text-slate-200">
                      {acct.alias}
                    </span>
                    {staleInfo && (
                      <span
                        data-testid={`widget-stale-badge-${acct.accountId}`}
                        className={`rounded border px-1 py-0.2 text-[9px] font-semibold ${staleInfo.badgeClass}`}
                      >
                        {staleInfo.badgeText}
                      </span>
                    )}
                    {p1 && win5h ? (
                      <>
                        <span
                          className={`font-bold tabular-nums ${
                            win5hStalePast ? "text-slate-400" : p1.threshold.textClass
                          }`}
                        >
                          {win5h.shortLabel} {p1.formattedPercent}
                        </span>
                        {p2 && win7d && (
                          <span
                            className={`tabular-nums ${
                              win7dStalePast ? "text-slate-400" : p2.threshold.textClass
                            }`}
                          >
                            · {win7d.shortLabel} {p2.formattedPercent}
                          </span>
                        )}
                        <ResetTimeDisplay
                          resetsAt={win5h.resetsAt}
                          windowKind={win5h.windowKind}
                          nowMs={nowMs}
                          variant="inline"
                          compactMode={settings.compactResetMode}
                          onToggleCompactMode={toggleCompactResetMode}
                          staleContext={staleInfo?.staleContext}
                        />
                      </>
                    ) : (
                      <span className="text-slate-500">--%</span>
                    )}
                  </div>
                );
              })
            )}
          </div>
        ) : (
          /* EXPANDED CARD VIEW */
          <div className="mt-2 flex flex-1 flex-col justify-between overflow-hidden">
            <div className="flex-1 space-y-2.5 overflow-y-auto pr-1">
              {enabledAccounts.map((acct) => {
                const snap = snapshots[acct.accountId];
                const staleInfo = buildWidgetStaleInfo(acct, snap, nowMs);
                return (
                  <div
                    key={acct.accountId}
                    className="space-y-2 rounded-xl border border-slate-800/90 bg-slate-900/80 p-2.5"
                  >
                    <div className="flex items-center justify-between text-xs">
                      <div className="flex items-center gap-1.5">
                        <ProviderDot provider={acct.provider} />
                        <span className="font-semibold text-white">
                          {acct.alias}
                        </span>
                      </div>
                      <div className="flex items-center gap-1.5">
                        <RefreshAgoBadge
                          accountId={acct.accountId}
                          fetchedAt={resolveEffectiveFetchedAt(snap)}
                          pollStatus={pollStatuses[acct.accountId]}
                        />
                        {acct.planLabel && (
                          <span className="text-[10px] text-slate-400">
                            {acct.planLabel}
                          </span>
                        )}
                      </div>
                    </div>

                    {staleInfo && (
                      <NoticeBanner
                        tone={staleInfo.bannerTone}
                        size="sm"
                        testId={`widget-stale-banner-${acct.accountId}`}
                      >
                        {staleInfo.bannerText}
                      </NoticeBanner>
                    )}

                    {snap?.windows.slice(0, 3).map((win) => (
                      <QuotaBarWithPace
                        key={win.windowId}
                        window={win}
                        displayMode={settings.quotaDisplayMode}
                        nowMs={nowMs}
                        compact
                        compactResetMode={settings.compactResetMode}
                        onToggleCompactResetMode={toggleCompactResetMode}
                        showPaceMarker={settings.showPaceMarker}
                        staleContext={staleInfo?.staleContext}
                      />
                    ))}
                  </div>
                );
              })}
            </div>

            {/* Footer: Current-Month Fixed Token Cost + Opacity Slider + Quick Actions */}
            <div className="mt-2 space-y-1.5 border-t border-slate-800/90 pt-2 text-[11px]">
              <div className="flex items-center justify-between text-slate-300">
                <span>
                  {currentMonthLabel} 누적 API 환산:{" "}
                  <strong className="text-white">
                    {formatUsd(currentMonthSummary?.costUsd ?? 0)}
                  </strong>{" "}
                  ({formatKrw(currentMonthSummary?.costKrw ?? 0)})
                </span>
                {currentMonthRoi != null && (
                  <span className="font-semibold text-emerald-400">
                    ROI {formatRoi(currentMonthRoi)}
                  </span>
                )}
              </div>

              <div className="flex items-center justify-between gap-2">
                <label className="flex flex-1 items-center gap-1.5 text-[10px] text-slate-400">
                  <span>투명도</span>
                  <input
                    type="range"
                    min={SLIDER_MIN_WIDGET_OPACITY}
                    max={MAX_WIDGET_OPACITY}
                    step="0.05"
                    value={opacity}
                    onChange={(e) =>
                      void updateSettings({
                        widgetOpacity: Number(e.target.value),
                      })
                    }
                    className="h-1 flex-1 accent-emerald-400"
                  />
                  <span className="w-7 tabular-nums">
                    {Math.round(opacity * 100)}%
                  </span>
                </label>

                <button
                  type="button"
                  onClick={toggleQuotaDisplayMode}
                  className="rounded border border-slate-700 bg-slate-900 px-2 py-0.5 text-[10px] text-slate-200 hover:bg-slate-800"
                >
                  {settings.quotaDisplayMode === "used" ? "사용%" : "남은%"}
                </button>

                <button
                  type="button"
                  onClick={() => void triggerRefreshAll()}
                  disabled={isRefreshing}
                  className="rounded border border-slate-700 bg-slate-900 p-1 text-slate-300 hover:bg-slate-800"
                >
                  <RefreshCw
                    className={`h-3 w-3 ${isRefreshing ? "animate-spin" : ""}`}
                  />
                </button>
              </div>
            </div>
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
