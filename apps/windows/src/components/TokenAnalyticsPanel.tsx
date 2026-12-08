import { Calendar, Coins, Cpu, SlidersHorizontal, TrendingUp } from "lucide-react";
import { formatKrw, formatTokenCount, formatUsd } from "../core";
import type { LocalTokenAnalytics } from "../types/models";

interface TokenAnalyticsPanelProps {
  analytics: LocalTokenAnalytics | null;
  errorMessage?: string | null;
  selectedMonthKey?: string | null;
  onSelectMonth?: (monthKey: string | null) => void;
  usdToKrwRate: number;
  onOpenPricingModal: () => void;
}

function formatKoreanYearMonth(monthKey?: string | null): string {
  if (!monthKey) return "당월";
  const parts = monthKey.split("-");
  if (parts.length !== 2) return monthKey;
  const year = Number(parts[0]);
  const month = Number(parts[1]);
  if (!Number.isFinite(year) || !Number.isFinite(month)) return monthKey;
  return `${year}년 ${month}월`;
}

function formatKoreanMonthOnly(monthKey?: string | null): string {
  if (!monthKey) return "당월";
  const parts = monthKey.split("-");
  if (parts.length !== 2) return monthKey;
  const month = Number(parts[1]);
  return Number.isFinite(month) ? `${month}월` : monthKey;
}

function formatShortMonthDay(dateKey?: string | null): string | null {
  if (!dateKey) return null;
  const parts = dateKey.split("-");
  if (parts.length !== 3) return null;
  return `${parts[1]}/${parts[2]}`;
}

export function TokenAnalyticsPanel({
  analytics,
  errorMessage,
  selectedMonthKey,
  onSelectMonth,
  usdToKrwRate,
  onOpenPricingModal,
}: TokenAnalyticsPanelProps) {
  const today = analytics?.today;
  const week = analytics?.week7d;
  const month = analytics?.month30d;
  const bars = analytics?.dailyBars7d ?? [];
  const maxBarTokens = Math.max(1, ...bars.map((b) => b.totalTokens));
  const roi = analytics?.roiMultiplier ?? null;

  const currentMonthKey = analytics?.currentMonthKey ?? null;
  const effectiveSelectedMonthKey =
    analytics?.selectedMonthKey ?? selectedMonthKey ?? currentMonthKey;
  const isCurrentMonth =
    !effectiveSelectedMonthKey ||
    !currentMonthKey ||
    effectiveSelectedMonthKey === currentMonthKey;
  const availableMonths =
    analytics?.availableMonths && analytics.availableMonths.length > 0
      ? analytics.availableMonths
      : effectiveSelectedMonthKey
        ? [effectiveSelectedMonthKey]
        : [];
  const todayShort = formatShortMonthDay(analytics?.todayDateKey);
  const weekStartShort = formatShortMonthDay(analytics?.weekStartDateKey);
  const selectedYearMonthLabel = formatKoreanYearMonth(effectiveSelectedMonthKey);
  const selectedMonthShortLabel = formatKoreanMonthOnly(
    effectiveSelectedMonthKey,
  );

  return (
    <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/90 p-5 shadow-xl">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <Cpu className="h-4 w-4 text-emerald-400" />
            <h2 className="text-base font-semibold text-white">
              PC 로컬 토큰 상세 집계 & AI API 환산 가치
            </h2>
          </div>
          <p className="mt-0.5 text-xs text-slate-400">
            Claude Code (~/.claude) · Gemini CLI (~/.gemini) 증분 파싱 · 환율{" "}
            <span className="tabular-nums text-slate-300">
              $1 = ₩{Math.round(usdToKrwRate).toLocaleString("ko-KR")}
            </span>{" "}
            (Thinking 토큰은 출력 단가 합산)
          </p>
          <p className="mt-0.5 text-[11px] text-slate-500">
            ※ 다른 기기와 연동되지 않으며, 현재 장비에서 사용한 로컬 토큰만 집계·환산합니다.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {availableMonths.length > 0 && effectiveSelectedMonthKey && (
            <label
              title="대시보드에서 조회할 월 선택 (플로팅 위젯은 항상 당월 고정)"
              className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700 bg-slate-800/90 px-2.5 py-1.5 text-xs text-slate-200"
            >
              <Calendar className="h-3.5 w-3.5 text-amber-400" />
              <select
                aria-label="조회 월 선택"
                data-testid="token-month-select"
                value={effectiveSelectedMonthKey}
                onChange={(e) => {
                  const next = e.target.value;
                  onSelectMonth?.(next === currentMonthKey ? null : next);
                }}
                className="cursor-pointer bg-transparent font-medium text-white outline-none"
              >
                {availableMonths.map((m) => (
                  <option key={m} value={m} className="bg-slate-900 text-white">
                    {formatKoreanYearMonth(m)}
                    {m === currentMonthKey ? " (당월)" : ""}
                  </option>
                ))}
              </select>
            </label>
          )}

          {roi != null && analytics && analytics.monthlySubscriptionTotalUsd > 0 && (
            <div className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-1.5 text-xs font-semibold text-emerald-300">
              <TrendingUp className="h-3.5 w-3.5" />
              <span>
                {selectedMonthShortLabel} 구독 ROI {roi.toFixed(2)}x (월 구독 $
                {analytics.monthlySubscriptionTotalUsd.toFixed(0)} 대비)
              </span>
            </div>
          )}

          <button
            type="button"
            onClick={onOpenPricingModal}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700 bg-slate-800/90 px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-slate-700 hover:text-white"
          >
            <SlidersHorizontal className="h-3.5 w-3.5" />
            <span>단가·환율 편집</span>
          </button>
        </div>
      </div>

      {errorMessage && analytics && analytics.byModel30d.length > 0 && (
        <div
          data-testid="token-analytics-error"
          role="alert"
          className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2 text-xs text-rose-200"
        >
          로컬 토큰 집계 실패: {errorMessage}
        </div>
      )}

      {/* Period API Equivalent Cost Cards (Today / Calendar Week / Selected Calendar Month) */}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <div className="rounded-xl border border-slate-800/90 bg-slate-950/60 p-3.5">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span>오늘 {todayShort ? `(${todayShort})` : "(Today)"}</span>
            <span className="font-medium tabular-nums text-emerald-400">
              {formatTokenCount(today?.tokens.totalTokens ?? 0)} tok
            </span>
          </div>
          <div className="mt-1.5 flex items-baseline justify-between gap-2">
            <span className="text-lg font-bold tabular-nums text-white">
              {formatUsd(today?.costUsd ?? 0)}
            </span>
            <span className="text-xs font-medium tabular-nums text-slate-400">
              {formatKrw(today?.costKrw ?? 0)}
            </span>
          </div>
          <div className="mt-2 flex flex-wrap gap-x-2 gap-y-0.5 text-[11px] tabular-nums text-slate-500">
            <span>In {formatTokenCount(today?.tokens.inputTokens ?? 0)}</span>
            <span>Out {formatTokenCount(today?.tokens.outputTokens ?? 0)}</span>
            <span>
              Think {formatTokenCount(today?.tokens.thinkingTokens ?? 0)}
            </span>
            <span>
              Cache {formatTokenCount(today?.tokens.cacheReadTokens ?? 0)}
            </span>
          </div>
        </div>

        <div className="rounded-xl border border-slate-800/90 bg-slate-950/60 p-3.5">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span>
              이번 주 {weekStartShort ? `(${weekStartShort}~)` : "(월~일)"}
            </span>
            <span className="font-medium tabular-nums text-sky-400">
              {formatTokenCount(week?.tokens.totalTokens ?? 0)} tok
            </span>
          </div>
          <div className="mt-1.5 flex items-baseline justify-between gap-2">
            <span className="text-lg font-bold tabular-nums text-white">
              {formatUsd(week?.costUsd ?? 0)}
            </span>
            <span className="text-xs font-medium tabular-nums text-slate-400">
              {formatKrw(week?.costKrw ?? 0)}
            </span>
          </div>
          <div className="mt-2 flex flex-wrap gap-x-2 gap-y-0.5 text-[11px] tabular-nums text-slate-500">
            <span>In {formatTokenCount(week?.tokens.inputTokens ?? 0)}</span>
            <span>Out {formatTokenCount(week?.tokens.outputTokens ?? 0)}</span>
            <span>
              Think {formatTokenCount(week?.tokens.thinkingTokens ?? 0)}
            </span>
            <span>
              Cache {formatTokenCount(week?.tokens.cacheReadTokens ?? 0)}
            </span>
          </div>
        </div>

        <div className="rounded-xl border border-slate-800/90 bg-slate-950/60 p-3.5">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span>
              {selectedYearMonthLabel}
              {isCurrentMonth ? " (당월)" : ""}
            </span>
            <span className="font-medium tabular-nums text-amber-400">
              {formatTokenCount(month?.tokens.totalTokens ?? 0)} tok
            </span>
          </div>
          <div className="mt-1.5 flex items-baseline justify-between gap-2">
            <span className="text-lg font-bold tabular-nums text-white">
              {formatUsd(month?.costUsd ?? 0)}
            </span>
            <span className="text-xs font-medium tabular-nums text-slate-400">
              {formatKrw(month?.costKrw ?? 0)}
            </span>
          </div>
          <div className="mt-2 flex flex-wrap gap-x-2 gap-y-0.5 text-[11px] tabular-nums text-slate-500">
            <Coins className="inline h-3.5 w-3.5 text-amber-400" />
            <span>
              {roi != null
                ? `월 구독료 대비 ${(roi * 100).toFixed(0)}% 가치 활용`
                : "계정 구독료를 설정하면 ROI가 계산됩니다"}
            </span>
          </div>
        </div>
      </div>

      {/* Usage.day-style 7-Day (WTFSSMT) Bar Chart + Model Table */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
        <div className="rounded-xl border border-slate-800/90 bg-slate-950/60 p-4 lg:col-span-5">
          <div className="mb-3 flex items-center justify-between">
            <span className="text-xs font-semibold text-slate-200">
              최근 7일 요일별 토큰 추이
            </span>
            <div className="flex items-center gap-2.5 text-[11px] text-slate-400">
              <span className="inline-flex items-center gap-1">
                <span className="h-2 w-2 rounded-full bg-orange-400" /> Claude
              </span>
              <span className="inline-flex items-center gap-1">
                <span className="h-2 w-2 rounded-full bg-sky-400" /> Gemini
              </span>
            </div>
          </div>

          <div className="grid h-32 grid-cols-7 items-end gap-2 pt-2">
            {bars.map((bar, idx) => {
              const totalPct =
                bar.totalTokens > 0
                  ? Math.max(6, (bar.totalTokens / maxBarTokens) * 100)
                  : 3;
              const claudeRatio =
                bar.totalTokens > 0
                  ? (bar.claudeTokens / bar.totalTokens) * 100
                  : 0;
              const geminiRatio = 100 - claudeRatio;
              const isToday = idx === bars.length - 1;

              return (
                <div
                  key={bar.dateKey}
                  title={`${bar.dateKey} (${bar.weekdayKo}): ${formatTokenCount(bar.totalTokens)} tok · ${formatUsd(bar.costUsd)}`}
                  className="flex h-full flex-col items-center justify-end gap-1.5"
                >
                  <span className="text-[10px] tabular-nums text-slate-500">
                    {bar.totalTokens > 0
                      ? formatTokenCount(bar.totalTokens)
                      : ""}
                  </span>
                  <div className="flex h-20 w-full items-end justify-center">
                    <div
                      style={{ height: `${totalPct}%` }}
                      className="flex w-full max-w-[26px] flex-col overflow-hidden rounded-t-md bg-slate-800"
                    >
                      {bar.totalTokens > 0 && (
                        <>
                          <div
                            style={{ height: `${geminiRatio}%` }}
                            className="w-full bg-sky-400 transition-all"
                          />
                          <div
                            style={{ height: `${claudeRatio}%` }}
                            className="w-full bg-orange-400 transition-all"
                          />
                        </>
                      )}
                    </div>
                  </div>
                  <span
                    data-testid="weekday-initial"
                    className={`text-xs font-semibold ${
                      isToday ? "text-emerald-400" : "text-slate-400"
                    }`}
                  >
                    {bar.weekdayInitial}
                  </span>
                </div>
              );
            })}
          </div>
        </div>

        {/* Selected-Month Per-Model Breakdown */}
        <div className="rounded-xl border border-slate-800/90 bg-slate-950/60 p-4 lg:col-span-7">
          <div className="mb-2.5 flex items-center justify-between">
            <span className="text-xs font-semibold text-slate-200">
              모델별 토큰 & API 환산 금액 ({selectedYearMonthLabel})
            </span>
            <span className="text-[11px] text-slate-500">
              Input / Output+Think / Cache Read
            </span>
          </div>

          {analytics && analytics.byModel30d.length > 0 ? (
            <div className="max-h-40 space-y-2 overflow-y-auto pr-1">
              {analytics.byModel30d.map((m) => (
                <div
                  key={m.modelId}
                  className="flex items-center justify-between gap-2 rounded-lg border border-slate-800/70 bg-slate-900/70 px-3 py-2 text-xs"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span
                        className={`h-2 w-2 rounded-full ${
                          m.provider === "claude"
                            ? "bg-orange-400"
                            : "bg-sky-400"
                        }`}
                      />
                      <span className="truncate font-medium text-slate-100">
                        {m.displayName}
                      </span>
                    </div>
                    <p className="mt-0.5 text-[11px] tabular-nums text-slate-500">
                      In {formatTokenCount(m.tokens.inputTokens)} · Out+Think{" "}
                      {formatTokenCount(
                        m.tokens.outputTokens + m.tokens.thinkingTokens,
                      )}{" "}
                      · CacheR {formatTokenCount(m.tokens.cacheReadTokens)}
                    </p>
                  </div>

                  <div className="text-right tabular-nums shrink-0">
                    <div className="font-semibold text-white">
                      {formatUsd(m.costUsd)}
                    </div>
                    <div className="text-[11px] text-slate-400">
                      {formatKrw(m.costKrw)}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          ) : errorMessage ? (
            <div
              data-testid="token-analytics-error"
              role="alert"
              className="flex h-32 items-center justify-center rounded-lg border border-rose-500/30 bg-rose-500/10 px-4 text-center text-xs text-rose-200"
            >
              로컬 토큰 집계 실패: {errorMessage}
            </div>
          ) : (
            <div className="flex h-32 items-center justify-center rounded-lg border border-dashed border-slate-800 text-xs text-slate-500">
              {isCurrentMonth
                ? "아직 감지된 로컬 Claude Code / Gemini CLI 토큰 로그가 없습니다."
                : `${selectedYearMonthLabel}에 기록된 로컬 토큰 로그가 없습니다.`}
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
