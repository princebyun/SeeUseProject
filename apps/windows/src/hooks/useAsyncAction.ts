import { useCallback, useEffect, useState } from "react";
import { toErrorMessage } from "../core/errors";

export interface ActionStatus {
  tone: "success" | "info" | "error";
  text: string;
}

const INFO_DURATION_MS = 10_000;

/** Result of an action that worked but has something to explain. It disappears by itself. */
export class InfoResult {
  constructor(readonly text: string) {}
}

export function useAsyncAction() {
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<ActionStatus | null>(null);

  useEffect(() => {
    if (status?.tone !== "info") return;
    const timer = window.setTimeout(() => setStatus(null), INFO_DURATION_MS);
    return () => window.clearTimeout(timer);
  }, [status]);

  /**
   * Never rejects: a failure becomes the error status, a returned text the success status and an
   * `InfoResult` the info status.
   */
  const run = useCallback(async (fn: () => Promise<unknown>) => {
    setBusy(true);
    setStatus(null);
    try {
      const result = await fn();
      if (typeof result === "string" && result) {
        setStatus({ tone: "success", text: result });
      } else if (result instanceof InfoResult) {
        setStatus({ tone: "info", text: result.text });
      }
    } catch (err) {
      setStatus({ tone: "error", text: toErrorMessage(err) });
    } finally {
      setBusy(false);
    }
  }, []);

  return { busy, status, setStatus, run };
}
