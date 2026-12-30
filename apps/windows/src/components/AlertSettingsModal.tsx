import { useAsyncAction } from "../hooks/useAsyncAction";
import type { AppSettings, SettingsPatch } from "../types/models";
import { ActionNotice } from "./ui/ActionNotice";
import { Modal } from "./ui/Modal";

interface AlertSettingsModalProps {
  open: boolean;
  settings: AppSettings;
  onUpdate: (patch: SettingsPatch) => Promise<AppSettings>;
  onClose: () => void;
}

interface AlertSwitchRowProps {
  testId: string;
  label: string;
  description: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}

function AlertSwitchRow({
  testId,
  label,
  description,
  checked,
  onChange,
}: AlertSwitchRowProps) {
  return (
    <div className="flex items-start justify-between gap-4 rounded-xl border border-slate-800 bg-slate-950/60 px-4 py-3">
      <div className="space-y-0.5">
        <div className="text-sm font-medium text-white">{label}</div>
        <p className="text-xs text-slate-400">{description}</p>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        data-testid={testId}
        onClick={() => onChange(!checked)}
        className={`relative mt-0.5 inline-flex h-6 w-11 shrink-0 items-center rounded-full border transition ${
          checked
            ? "border-emerald-400/50 bg-emerald-500"
            : "border-slate-700 bg-slate-800"
        }`}
      >
        <span
          className={`inline-block h-4 w-4 rounded-full bg-white shadow transition-transform ${
            checked ? "translate-x-5" : "translate-x-1"
          }`}
        />
      </button>
    </div>
  );
}

export function AlertSettingsModal({
  open,
  settings,
  onUpdate,
  onClose,
}: AlertSettingsModalProps) {
  const { status, run } = useAsyncAction();
  return (
    <Modal
      open={open}
      onClose={onClose}
      title="데스크톱 알림 설정"
      subtitle="Windows 알림 센터로 한도 도달 및 초기화 알림을 받습니다"
      footer={
        <div className="flex items-center justify-end border-t border-slate-800 px-5 py-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-xl bg-slate-800 px-4 py-2 text-xs font-medium text-white transition hover:bg-slate-700"
          >
            닫기
          </button>
        </div>
      }
    >
      <div className="space-y-3 p-5">
        <ActionNotice status={status} testId="alert-settings-status" />
        <AlertSwitchRow
          testId="toggle-threshold-alerts"
          label="70% · 85% 한도 도달 알림"
          description="사용량이 주의(70%) 또는 경고(85%) 구간에 도달하면 주기당 1회 Windows 알림을 보냅니다."
          checked={settings.thresholdAlertsEnabled}
          onChange={(next) => void run(() => onUpdate({ thresholdAlertsEnabled: next }))}
        />
        <AlertSwitchRow
          testId="toggle-reset-alerts"
          label="한도 리셋 완료 알림"
          description="70% 이상 사용한 한도의 주기가 초기화되면 알림을 보냅니다. 주간(7d) 한도가 100%일 때는 5h 알림을 자동으로 억제합니다."
          checked={settings.resetCompletedAlertsEnabled}
          onChange={(next) => void run(() => onUpdate({ resetCompletedAlertsEnabled: next }))}
        />
      </div>
    </Modal>
  );
}
