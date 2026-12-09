import type { ReactNode } from "react";

interface IconButtonProps {
  onClick: () => void;
  title?: string;
  ariaLabel?: string;
  disabled?: boolean;
  size?: "sm" | "md";
  testId?: string;
  className?: string;
  children: ReactNode;
}

export function IconButton({
  onClick,
  title,
  ariaLabel,
  disabled = false,
  size = "md",
  testId,
  className = "",
  children,
}: IconButtonProps) {
  const sizeClass =
    size === "sm" ? "rounded-md p-1" : "rounded-lg p-1.5";
  return (
    <button
      type="button"
      data-testid={testId}
      aria-label={ariaLabel}
      title={title}
      disabled={disabled}
      onClick={onClick}
      className={`${sizeClass} text-slate-400 transition hover:bg-slate-800 hover:text-white disabled:opacity-50 ${className}`.trim()}
    >
      {children}
    </button>
  );
}
