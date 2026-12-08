import type { CompactResetMode, QuotaDisplayMode } from "../types/models";

interface DisplayModeToggleProps {
  quotaDisplayMode: QuotaDisplayMode;
  onChangeQuotaMode: (mode: QuotaDisplayMode) => void;
  compactResetMode?: CompactResetMode;
  onChangeCompactResetMode?: (mode: CompactResetMode) => void;
  showPaceMarker?: boolean;
  onChangeShowPaceMarker?: (show: boolean) => void;
}

export function DisplayModeToggle({
  quotaDisplayMode,
  onChangeQuotaMode,
  compactResetMode,
  onChangeCompactResetMode,
  showPaceMarker,
  onChangeShowPaceMarker,
}: DisplayModeToggleProps) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <div
        role="group"
        aria-label="퍼센트 표시 기준"
        className="inline-flex rounded-lg border border-slate-800 bg-slate-900/90 p-0.5 text-xs"
      >
        <button
          type="button"
          onClick={() => onChangeQuotaMode("used")}
          className={`rounded-md px-2.5 py-1 font-medium transition ${
            quotaDisplayMode === "used"
              ? "bg-slate-700 text-white shadow-sm"
              : "text-slate-400 hover:text-slate-200"
          }`}
        >
          사용한 %
        </button>
        <button
          type="button"
          onClick={() => onChangeQuotaMode("remaining")}
          className={`rounded-md px-2.5 py-1 font-medium transition ${
            quotaDisplayMode === "remaining"
              ? "bg-slate-700 text-white shadow-sm"
              : "text-slate-400 hover:text-slate-200"
          }`}
        >
          남은 %
        </button>
      </div>

      {compactResetMode && onChangeCompactResetMode && (
        <button
          type="button"
          onClick={() =>
            onChangeCompactResetMode(
              compactResetMode === "datetime" ? "countdown" : "datetime",
            )
          }
          title="컴팩트 리셋 표기 전환 (날짜·시각 ↔ 남은 시간)"
          className="inline-flex items-center gap-1 rounded-lg border border-slate-800 bg-slate-900/90 px-2.5 py-1.5 text-xs text-slate-300 transition hover:border-slate-700 hover:text-white"
        >
          <span className="text-slate-500">컴팩트 리셋:</span>
          <span className="font-medium">
            {compactResetMode === "datetime" ? "날짜·시각" : "카운트다운"}
          </span>
        </button>
      )}

      {showPaceMarker !== undefined && onChangeShowPaceMarker && (
        <button
          type="button"
          role="switch"
          aria-checked={showPaceMarker}
          onClick={() => onChangeShowPaceMarker(!showPaceMarker)}
          title="한도 막대 위 소비 속도 기준선(Pace Marker)·속도 배지·시간 경과 % 표시 전환"
          className="inline-flex items-center gap-1 rounded-lg border border-slate-800 bg-slate-900/90 px-2.5 py-1.5 text-xs text-slate-300 transition hover:border-slate-700 hover:text-white"
        >
          <span className="text-slate-500">속도 기준선:</span>
          <span className="font-medium">
            {showPaceMarker ? "표시" : "숨김"}
          </span>
        </button>
      )}
    </div>
  );
}
