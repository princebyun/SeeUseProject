export function formatTokenCount(count: number): string {
  if (!Number.isFinite(count) || count <= 0) return "0";
  if (count >= 1_000_000_000) {
    return `${(count / 1_000_000_000).toFixed(2).replace(/\.00$/, "")}B`;
  }
  if (count >= 1_000_000) {
    return `${(count / 1_000_000).toFixed(2).replace(/\.00$/, "")}M`;
  }
  if (count >= 1_000) {
    return `${(count / 1_000).toFixed(1).replace(/\.0$/, "")}K`;
  }
  return `${Math.round(count)}`;
}

export function formatUsd(amount: number): string {
  if (!Number.isFinite(amount) || amount <= 0) return "$0.00";
  if (amount < 0.01) return `<$0.01`;
  return `$${amount.toLocaleString("en-US", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })}`;
}

export function formatKrw(amount: number): string {
  if (!Number.isFinite(amount) || amount <= 0) return "₩0";
  return `₩${Math.round(amount).toLocaleString("ko-KR")}`;
}

export function formatPlainUsd(amount: number): string {
  if (!Number.isFinite(amount) || amount <= 0) return "$0";
  const rounded = Math.round(amount * 100) / 100;
  return Number.isInteger(rounded) ? `$${rounded}` : `$${rounded.toFixed(2)}`;
}

export function formatRoi(roi: number): string {
  return `${roi.toFixed(2)}x`;
}
