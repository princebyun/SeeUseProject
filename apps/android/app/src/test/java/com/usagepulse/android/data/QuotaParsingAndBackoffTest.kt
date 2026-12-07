package com.usagepulse.android.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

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
    fun parsesGeminiRetrieveUserQuotaWithProto3ZeroOmission() {
        val raw = """
            {
              "buckets": [
                {
                  "modelId": "gemini-4-carbon",
                  "tokenType": "REQUESTS",
                  "resetTime": "2026-12-07T07:30:00Z"
                },
                {
                  "modelId": "gemini-3.1-pro",
                  "tokenType": "REQUESTS",
                  "remainingFraction": 0.60,
                  "resetTime": "2026-12-08T00:00:00Z"
                }
              ]
            }
        """.trimIndent()

        val nowMs = Instant.parse("2026-12-07T03:00:00Z").toEpochMilli()
        val snap = GeminiQuotaClient.parseQuotaResponse("g1", raw, nowMs, "2026-12-07T03:00:00Z")
        assertEquals(2, snap.windows.size)
        assertEquals("Gemini 4 Carbon", snap.windows[0].label)
        assertEquals(100.0, snap.windows[0].usedPercent, 0.01)
        assertEquals(40.0, snap.windows[1].usedPercent, 0.01)
    }

    @Test
    fun backoffRespectsRetryAfterAnd30MinuteCeiling() {
        val dRetry = QuotaRepository.computeBackoffSeconds(0, 150L)
        assertTrue(dRetry in 150L..160L)

        val dMax = QuotaRepository.computeBackoffSeconds(9, null)
        assertTrue(dMax in 1800L..1815L)
    }
}
