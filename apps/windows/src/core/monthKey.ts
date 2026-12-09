export function formatKoreanYearMonth(monthKey?: string | null): string {
  if (!monthKey) return "당월";
  const parts = monthKey.split("-");
  if (parts.length !== 2) return monthKey;
  const year = Number(parts[0]);
  const month = Number(parts[1]);
  if (!Number.isFinite(year) || !Number.isFinite(month)) return monthKey;
  return `${year}년 ${month}월`;
}

export function formatKoreanMonthOnly(monthKey?: string | null): string {
  if (!monthKey) return "당월";
  const parts = monthKey.split("-");
  if (parts.length !== 2) return "당월";
  const month = Number(parts[1]);
  return Number.isFinite(month) && month >= 1 && month <= 12
    ? `${month}월`
    : "당월";
}

export function formatShortMonthDay(dateKey?: string | null): string | null {
  if (!dateKey) return null;
  const parts = dateKey.split("-");
  if (parts.length !== 3) return null;
  return `${parts[1]}/${parts[2]}`;
}
