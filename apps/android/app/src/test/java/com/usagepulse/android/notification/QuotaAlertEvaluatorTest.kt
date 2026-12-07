package com.usagepulse.android.notification

import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.WindowKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

class QuotaAlertEvaluatorTest {

    @Test
    fun emits70And85ThresholdAlertsOncePerResetCycleAndReArmsOnNextCycle() {
        val fired = mutableSetOf<String>()
        val acct = ProviderAccount(
            accountId = "c-1",
            provider = ProviderType.CLAUDE,
            alias = "Personal",
            authMethod = AuthMethod.WEB_SESSION,
            createdAt = "2026-12-07T00:00:00Z"
        )
        val nowMs = Instant.parse("2026-12-07T05:48:00Z").toEpochMilli()

        // 1. At 72% -> fires 70% warning once
        val snap72 = AccountQuotaSnapshot(
            accountId = "c-1",
            provider = ProviderType.CLAUDE,
            fetchedAt = "2026-12-07T05:48:00Z",
            peakUsedPercent = 72.0,
            windows = listOf(
                QuotaWindow(
                    windowId = "five_hour",
                    label = "5h 세션 한도",
                    shortLabel = "5h",
                    windowKind = WindowKind.ROLLING_5H,
                    cycleDurationSeconds = 18_000L,
                    usedPercent = 72.0,
                    remainingPercent = 28.0,
                    resetsAt = "2026-12-07T07:30:00Z"
                )
            )
        )

        val firstAlerts = QuotaAlertEvaluator.evaluateAccountAlerts(acct, snap72, nowMs) { it in fired }
        assertEquals(1, firstAlerts.size)
        assertEquals(70, firstAlerts[0].thresholdPercent)
        fired += firstAlerts[0].dedupKey

        // Duplicate poll in same cycle -> 0 alerts
        val dupAlerts = QuotaAlertEvaluator.evaluateAccountAlerts(acct, snap72, nowMs) { it in fired }
        assertTrue(dupAlerts.isEmpty())

        // 2. Crosses 85% in same cycle -> fires 85% critical alert
        val snap89 = snap72.copy(
            peakUsedPercent = 89.0,
            windows = listOf(snap72.windows[0].copy(usedPercent = 89.0, remainingPercent = 11.0))
        )
        val critAlerts = QuotaAlertEvaluator.evaluateAccountAlerts(acct, snap89, nowMs) { it in fired }
        assertEquals(1, critAlerts.size)
        assertEquals(85, critAlerts[0].thresholdPercent)
        fired += critAlerts[0].dedupKey

        // 3. Next reset cycle (`resetsAt` advances) -> re-arms cleanly!
        val nextCycleSnap = snap72.copy(
            windows = listOf(snap72.windows[0].copy(resetsAt = "2026-12-07T12:30:00Z"))
        )
        val reArmedAlerts =
            QuotaAlertEvaluator.evaluateAccountAlerts(acct, nextCycleSnap, nowMs) { it in fired }
        assertEquals(1, reArmedAlerts.size)
        assertEquals(70, reArmedAlerts[0].thresholdPercent)
    }
}
