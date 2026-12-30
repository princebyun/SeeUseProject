package com.usagepulse.android.core

import java.time.ZoneId

enum class AccountStatusTone {
    ERROR,
    WARNING,
    INFO
}

data class AccountStatusBanner(
    val text: String,
    val tone: AccountStatusTone
)

/** Shown by widgets and the status bar notification when no account is left to show (§7.4). */
const val ALL_ACCOUNTS_PAUSED_TEXT = "모든 계정이 일시 중지되었습니다"

/**
 * Pure account status banner & backoff helper extracted from the Compose dashboard (AU-8).
 */
object AccountStatusFormatter {

    fun isRateLimitedBackoffActive(account: ProviderAccount, nowEpochMs: Long): Boolean {
        if (account.authStatus != AuthStatus.RATE_LIMITED) return false
        val backoffUntilMs = ResetTimeFormatter.parseIsoInstant(account.backoffUntil)?.toEpochMilli()
            ?: return false
        return nowEpochMs < backoffUntilMs
    }

    /** Short failures (one or two missed polls) are not worth a notice on narrow surfaces. */
    private const val SHORT_NOTICE_GRACE_MS = 10 * 60_000L

    /**
     * Notice for widgets and the status bar notification when the shown values are no longer live
     * (UI_DATA_SPEC.md §7.3), or `null` while they are current or only briefly delayed.
     */
    fun formatShortNotice(
        account: ProviderAccount,
        snapshot: AccountQuotaSnapshot?,
        nowEpochMs: Long
    ): String? {
        if (account.authStatus == AuthStatus.AUTH_EXPIRED) return "로그인 필요"
        if (!StaleContext.of(account, snapshot).isStale) return null
        val lastFetchedMs = ResetTimeFormatter
            .parseIsoInstant(RefreshStatusFormatter.effectiveFetchedAt(snapshot))
            ?.toEpochMilli()
        if (lastFetchedMs != null && nowEpochMs - lastFetchedMs < SHORT_NOTICE_GRACE_MS) return null
        return when (account.authStatus) {
            AuthStatus.RATE_LIMITED -> "요청 제한"
            AuthStatus.ERROR -> "연결 오류"
            else -> "갱신 지연"
        }
    }

    fun formatBanner(
        account: ProviderAccount,
        snapshot: AccountQuotaSnapshot?,
        nowEpochMs: Long,
        zoneId: ZoneId = ZoneId.systemDefault()
    ): AccountStatusBanner? {
        if (!account.enabled) {
            return AccountStatusBanner(
                text = "일시 중지됨 — 자동 갱신과 알림이 멈춰 있습니다.",
                tone = AccountStatusTone.INFO
            )
        }
        val lastSuccessText = ResetTimeFormatter.formatShortLocalTime(
            iso = account.lastSuccessAt,
            nowEpochMs = nowEpochMs,
            zoneId = zoneId
        )
        val retryTimeText = ResetTimeFormatter.formatShortLocalTime(
            iso = account.backoffUntil,
            nowEpochMs = nowEpochMs,
            zoneId = zoneId
        )

        return when (account.authStatus) {
            AuthStatus.AUTH_EXPIRED -> {
                val suffix = lastSuccessText?.let { " (마지막 성공 $it)" }.orEmpty()
                AccountStatusBanner(
                    text = "인증이 만료되었습니다. 계정을 다시 연결해 주세요.$suffix",
                    tone = AccountStatusTone.ERROR
                )
            }
            AuthStatus.RATE_LIMITED -> {
                val parts = listOfNotNull(
                    lastSuccessText?.let { "마지막 성공 $it" },
                    retryTimeText?.let { "$it 이후 재시도" } ?: "백오프 후 자동 재시도"
                ).joinToString(" · ")
                AccountStatusBanner(
                    text = "429 요청 제한 — $parts",
                    tone = AccountStatusTone.WARNING
                )
            }
            AuthStatus.ERROR -> {
                val parts = listOfNotNull(
                    snapshot?.errorMessage,
                    lastSuccessText?.let { "마지막 성공 $it" },
                    retryTimeText?.let { "$it 이후 자동 재시도" } ?: "연결 확인 후 자동 재시도"
                ).joinToString(" · ")
                AccountStatusBanner(
                    text = "조회 오류 — $parts",
                    tone = AccountStatusTone.ERROR
                )
            }
            AuthStatus.ACTIVE -> null
        }
    }
}
