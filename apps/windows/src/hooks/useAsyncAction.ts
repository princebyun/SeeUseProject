import { useCallback, useState } from "react";

export interface ActionStatus {
  tone: "success" | "error";
  text: string;
}

export function useAsyncAction() {
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<ActionStatus | null>(null);

  const run = useCallback(async (fn: () => Promise<string | void>) => {
    setBusy(true);
    setStatus(null);
    try {
      const successText = await fn();
      if (successText) {
        setStatus({ tone: "success", text: successText });
      }
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setStatus({ tone: "error", text: message || "알 수 없는 오류" });
    } finally {
      setBusy(false);
    }
  }, []);

  return { busy, status, setStatus, run };
}
