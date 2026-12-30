package com.usagepulse.android.core

import com.usagepulse.android.data.ClaudeQuotaClient
import org.junit.Assert.assertEquals
import org.junit.Test

class ResetTimeNormalizationTest {

    /** Same vectors as Windows `reset_time.rs`. */
    @Test
    fun roundsToTheNearestMinuteAndKeepsOtherText() {
        val vectors = mapOf(
            "2026-12-14T15:00:00.147237+00:00" to "2026-12-14T15:00:00Z",
            "2026-12-14T14:59:59.943648+00:00" to "2026-12-14T15:00:00Z",
            "2026-12-15T00:00:00+09:00" to "2026-12-14T15:00:00Z",
            "2026-12-14T15:00:00Z" to "2026-12-14T15:00:00Z",
            "2026-12-31T23:59:45Z" to "2027-01-01T00:00:00Z",
            "soon" to "soon"
        )
        for ((raw, expected) in vectors) {
            assertEquals(expected, ResetTimeFormatter.normalizeResetIso(raw))
        }
    }

    @Test
    fun claudeResponseTimesAreStoredNormalized() {
        val snap = ClaudeQuotaClient.parseUsageResponse(
            "c-1",
            """{"five_hour":{"utilization":10.0,"resets_at":"2026-12-14T14:59:59.943648+00:00"}}""",
            "2026-12-14T12:00:00Z"
        )
        assertEquals("2026-12-14T15:00:00Z", snap.windows.single().resetsAt)
    }
}
