package com.usagepulse.android.core

import com.usagepulse.android.TestFixtures
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant
import java.time.ZoneId

class AccountStatusFormatterTest {

    private val kst: ZoneId = ZoneId.of("Asia/Seoul")
    private val nowMs: Long = Instant.parse("2026-12-10T01:00:00Z").toEpochMilli() // 10:00 KST

    @Test
    fun formatsBannersAndRateLimitBackoffCheckAcrossAllAuthStatuses() {
        val active = TestFixtures.sampleAccount(authStatus = AuthStatus.ACTIVE)
        assertNull(AccountStatusFormatter.formatBanner(active, null, nowMs, kst))
        assertFalse(AccountStatusFormatter.isRateLimitedBackoffActive(active, nowMs))

        val rateLimited = TestFixtures.sampleAccount(authStatus = AuthStatus.RATE_LIMITED).copy(
            lastSuccessAt = "2026-12-10T00:45:00Z", // 09:45 KST
            backoffUntil = "2026-12-10T01:05:00Z" // 10:05 KST
        )
        assertTrue(AccountStatusFormatter.isRateLimitedBackoffActive(rateLimited, nowMs))
        val rlBanner = AccountStatusFormatter.formatBanner(rateLimited, null, nowMs, kst)!!
        assertEquals(AccountStatusTone.WARNING, rlBanner.tone)
        assertEquals("429 요청 제한 — 마지막 성공 09:45 · 10:05 이후 재시도", rlBanner.text)

        val expiredBackoff = rateLimited.copy(backoffUntil = "2026-12-10T00:59:00Z")
        assertFalse(AccountStatusFormatter.isRateLimitedBackoffActive(expiredBackoff, nowMs))

        val authExpired = TestFixtures.sampleAccount(authStatus = AuthStatus.AUTH_EXPIRED).copy(
            lastSuccessAt = "2026-12-09T14:00:00Z" // 12/09 23:00 KST
        )
        val expBanner = AccountStatusFormatter.formatBanner(authExpired, null, nowMs, kst)!!
        assertEquals(AccountStatusTone.ERROR, expBanner.tone)
        assertEquals("인증이 만료되었습니다. 계정을 다시 연결해 주세요. (마지막 성공 12/09 23:00)", expBanner.text)

        // Paused by the user: takes precedence over every other state (§7.4).
        val paused = authExpired.copy(enabled = false)
        val pausedBanner = AccountStatusFormatter.formatBanner(paused, null, nowMs, kst)!!
        assertEquals(AccountStatusTone.INFO, pausedBanner.tone)
        assertTrue(pausedBanner.text.startsWith("일시 중지됨"))
        val pausedContext = StaleContext.of(paused, null)
        assertTrue(pausedContext.isStale)
        assertEquals(
            "리셋 지남 · 다시 시작하면 갱신됩니다",
            ResetTimeFormatter.formatStalePastResetLabel(pausedContext, nowMs, kst)
        )

        val errored = TestFixtures.sampleAccount(authStatus = AuthStatus.ERROR)
        val errBanner = AccountStatusFormatter.formatBanner(errored, null, nowMs, kst)!!
        assertEquals(AccountStatusTone.ERROR, errBanner.tone)
        assertEquals("조회 오류 — 연결 확인 후 자동 재시도", errBanner.text)
        val failed = AccountQuotaSnapshot.staleEmpty(errored.accountId, errored.provider, "서버 오류 (HTTP 503)")
        val retrying = errored.copy(
            lastSuccessAt = "2026-12-10T00:45:00Z",
            backoffUntil = "2026-12-10T01:05:00Z"
        )
        assertEquals(
            "조회 오류 — 서버 오류 (HTTP 503) · 마지막 성공 09:45 · 10:05 이후 자동 재시도",
            AccountStatusFormatter.formatBanner(retrying, failed, nowMs, kst)!!.text
        )
    }

    @Test
    fun shortNoticeAppearsOnlyWhenValuesAreNoLongerLive() {
        fun notice(status: AuthStatus, fetchedAt: String, isStale: Boolean) =
            AccountStatusFormatter.formatShortNotice(
                TestFixtures.sampleAccount(authStatus = status),
                TestFixtures.sampleSnapshot(
                    fetchedAt = fetchedAt,
                    windows = listOf(
                        QuotaWindow.fromUsed("five_hour", "5h", "5h", WindowKind.ROLLING_5H, 40.0, null)
                    ),
                    isStale = isStale
                ),
                nowMs
            )
        val fiveMinutesAgo = "2026-12-10T00:55:00Z"
        val tenMinutesAgo = "2026-12-10T00:50:00Z"

        assertNull(notice(AuthStatus.ACTIVE, tenMinutesAgo, isStale = false))
        // A login can only be fixed by the user, so it is shown at once.
        assertEquals("로그인 필요", notice(AuthStatus.AUTH_EXPIRED, fiveMinutesAgo, isStale = true))
        // Short interruptions stay quiet; longer ones name the cause.
        assertNull(notice(AuthStatus.RATE_LIMITED, fiveMinutesAgo, isStale = true))
        assertEquals("요청 제한", notice(AuthStatus.RATE_LIMITED, tenMinutesAgo, isStale = true))
        assertEquals("연결 오류", notice(AuthStatus.ERROR, tenMinutesAgo, isStale = true))
        assertEquals("갱신 지연", notice(AuthStatus.ACTIVE, tenMinutesAgo, isStale = true))
        // Never fetched: a failing account says so, a new one is just waiting.
        assertEquals(
            "연결 오류",
            AccountStatusFormatter.formatShortNotice(
                TestFixtures.sampleAccount(authStatus = AuthStatus.ERROR), null, nowMs
            )
        )
        assertNull(AccountStatusFormatter.formatShortNotice(TestFixtures.sampleAccount(), null, nowMs))
    }
}
