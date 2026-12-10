import { isDeprecatedAuthMethod } from "../../core/accountStatus";
import type { AuthMethod, ProviderType } from "../../types/models";

export interface ProviderMeta {
  label: string;
  dotClass: string;
  badgeClass: string;
  barClass: string;
}

export const PROVIDER_META: Record<ProviderType, ProviderMeta> = {
  claude: {
    label: "Claude",
    dotClass: "bg-orange-400",
    badgeClass: "bg-orange-500/15 text-orange-300 border-orange-500/30",
    barClass: "bg-orange-400",
  },
  gemini: {
    label: "Gemini",
    dotClass: "bg-sky-400",
    badgeClass: "bg-sky-500/15 text-sky-300 border-sky-500/30",
    barClass: "bg-sky-400",
  },
};

export function isDeprecatedAuth(authMethod: AuthMethod): boolean {
  return isDeprecatedAuthMethod(authMethod);
}

interface ProviderDotProps {
  provider: ProviderType;
  size?: "sm" | "md";
}

export function ProviderDot({ provider, size = "md" }: ProviderDotProps) {
  const sizeClass = size === "sm" ? "h-1.5 w-1.5" : "h-2 w-2";
  return (
    <span
      aria-hidden="true"
      className={`${sizeClass} shrink-0 rounded-full ${PROVIDER_META[provider].dotClass}`}
    />
  );
}
