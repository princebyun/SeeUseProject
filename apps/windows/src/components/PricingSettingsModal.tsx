import { RotateCcw } from "lucide-react";
import { useState, type FormEvent } from "react";
import { DEFAULT_USD_TO_KRW_RATE, MIN_USD_TO_KRW_RATE } from "../core/settingsLimits";
import { useAsyncAction } from "../hooks/useAsyncAction";
import type { PricingCatalogPayload } from "../services/tauriBridge";
import type {
  AppSettings,
  SettingsPatch,
  ModelPricingOverride,
} from "../types/models";
import { ActionNotice } from "./ui/ActionNotice";
import { Modal } from "./ui/Modal";

interface PricingSettingsModalProps {
  open: boolean;
  settings: AppSettings;
  catalog: PricingCatalogPayload | null;
  onSave: (patch: SettingsPatch) => Promise<AppSettings>;
  onClose: () => void;
}

type EditablePricingField = keyof ModelPricingOverride;

const PRICING_FIELDS: ReadonlyArray<{
  field: EditablePricingField;
  label: string;
  step: string;
  hasInputTestId?: boolean;
}> = [
  { field: "inputPerMillionUsd", label: "In", step: "0.05", hasInputTestId: true },
  { field: "outputPerMillionUsd", label: "Out/Think", step: "0.05" },
  { field: "cacheWritePerMillionUsd", label: "Cache W", step: "0.05" },
  { field: "cacheReadPerMillionUsd", label: "Cache R", step: "0.01" },
];

function PricingSettingsForm({
  settings,
  catalog,
  onSave,
  onClose,
}: Omit<PricingSettingsModalProps, "open">) {
  const { busy, status, run } = useAsyncAction();
  const defaultKrw =
    catalog?.currencyDefaults.usdToKrw ?? DEFAULT_USD_TO_KRW_RATE;
  const [krwRate, setKrwRate] = useState<string>(
    String(settings.usdToKrwRate || defaultKrw),
  );
  const [overrides, setOverrides] = useState<
    Record<string, ModelPricingOverride>
  >(() => ({ ...settings.customModelPricing }));

  const models = catalog?.models ?? [];

  const updateModelField = (
    modelId: string,
    field: EditablePricingField,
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

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    const nextKrw = Math.max(
      MIN_USD_TO_KRW_RATE,
      Number(krwRate) || defaultKrw,
    );
    void run(async () => {
      await onSave({ usdToKrwRate: nextKrw, customModelPricing: overrides });
      onClose();
    });
  };

  return (
    <Modal
      open
      as="form"
      onSubmit={handleSubmit}
      onClose={onClose}
      title="AI API 단가표 · 환율 설정"
      subtitle="1M 토큰당 USD 기준 단가 (Thinking 토큰은 출력 단가로 자동 합산됩니다)"
      footer={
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
            disabled={busy}
            className="rounded-xl bg-emerald-500 px-4 py-2 text-xs font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-50"
          >
            저장 및 즉시 재계산
          </button>
        </div>
      }
    >
      <div className="space-y-4 overflow-y-auto p-5">
        <ActionNotice status={status} testId="pricing-settings-status" />
        <label className="block max-w-xs space-y-1">
          <span className="text-xs font-medium text-slate-300">
            USD → KRW 적용 환율 (₩)
          </span>
          <input
            type="number"
            step="1"
            min={MIN_USD_TO_KRW_RATE}
            data-testid="pricing-krw-input"
            value={krwRate}
            onChange={(e) => setKrwRate(e.target.value)}
            className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-sm tabular-nums text-white focus:border-emerald-500 focus:outline-none"
          />
        </label>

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

                {PRICING_FIELDS.map(({ field, label, step, hasInputTestId }) => (
                  <label key={field} className="col-span-2 space-y-0.5">
                    <span className="block text-[10px] text-slate-500">
                      {label}
                    </span>
                    <input
                      type="number"
                      step={step}
                      data-testid={
                        hasInputTestId ? `pricing-input-${m.id}` : undefined
                      }
                      value={ov[field] ?? m[field]}
                      onChange={(e) =>
                        updateModelField(m.id, field, e.target.value)
                      }
                      className="w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 tabular-nums text-white"
                    />
                  </label>
                ))}
              </div>
            );
          })}
        </div>
      </div>
    </Modal>
  );
}

export function PricingSettingsModal({
  open,
  ...props
}: PricingSettingsModalProps) {
  if (!open) return null;
  return <PricingSettingsForm {...props} />;
}
