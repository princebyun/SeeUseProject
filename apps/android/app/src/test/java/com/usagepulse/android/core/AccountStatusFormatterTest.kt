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
        assertNull(AccountStatusFormatter.formatBanner(active, nowMs, kst))
        assertFalse(AccountStatusFormatter.isRateLimitedBackoffActive(active, nowMs))

        val rateLimited = TestFixtures.sampleAccount(authStatus = AuthStatus.RATE_LIMITED).copy(
            lastSuccessAt = "2026-12-10T00:45:00Z", // 09:45 KST
            backoffUntil = "2026-12-10T01:05:00Z" // 10:05 KST
        )
        assertTrue(AccountStatusFormatter.isRateLimitedBackoffActive(rateLimited, nowMs))
        val rlBanner = AccountStatusFormatter.formatBanner(rateLimited, nowMs, kst)!!
        assertEquals(AccountStatusTone.WARNING, rlBanner.tone)
        assertEquals("429 요청 제한 — 마지막 성공 09:45 · 10:05 이후 재시도", rlBanner.text)

        val expiredBackoff = rateLimited.copy(backoffUntil = "2026-12-10T00:59:00Z")
        assertFalse(AccountStatusFormatter.isRateLimitedBackoffActive(expiredBackoff, nowMs))

        val authExpired = TestFixtures.sampleAccount(authStatus = AuthStatus.AUTH_EXPIRED).copy(
            lastSuccessAt = "2026-12-09T14:00:00Z" // 12/09 23:00 KST
        )
        val expBanner = AccountStatusFormatter.formatBanner(authExpired, nowMs, kst)!!
        assertEquals(AccountStatusTone.ERROR, expBanner.tone)
        assertEquals("인증이 만료되었습니다. 계정을 다시 연결해 주세요. (마지막 성공 12/09 23:00)", expBanner.text)

        val errored = TestFixtures.sampleAccount(authStatus = AuthStatus.ERROR)
        val errBanner = AccountStatusFormatter.formatBanner(errored, nowMs, kst)!!
        assertEquals(AccountStatusTone.ERROR, errBanner.tone)
        assertEquals("조회 오류 — 연결 확인 후 자동 재시도", errBanner.text)
    }
}
