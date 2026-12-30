import { useCallback, useState } from "react";
import { toErrorMessage } from "../core/errors";

export interface ActionStatus {
  tone: "success" | "error";
  text: string;
}

export function useAsyncAction() {
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<ActionStatus | null>(null);

  /** Never rejects: a failure becomes the error status, a returned text the success status. */
  const run = useCallback(async (fn: () => Promise<unknown>) => {
    setBusy(true);
    setStatus(null);
    try {
      const result = await fn();
      if (typeof result === "string" && result) {
        setStatus({ tone: "success", text: result });
      }
    } catch (err) {
      setStatus({ tone: "error", text: toErrorMessage(err) });
    } finally {
      setBusy(false);
    }
  }, []);

  return { busy, status, setStatus, run };
}
