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
    fun backoffRespectsRetryAfter() {
        val dRetry = QuotaRepository.computeBackoffSeconds(150L)
        assertTrue(dRetry in 150L..165L)
    }

    @Test
    fun backoffDelayIsFixedForRateLimitAndErrors() {
        // `delay` within `lo..lo + 15s jitter` (PROVIDER_SPECS.md §3, T15.2 / T16.2).
        fun within(delay: Long, lo: Long) = delay in lo..(lo + 15L)

        // `429` with `retry-after: 0` / a short value, and `5xx` / network errors (no
        // `Retry-After`): fixed 60s on every repeat — no growth.
        repeat(5) { assertTrue(within(QuotaRepository.computeBackoffSeconds(0L), 60L)) }
        assertTrue(within(QuotaRepository.computeBackoffSeconds(5L), 60L))
        repeat(5) { assertTrue(within(QuotaRepository.computeBackoffSeconds(null), 60L)) }
        // A long server `Retry-After` is honored as-is.
        assertTrue(within(QuotaRepository.computeBackoffSeconds(3600L), 3600L))
    }
}
