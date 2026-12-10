package com.usagepulse.android.notification

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.WindowKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

class QuotaAlertEvaluatorTest {

    @Test
    fun emits70And85ThresholdAlertsOncePerResetCycleAndReArmsOnNextCycle() {
        val fired = mutableSetOf<String>()
        val acct = TestFixtures.sampleAccount(accountId = "c-1", alias = "Personal")
        val nowMs = Instant.parse("2026-12-07T05:48:00Z").toEpochMilli()

        // 1. At 72% -> fires 70% warning once
        val snap72 = AccountQuotaSnapshot(
            accountId = "c-1",
            provider = ProviderType.CLAUDE,
            fetchedAt = "2026-12-07T05:48:00Z",
            peakUsedPercent = 72.0,
            windows = listOf(
                QuotaWindow.fromUsed(
                    windowId = "five_hour",
                    label = "5h 세션 한도",
                    shortLabel = "5h",
                    windowKind = WindowKind.ROLLING_5H,
                    usedPercent = 72.0,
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

    @Test
    fun resetReceiverSkipsDeletedOrDisabledAccountsAndParsesLegacyDedupKey() {
        val enabledAcct = TestFixtures.sampleAccount(accountId = "acct-active", enabled = true)
        val disabledAcct = TestFixtures.sampleAccount(accountId = "acct-off", enabled = false)
        val accounts = listOf(enabledAcct, disabledAcct)
        val settingsOn = AndroidAppSettings(resetCompletedAlertsEnabled = true)
        val settingsOff = AndroidAppSettings(resetCompletedAlertsEnabled = false)

        // Explicit accountId wins; legacy dedupKey falls back to segment 1.
        assertEquals(
            "acct-active",
            QuotaResetReceiver.resolveAccountId("acct-active", "reset_done:other:five_hour:ts")
        )
        assertEquals(
            "acct-active",
            QuotaResetReceiver.resolveAccountId(
                null,
                QuotaAlertManager.buildResetDedupKey("acct-active", "five_hour", "2026-12-10T10:00:00Z")
            )
        )
        assertNull(QuotaResetReceiver.resolveAccountId(null, "malformed"))

        // Delivery guard: only active enabled accounts with alerts enabled pass (AD-11).
        assertTrue(QuotaResetReceiver.shouldDeliverResetAlert("acct-active", accounts, settingsOn))
        assertFalse(QuotaResetReceiver.shouldDeliverResetAlert("acct-active", accounts, settingsOff))
        assertFalse(QuotaResetReceiver.shouldDeliverResetAlert("acct-off", accounts, settingsOn))
        assertFalse(QuotaResetReceiver.shouldDeliverResetAlert("acct-deleted", accounts, settingsOn))
        assertFalse(QuotaResetReceiver.shouldDeliverResetAlert(null, accounts, settingsOn))
    }
}
