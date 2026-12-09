export function toErrorMessage(err: unknown): string {
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message.trim();
  }
  const text = String(err ?? "").trim();
  return text.length > 0 ? text : "알 수 없는 오류";
}
