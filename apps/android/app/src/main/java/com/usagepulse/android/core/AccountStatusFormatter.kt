package com.usagepulse.android.core

import java.time.ZoneId

enum class AccountStatusTone {
    ERROR,
    WARNING
}

data class AccountStatusBanner(
    val text: String,
    val tone: AccountStatusTone
)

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

    fun formatBanner(
        account: ProviderAccount,
        nowEpochMs: Long,
        zoneId: ZoneId = ZoneId.systemDefault()
    ): AccountStatusBanner? {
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
