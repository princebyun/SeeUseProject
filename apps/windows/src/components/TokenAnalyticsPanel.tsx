import { Calendar, Coins, Cpu, SlidersHorizontal, TrendingUp } from "lucide-react";
import type { ReactNode } from "react";
import {
  formatKoreanMonthOnly,
  formatKoreanYearMonth,
  formatKrw,
  formatPlainUsd,
  formatRoi,
  formatShortMonthDay,
  formatTokenCount,
  formatUsd,
} from "../core";
import type { LocalTokenAnalytics, PeriodCostSummary } from "../types/models";
import { NoticeBanner } from "./ui/NoticeBanner";
import { RetryButton } from "./ui/RetryButton";
import { PROVIDER_META, ProviderDot } from "./ui/ProviderMeta";

interface TokenAnalyticsPanelProps {
  analytics: LocalTokenAnalytics | null;
  errorMessage?: string | null;
  selectedMonthKey?: string | null;
  onSelectMonth?: (monthKey: string | null) => void;
  onRetry?: () => void;
  usdToKrwRate: number;
  /** Date of the price table (`YYYY-MM-DD`). */
  pricingUpdatedAt?: string;
  onOpenPricingModal: () => void;
}

interface PeriodCostCardProps {
  title: string;
  accentClass: string;
  summary?: PeriodCostSummary;
  footer?: ReactNode;
}

/** Not known yet. `$0.00` would read as "nothing used". */
const NO_VALUE = "—";

function PeriodCostCard({
  title,
  accentClass,
  summary,
  footer,
}: PeriodCostCardProps) {
  const tokens = summary?.tokens;
  return (
    <div className="rounded-xl border border-slate-800/90 bg-slate-950/60 p-3.5">
      <div className="flex items-center justify-between text-xs text-slate-400">
        <span>{title}</span>
        <span className={`font-medium tabular-nums ${accentClass}`}>
          {tokens ? `${formatTokenCount(tokens.totalTokens)} tok` : NO_VALUE}
        </span>
      </div>
      <div className="mt-1.5 flex items-baseline justify-between gap-2">
        <span className="text-lg font-bold tabular-nums text-white">
          {summary ? formatUsd(summary.costUsd) : NO_VALUE}
        </span>
        <span className="text-xs font-medium tabular-nums text-slate-400">
          {summary && formatKrw(summary.costKrw)}
        </span>
      </div>
      <div className="mt-2 flex flex-wrap gap-x-2 gap-y-0.5 text-[11px] tabular-nums text-slate-500">
        {tokens &&
          (footer ?? (
            <>
              <span>In {formatTokenCount(tokens.inputTokens)}</span>
              <span>Out {formatTokenCount(tokens.outputTokens)}</span>
              <span>Think {formatTokenCount(tokens.thinkingTokens)}</span>
              <span>Cache {formatTokenCount(tokens.cacheReadTokens)}</span>
            </>
          ))}
      </div>
    </div>
  );
}

export function TokenAnalyticsPanel({
  analytics,
  errorMessage,
  selectedMonthKey,
  onSelectMonth,
  onRetry,
  usdToKrwRate,
  pricingUpdatedAt,
  onOpenPricingModal,
}: TokenAnalyticsPanelProps) {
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
    analytics && analytics.availableMonths.length > 0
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
            {pricingUpdatedAt && ` · 단가표 기준일 ${pricingUpdatedAt}`}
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
                {selectedMonthShortLabel} 구독 ROI {formatRoi(roi)} (월 구독{" "}
                {formatPlainUsd(analytics.monthlySubscriptionTotalUsd)} 대비)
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

      {errorMessage && (
        <NoticeBanner
          tone="rose"
          role="alert"
          testId="token-analytics-error"
          className="px-3.5"
        >
          로컬 토큰 집계 실패: {errorMessage}
          {onRetry && <RetryButton onClick={onRetry} />}
        </NoticeBanner>
      )}

      {/* Period API Equivalent Cost Cards (Today / Calendar Week / Selected Calendar Month) */}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <PeriodCostCard
          title={`오늘 ${todayShort ? `(${todayShort})` : "(Today)"}`}
          accentClass="text-emerald-400"
          summary={analytics?.today}
        />
        <PeriodCostCard
          title={`이번 주 ${weekStartShort ? `(${weekStartShort}~)` : "(월~일)"}`}
          accentClass="text-sky-400"
          summary={analytics?.week7d}
        />
        <PeriodCostCard
          title={`${selectedYearMonthLabel}${isCurrentMonth ? " (당월)" : ""}`}
          accentClass="text-amber-400"
          summary={analytics?.month30d}
          footer={
            <>
              <Coins className="inline h-3.5 w-3.5 text-amber-400" />
              <span>
                {roi != null
                  ? `월 구독료 대비 ${(roi * 100).toFixed(0)}% 가치 활용`
                  : "계정 구독료를 설정하면 ROI가 계산됩니다"}
              </span>
            </>
          }
        />
      </div>

      {/* Usage.day-style 7-Day (WTFSSMT) Bar Chart + Model Table */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
        <div className="rounded-xl border border-slate-800/90 bg-slate-950/60 p-4 lg:col-span-5">
          <div className="mb-3 flex items-center justify-between">
            <span className="text-xs font-semibold text-slate-200">
              최근 7일 요일별 토큰 추이
            </span>
            <div className="flex items-center gap-2.5 text-[11px] text-slate-400">
              {(["claude", "gemini"] as const).map((provider) => (
                <span key={provider} className="inline-flex items-center gap-1">
                  <ProviderDot provider={provider} /> {PROVIDER_META[provider].label}
                </span>
              ))}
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
                            className={`w-full transition-all ${PROVIDER_META.gemini.barClass}`}
                          />
                          <div
                            style={{ height: `${claudeRatio}%` }}
                            className={`w-full transition-all ${PROVIDER_META.claude.barClass}`}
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
                      <ProviderDot provider={m.provider} />
                      <span className="truncate font-medium text-slate-100">
                        {m.displayName}
                      </span>
                      {m.isEstimatedRate && (
                        <span
                          title={`단가표에 없는 모델이라 ${PROVIDER_META[m.provider].label} 기본 단가로 계산했습니다. 실제 금액과 다를 수 있습니다.`}
                          className="shrink-0 rounded border border-amber-500/40 bg-amber-500/10 px-1.5 text-[10px] font-medium text-amber-300"
                        >
                          추정 단가
                        </span>
                      )}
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
          ) : (
            <div className="flex h-32 items-center justify-center rounded-lg border border-dashed border-slate-800 text-xs text-slate-500">
              {!analytics
                ? errorMessage
                  ? "집계 결과가 없습니다."
                  : "로컬 토큰을 집계하는 중입니다. 처음에는 시간이 걸릴 수 있습니다..."
                : isCurrentMonth
                  ? "아직 감지된 로컬 Claude Code / Gemini CLI 토큰 로그가 없습니다."
                  : `${selectedYearMonthLabel}에 기록된 로컬 토큰 로그가 없습니다.`}
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
