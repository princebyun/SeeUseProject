import type { ActionStatus } from "../../hooks/useAsyncAction";
import { NoticeBanner } from "./NoticeBanner";

/** Result of the last user action (`useAsyncAction`), if there is anything to say. */
export function ActionNotice({
  status,
  testId,
}: {
  status: ActionStatus | null;
  testId?: string;
}) {
  if (!status) return null;
  const isError = status.tone === "error";
  return (
    <NoticeBanner
      tone={isError ? "rose" : status.tone === "info" ? "sky" : "emerald"}
      role={isError ? "alert" : "status"}
      testId={testId}
    >
      {status.text}
    </NoticeBanner>
  );
}
