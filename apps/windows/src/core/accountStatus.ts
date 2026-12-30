import type {
  AccountQuotaSnapshot,
  AuthMethod,
  ProviderAccount,
} from "../types/models";
import { isClaudeCodeConnection } from "./refreshStatus";
import {
  formatShortLocalTime,
  isResetPast,
  parseIsoEpochMs,
  type StaleContext,
} from "./resetFormatter";

export type AccountStatusTone = "rose" | "amber" | "sky";
export type AccountStatusKind =
  | "paused"
  | "auth_expired"
  | "rate_limited"
  | "error"
  | "local_stale";

export interface AccountStatusBanner {
  kind: AccountStatusKind;
  tone: AccountStatusTone;
  cardText: string;
  widgetBadgeText: string;
  widgetBadgeClass: string;
  widgetBannerText: string;
  showClaudeCodeRateLimitTip: boolean;
  showConnectionFailureTip: boolean;
}

/** Cause of a failed poll that got no connection or no answer in time (`UI_DATA_SPEC.md` §7.5). */
export const CONNECTION_FAILURE_CAUSE = "네트워크 연결 실패";

/**
 * §7.5: extra line under the banner with that cause. A firewall that asks before it lets a new
 * program connect only causes a timeout, so the app cannot tell it from a lost connection.
 */
export const CONNECTION_FAILURE_TIP =
  "인터넷이 되는데도 계속 실패하면, 보안 프로그램이 띄운 연결 허용 창에서 UsagePulse를 허용하세요. 새 버전은 처음 켤 때 다시 물어볼 수 있습니다.";

export interface ResolvedAccountStatus {
  isNonFresh: boolean;
  isRateLimitedBackoffActive: boolean;
  lastSuccessText: string | null;
  retryTimeText: string | null;
  staleContext: StaleContext;
  banner: AccountStatusBanner | null;
}

export function isDeprecatedAuthMethod(authMethod: AuthMethod): boolean {
  return authMethod === "oauth_pkce";
}

/**
 * Maximum `usedPercent` across primary windows (`windowKind !== "monthly_extra"`) that are
 * NOT stale past reset (`UI_DATA_SPEC.md` §3.4 / XC-3).
 * Returns `null` when the snapshot has no windows or every primary window has passed reset while stale.
 */
export function computeEffectivePeakUsed(
  snapshot: AccountQuotaSnapshot | undefined,
  isNonFresh: boolean,
  nowMs: number,
): number | null {
  if (!snapshot || snapshot.windows.length === 0) return null;
  let peak: number | null = null;
  for (const win of snapshot.windows) {
    if (win.windowKind === "monthly_extra") continue;
    if (isNonFresh && isResetPast(win.resetsAt, nowMs)) continue;
    peak = peak === null ? win.usedPercent : Math.max(peak, win.usedPercent);
  }
  return peak;
}

/**
 * Single source of truth for account status banners, widget badges, backoff guards,
 * and `StaleContext` across Dashboard cards and the Floating Widget (WC-1 / XC-4).
 */
export function resolveAccountStatus(
  account: ProviderAccount,
  snapshot: AccountQuotaSnapshot | undefined,
  nowMs: number,
  timeZone?: string,
): ResolvedAccountStatus {
  const backoffUntilMs = parseIsoEpochMs(account.backoffUntil);
  const isRateLimitedBackoffActive =
    account.authStatus === "rate_limited" &&
    backoffUntilMs !== null &&
    nowMs < backoffUntilMs;

  const lastSuccessText = formatShortLocalTime(
    account.lastSuccessAt,
    nowMs,
    timeZone,
  );
  const retryTimeText = formatShortLocalTime(
    account.backoffUntil,
    nowMs,
    timeZone,
  );

  const isPaused = !account.enabled;
  const isNonFresh = Boolean(
    isPaused || snapshot?.isStale || account.authStatus !== "active",
  );
  const staleContext: StaleContext = {
    isStale: isNonFresh,
    authStatus: account.authStatus,
    authMethod: account.authMethod,
    provider: account.provider,
    backoffUntil: account.backoffUntil,
    errorMessage: snapshot?.errorMessage,
    isPaused,
  };

  let banner: AccountStatusBanner | null = null;

  if (isPaused) {
    banner = {
      kind: "paused",
      tone: "sky",
      cardText: "일시 중지됨 — 자동 갱신과 알림이 멈춰 있습니다.",
      widgetBadgeText: "중지",
      widgetBadgeClass: "border-slate-600 bg-slate-800 text-slate-300",
      widgetBannerText: "일시 중지됨",
      showClaudeCodeRateLimitTip: false,
      showConnectionFailureTip: false,
    };
  } else if (account.authStatus === "auth_expired") {
    const deprecated = isDeprecatedAuthMethod(account.authMethod);
    const cardCore = deprecated
      ? "더 이상 지원하지 않는 연결 방식입니다. 계정 관리에서 삭제한 뒤 Antigravity 또는 Gemini CLI로 연결해 주세요."
      : "인증 세션이 만료되었습니다. 다시 로그인해 주세요.";
    const widgetCore = deprecated
      ? "지원 종료 · 계정 삭제 필요"
      : "인증 만료 · 다시 로그인 필요";
    banner = {
      kind: "auth_expired",
      tone: "rose",
      cardText: lastSuccessText
        ? `${cardCore} (마지막 성공 ${lastSuccessText})`
        : cardCore,
      widgetBadgeText: "만료",
      widgetBadgeClass: "border-rose-500/40 bg-rose-500/15 text-rose-300",
      widgetBannerText: lastSuccessText
        ? `${widgetCore} · 마지막 ${lastSuccessText}`
        : widgetCore,
      showClaudeCodeRateLimitTip: false,
      showConnectionFailureTip: false,
    };
  } else if (account.authStatus === "rate_limited") {
    const cardParts = [
      lastSuccessText ? `마지막 성공 ${lastSuccessText}` : null,
      retryTimeText ? `${retryTimeText} 이후 재시도` : "백오프 후 자동 재시도",
    ].filter(Boolean);
    const widgetParts = [
      lastSuccessText ? `마지막 ${lastSuccessText}` : null,
      retryTimeText ? `${retryTimeText} 재시도` : "자동 재시도 대기",
    ].filter(Boolean);
    banner = {
      kind: "rate_limited",
      tone: "amber",
      cardText: `429 요청 제한 — ${cardParts.join(" · ")}`,
      widgetBadgeText: "429",
      widgetBadgeClass: "border-amber-500/40 bg-amber-500/15 text-amber-300",
      widgetBannerText: `429 요청 제한 · ${widgetParts.join(" · ")}`,
      showClaudeCodeRateLimitTip: isClaudeCodeConnection(account),
      showConnectionFailureTip: false,
    };
  } else if (account.authStatus === "error") {
    const cause = snapshot?.errorMessage || null;
    const cardParts = [
      cause,
      lastSuccessText ? `마지막 성공 ${lastSuccessText}` : null,
      retryTimeText
        ? `${retryTimeText} 이후 자동 재시도`
        : "연결 확인 후 자동 재시도",
    ].filter(Boolean);
    const widgetParts = [
      cause,
      lastSuccessText ? `마지막 ${lastSuccessText}` : null,
      retryTimeText ? `${retryTimeText} 재시도` : "연결 확인 후 재시도",
    ].filter(Boolean);
    banner = {
      kind: "error",
      tone: "rose",
      cardText: `조회 오류 — ${cardParts.join(" · ")}`,
      widgetBadgeText: "오류",
      widgetBadgeClass: "border-rose-500/40 bg-rose-500/15 text-rose-300",
      widgetBannerText: `조회 오류 · ${widgetParts.join(" · ")}`,
      showClaudeCodeRateLimitTip: false,
      // Antigravity is asked inside this PC, which no firewall interrupts.
      showConnectionFailureTip:
        cause === CONNECTION_FAILURE_CAUSE &&
        account.authMethod !== "antigravity_local",
    };
  } else if (snapshot?.isStale) {
    const baseMsg = snapshot.errorMessage || "이전 스냅샷 표시 중";
    banner = {
      kind: "local_stale",
      tone: "sky",
      cardText: snapshot.errorMessage
        ? lastSuccessText
          ? `${snapshot.errorMessage} · 마지막 성공 ${lastSuccessText}`
          : snapshot.errorMessage
        : "",
      widgetBadgeText: "지연",
      widgetBadgeClass: "border-sky-500/40 bg-sky-500/15 text-sky-300",
      widgetBannerText: lastSuccessText
        ? `${baseMsg} · 마지막 ${lastSuccessText}`
        : baseMsg,
      showClaudeCodeRateLimitTip: false,
      showConnectionFailureTip: false,
    };
  }

  return {
    isNonFresh,
    isRateLimitedBackoffActive,
    lastSuccessText,
    retryTimeText,
    staleContext,
    banner,
  };
}
