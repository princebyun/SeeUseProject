import { X } from "lucide-react";
import { useEffect, type FormEvent, type ReactNode } from "react";

interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  subtitle?: string;
  footer?: ReactNode;
  as?: "div" | "form";
  onSubmit?: (e: FormEvent) => void;
  maxHeightClass?: string;
  children: ReactNode;
}

export function Modal({
  open,
  onClose,
  title,
  subtitle,
  footer,
  as = "div",
  onSubmit,
  maxHeightClass = "max-h-[88vh]",
  children,
}: ModalProps) {
  useEffect(() => {
    if (!open) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open, onClose]);

  if (!open) return null;

  const header = (
    <div className="flex items-center justify-between border-b border-slate-800 px-5 py-4">
      <div>
        <h2 className="text-base font-semibold text-white">{title}</h2>
        {subtitle && <p className="text-xs text-slate-400">{subtitle}</p>}
      </div>
      <button
        type="button"
        aria-label="닫기"
        onClick={onClose}
        className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
      >
        <X className="h-4 w-4" />
      </button>
    </div>
  );

  const shellClass = `flex ${maxHeightClass} w-full max-w-2xl flex-col rounded-2xl border border-slate-800 bg-slate-900 shadow-2xl`;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={title}
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 p-4 backdrop-blur-sm"
    >
      {as === "form" ? (
        <form onSubmit={onSubmit} className={shellClass}>
          {header}
          {children}
          {footer}
        </form>
      ) : (
        <div className={shellClass}>
          {header}
          {children}
          {footer}
        </div>
      )}
    </div>
  );
}
