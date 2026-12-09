import type { ReactNode } from "react";

export type NoticeTone = "rose" | "amber" | "sky" | "emerald";

const TONE_CLASSES: Record<NoticeTone, string> = {
  rose: "border-rose-500/30 bg-rose-500/10 text-rose-200",
  amber: "border-amber-500/30 bg-amber-500/10 text-amber-200",
  sky: "border-sky-500/30 bg-sky-500/10 text-sky-200",
  emerald: "border-emerald-500/30 bg-emerald-500/10 text-emerald-300",
};

interface NoticeBannerProps {
  tone: NoticeTone;
  icon?: ReactNode;
  size?: "sm" | "md";
  role?: "alert" | "status";
  testId?: string;
  className?: string;
  children: ReactNode;
}

export function NoticeBanner({
  tone,
  icon,
  size = "md",
  role,
  testId,
  className = "",
  children,
}: NoticeBannerProps) {
  const sizeClass =
    size === "sm"
      ? "rounded-md px-2 py-1 text-[10px]"
      : "rounded-xl px-3 py-2 text-xs";
  const layoutClass = icon ? "flex items-center gap-2" : "";
  return (
    <div
      data-testid={testId}
      role={role}
      className={`border ${TONE_CLASSES[tone]} ${sizeClass} ${layoutClass} ${className}`.trim()}
    >
      {icon}
      {icon ? <span>{children}</span> : children}
    </div>
  );
}
