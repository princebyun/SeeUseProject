package com.usagepulse.android.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class QuotaParsingAndBackoffTest {

    @Test
    fun parsesClaudeUsageResponseMatchingWindowsParity() {
        val raw = """
            {
              "five_hour": { "utilization": 48.5, "resets_at": "2026-12-07T07:30:00Z" },
              "seven_day": { "utilization": 76.0, "resets_at": "2026-12-11T01:00:00Z" },
              "seven_day_opus": { "utilization": 15.0, "resets_at": "2026-12-11T01:00:00Z" },
              "seven_day_sonnet": null,
              "extra_usage": {
                "is_enabled": true,
                "monthly_limit": 10000,
                "used_credits": 2500,
                "utilization": 25.0
              }
            }
        """.trimIndent()

        val snap = ClaudeQuotaClient.parseUsageResponse("c1", raw, "2026-12-07T03:00:00Z")
        assertEquals(4, snap.windows.size)
        assertEquals(76.0, snap.peakUsedPercent, 0.01)
        assertEquals(25.0, snap.windows[3].extraCreditsUsedUsd ?: 0.0, 0.01)
        assertEquals(100.0, snap.windows[3].extraCreditsLimitUsd ?: 0.0, 0.01)
    }

    @Test
    fun backoffRespectsRetryAfterAnd30MinuteCeiling() {
        val dRetry = QuotaRepository.computeRateLimitBackoffSeconds(150L)
        assertTrue(dRetry in 150L..165L)

        val dMax = QuotaRepository.computeErrorBackoffSeconds(9)
        assertTrue(dMax in 1800L..1815L)
    }

    @Test
    fun rateLimitDelayIsFixedWhileErrorBackoffEscalates() {
        // `delay` within `lo..lo + 15s jitter` (PROVIDER_SPECS.md §3, T15.2).
        fun within(delay: Long, lo: Long) = delay in lo..(lo + 15L)

        // `429`: fixed 60s for `retry-after: 0`, a short value or none — no growth.
        repeat(5) { assertTrue(within(QuotaRepository.computeRateLimitBackoffSeconds(0L), 60L)) }
        assertTrue(within(QuotaRepository.computeRateLimitBackoffSeconds(5L), 60L))
        assertTrue(within(QuotaRepository.computeRateLimitBackoffSeconds(null), 60L))
        // A long server `Retry-After` is honored as-is.
        assertTrue(within(QuotaRepository.computeRateLimitBackoffSeconds(3600L), 3600L))

        // `5xx` / network errors keep escalating: 60 → 120 → 240 … → 1800 cap.
        assertTrue(within(QuotaRepository.computeErrorBackoffSeconds(0), 60L))
        assertTrue(within(QuotaRepository.computeErrorBackoffSeconds(1), 120L))
        assertTrue(within(QuotaRepository.computeErrorBackoffSeconds(2), 240L))
        assertTrue(within(QuotaRepository.computeErrorBackoffSeconds(10), 1800L))
    }
}
