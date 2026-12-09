import { useCallback, useState } from "react";
import { toErrorMessage } from "../core/errors";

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
      setStatus({ tone: "error", text: toErrorMessage(err) });
    } finally {
      setBusy(false);
    }
  }, []);

  return { busy, status, setStatus, run };
}
