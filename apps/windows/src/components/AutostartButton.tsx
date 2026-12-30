import { Power } from "lucide-react";
import { useEffect, useState } from "react";
import { getAutostart, setAutostart } from "../services/tauriBridge";

interface AutostartButtonProps {
  /** Reports a failure to the user (`UsagePulseState.runAction`). */
  runAction: (fn: () => Promise<unknown>) => Promise<void>;
}

/** Switch for starting with Windows; it shows what is registered in Windows, not a saved copy. */
export function AutostartButton({ runAction }: AutostartButtonProps) {
  const [enabled, setEnabled] = useState<boolean | null>(null);

  useEffect(() => {
    void getAutostart().then(setEnabled, () => {});
  }, []);

  const toggle = () =>
    void runAction(async () => {
      setEnabled(await setAutostart(!enabled));
    });

  return (
    <button
      type="button"
      data-testid="autostart-button"
      aria-pressed={enabled === true}
      disabled={enabled === null}
      onClick={toggle}
      title="Windows를 시작할 때 UsagePulse를 함께 실행합니다. 대시보드는 열지 않고 트레이와 위젯만 표시합니다."
      className={`inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium transition disabled:opacity-50 ${
        enabled
          ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300 hover:border-emerald-500/50"
          : "border-slate-800 bg-slate-900 text-slate-300 hover:border-slate-700"
      }`}
    >
      <Power className="h-3.5 w-3.5" />
      <span>{enabled ? "자동 시작 켜짐" : "자동 시작"}</span>
    </button>
  );
}
