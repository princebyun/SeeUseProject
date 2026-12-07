import { RotateCcw, X } from "lucide-react";
import { useState } from "react";
import type { PricingCatalogPayload } from "../services/tauriBridge";
import type { AppSettings, ModelPricingEntry } from "../types/models";

interface PricingSettingsModalProps {
  open: boolean;
  settings: AppSettings;
  catalog: PricingCatalogPayload | null;
  onSave: (patch: Partial<AppSettings>) => Promise<AppSettings>;
  onClose: () => void;
}

export function PricingSettingsModal({
  open,
  settings,
  catalog,
  onSave,
  onClose,
}: PricingSettingsModalProps) {
  const [krwRate, setKrwRate] = useState<string>(
    String(settings.usdToKrwRate || 1420),
  );
  const [pollSec, setPollSec] = useState<string>(
    String(settings.pollingIntervalSeconds || 180),
  );
  const [overrides, setOverrides] = useState<
    Record<string, Partial<ModelPricingEntry>>
  >(() => ({ ...settings.customModelPricing }));

  if (!open) return null;

  const models = catalog?.models ?? [];

  const updateModelField = (
    modelId: string,
    field: keyof Pick<
      ModelPricingEntry,
      | "inputPerMillionUsd"
      | "outputPerMillionUsd"
      | "cacheWritePerMillionUsd"
      | "cacheReadPerMillionUsd"
    >,
    raw: string,
  ) => {
    const parsed = Number(raw);
    setOverrides((prev) => ({
      ...prev,
      [modelId]: {
        ...(prev[modelId] ?? {}),
        [field]: Number.isFinite(parsed) && parsed >= 0 ? parsed : undefined,
      },
    }));
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const nextKrw = Math.max(100, Number(krwRate) || 1420);
    const nextPoll = Math.max(60, Math.round(Number(pollSec) || 180));
    await onSave({
      usdToKrwRate: nextKrw,
      pollingIntervalSeconds: nextPoll,
      customModelPricing: overrides,
    });
    onClose();
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 p-4 backdrop-blur-sm">
      <form
        onSubmit={handleSubmit}
        className="flex max-h-[88vh] w-full max-w-2xl flex-col rounded-2xl border border-slate-800 bg-slate-900 shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-4">
          <div>
            <h2 className="text-base font-semibold text-white">
              AI API 단가표 · 환율 · 폴링 간격 설정
            </h2>
            <p className="text-xs text-slate-400">
              1M 토큰당 USD 기준 단가 (Thinking 토큰은 출력 단가로 자동 합산됩니다)
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 overflow-y-auto p-5">
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <label className="block space-y-1">
              <span className="text-xs font-medium text-slate-300">
                USD → KRW 적용 환율 (₩)
              </span>
              <input
                type="number"
                step="1"
                min="100"
                value={krwRate}
                onChange={(e) => setKrwRate(e.target.value)}
                className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-sm tabular-nums text-white focus:border-emerald-500 focus:outline-none"
              />
            </label>

            <label className="block space-y-1">
              <span className="text-xs font-medium text-slate-300">
                자동 쿼터 폴링 간격 (초, 최소 60초)
              </span>
              <input
                type="number"
                step="15"
                min="60"
                value={pollSec}
                onChange={(e) => setPollSec(e.target.value)}
                className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-sm tabular-nums text-white focus:border-emerald-500 focus:outline-none"
              />
            </label>
          </div>

          <div className="flex items-center justify-between pt-1">
            <span className="text-xs font-semibold text-slate-200">
              모델별 1M 토큰 단가 ($ USD)
            </span>
            <button
              type="button"
              onClick={() => setOverrides({})}
              className="inline-flex items-center gap-1 text-xs text-slate-400 hover:text-emerald-400"
            >
              <RotateCcw className="h-3.5 w-3.5" /> 기본 단가 복원
            </button>
          </div>

          <div className="space-y-2">
            {models.map((m) => {
              const ov = overrides[m.id] ?? {};
              return (
                <div
                  key={m.id}
                  className="grid grid-cols-12 items-center gap-2 rounded-xl border border-slate-800 bg-slate-950/70 px-3 py-2.5 text-xs"
                >
                  <div className="col-span-4 min-w-0">
                    <div className="truncate font-medium text-white">
                      {m.displayName}
                    </div>
                    <div className="truncate text-[10px] text-slate-500">
                      {m.id}
                    </div>
                  </div>

                  <label className="col-span-2 space-y-0.5">
                    <span className="block text-[10px] text-slate-500">In</span>
                    <input
                      type="number"
                      step="0.05"
                      value={ov.inputPerMillionUsd ?? m.inputPerMillionUsd}
                      onChange={(e) =>
                        updateModelField(
                          m.id,
                          "inputPerMillionUsd",
                          e.target.value,
                        )
                      }
                      className="w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 tabular-nums text-white"
                    />
                  </label>

                  <label className="col-span-2 space-y-0.5">
                    <span className="block text-[10px] text-slate-500">
                      Out/Think
                    </span>
                    <input
                      type="number"
                      step="0.05"
                      value={ov.outputPerMillionUsd ?? m.outputPerMillionUsd}
                      onChange={(e) =>
                        updateModelField(
                          m.id,
                          "outputPerMillionUsd",
                          e.target.value,
                        )
                      }
                      className="w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 tabular-nums text-white"
                    />
                  </label>

                  <label className="col-span-2 space-y-0.5">
                    <span className="block text-[10px] text-slate-500">
                      Cache W
                    </span>
                    <input
                      type="number"
                      step="0.05"
                      value={
                        ov.cacheWritePerMillionUsd ?? m.cacheWritePerMillionUsd
                      }
                      onChange={(e) =>
                        updateModelField(
                          m.id,
                          "cacheWritePerMillionUsd",
                          e.target.value,
                        )
                      }
                      className="w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 tabular-nums text-white"
                    />
                  </label>

                  <label className="col-span-2 space-y-0.5">
                    <span className="block text-[10px] text-slate-500">
                      Cache R
                    </span>
                    <input
                      type="number"
                      step="0.01"
                      value={
                        ov.cacheReadPerMillionUsd ?? m.cacheReadPerMillionUsd
                      }
                      onChange={(e) =>
                        updateModelField(
                          m.id,
                          "cacheReadPerMillionUsd",
                          e.target.value,
                        )
                      }
                      className="w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 tabular-nums text-white"
                    />
                  </label>
                </div>
              );
            })}
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-slate-800 px-5 py-3.5">
          <button
            type="button"
            onClick={onClose}
            className="rounded-xl px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            취소
          </button>
          <button
            type="submit"
            className="rounded-xl bg-emerald-500 px-4 py-2 text-xs font-semibold text-slate-950 transition hover:bg-emerald-400"
          >
            저장 및 즉시 재계산
          </button>
        </div>
      </form>
    </div>
  );
}
