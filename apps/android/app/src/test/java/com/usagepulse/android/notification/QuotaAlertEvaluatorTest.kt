package com.usagepulse.android.notification

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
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

    @Test
    fun schedulesResetAlarmOnlyAtOrAbove70PercentAndSkipsStaleSnapshots() {
        val winBelow = QuotaWindow.fromUsed(
            windowId = "five_hour",
            label = "5h 세션 한도",
            shortLabel = "5h",
            windowKind = WindowKind.ROLLING_5H,
            usedPercent = 69.9,
            resetsAt = "2026-12-07T07:30:00Z"
        )
        val winAt70 = winBelow.copy(usedPercent = 70.0, remainingPercent = 30.0)
        val snapBelow = TestFixtures.sampleSnapshot(windows = listOf(winBelow))
        val snapAt70 = TestFixtures.sampleSnapshot(windows = listOf(winAt70))
        val snapStale = snapAt70.copy(isStale = true)

        assertFalse(QuotaAlertEvaluator.shouldScheduleResetAlarm(winBelow, snapBelow))
        assertTrue(QuotaAlertEvaluator.shouldScheduleResetAlarm(winAt70, snapAt70))
        assertFalse(QuotaAlertEvaluator.shouldScheduleResetAlarm(winAt70, snapStale))

        val acct = TestFixtures.sampleAccount()
        val nowMs = Instant.parse("2026-12-07T05:48:00Z").toEpochMilli()
        assertTrue(
            QuotaAlertEvaluator.evaluateAccountAlerts(acct, snapStale, nowMs) { false }.isEmpty()
        )
    }

    @Test
    fun restoresAlarmsOfLaterAndOfRecentlyMissedResets() {
        val account = TestFixtures.sampleAccount()
        val nowMs = Instant.parse("2026-12-10T12:00:00Z").toEpochMilli()
        val fired = mutableSetOf<String>()
        fun window(id: String, used: Double, resetsAt: String?, kind: WindowKind = WindowKind.WEEKLY_7D) =
            QuotaWindow.fromUsed(id, id, id, kind, used, resetsAt, modelTag = id)
        // Stale, as after a start without a network.
        val snapshot = TestFixtures.sampleSnapshot(
            isStale = true,
            windows = listOf(
                window("later", 72.0, "2026-12-10T15:00:00Z"),
                window("missed", 91.0, "2026-12-10T03:00:00Z"),
                window("day_old", 91.0, "2026-12-09T12:00:00Z"),
                window("too_old", 91.0, "2026-12-09T11:59:00Z"),
                window("low", 69.0, "2026-12-10T03:00:00Z"),
                window("extra", 95.0, null, WindowKind.MONTHLY_EXTRA)
            )
        )
        fun restored(from: AccountQuotaSnapshot = snapshot, enabled: Boolean = true) =
            QuotaAlertEvaluator
                .resetAlarmsToRestore(account.copy(enabled = enabled), from, nowMs) { it in fired }
                .map { it.windowId }

        assertEquals(listOf("later", "missed", "day_old"), restored())
        assertTrue(restored(enabled = false).isEmpty())

        // An announced reset is not announced again after the next start.
        fired += QuotaAlertManager.buildResetDedupKey("c-1", "missed", "2026-12-10T03:00:00Z")
        assertEquals(listOf("later", "day_old"), restored())

        // While the weekly limit is used up, a 5h reset does not help the user.
        val weeklyUsedUp = snapshot.copy(
            windows = listOf(
                window("five_hour", 90.0, "2026-12-10T10:00:00Z", WindowKind.ROLLING_5H),
                window("seven_day", 100.0, "2026-12-12T10:00:00Z")
            )
        )
        assertEquals(listOf("seven_day"), restored(from = weeklyUsedUp))
    }

    @Test
    fun suppresses5hThresholdAndResetAlertsWhenAccountWeeklyCapIs100Percent() {
        val acct = TestFixtures.sampleAccount(accountId = "c-1", alias = "Personal")
        val nowMs = Instant.parse("2026-12-07T05:48:00Z").toEpochMilli()
        val win5h = QuotaWindow.fromUsed(
            windowId = "five_hour",
            label = "5h 세션 한도",
            shortLabel = "5h",
            windowKind = WindowKind.ROLLING_5H,
            usedPercent = 88.0,
            resetsAt = "2026-12-07T07:30:00Z"
        )
        val win7dFull = QuotaWindow.fromUsed(
            windowId = "seven_day",
            label = "7d 주간 전체",
            shortLabel = "7d",
            windowKind = WindowKind.WEEKLY_7D,
            usedPercent = 100.0,
            resetsAt = "2026-12-11T01:00:00Z"
        )
        val snapFull7d = TestFixtures.sampleSnapshot(
            accountId = "c-1",
            windows = listOf(win5h, win7dFull)
        )

        // 5h threshold alert suppressed while 7d is at 100%; 7d itself still fires 85% alert.
        val alerts = QuotaAlertEvaluator.evaluateAccountAlerts(acct, snapFull7d, nowMs) { false }
        assertEquals(1, alerts.size)
        assertTrue(alerts[0].dedupKey.contains("seven_day"))
        assertEquals(85, alerts[0].thresholdPercent)

        // 5h reset alarm scheduling & delivery suppressed; 7d reset alarm still allowed.
        assertFalse(QuotaAlertEvaluator.shouldScheduleResetAlarm(win5h, snapFull7d))
        assertTrue(QuotaAlertEvaluator.shouldScheduleResetAlarm(win7dFull, snapFull7d))

        val settingsOn = AndroidAppSettings(resetCompletedAlertsEnabled = true)
        assertFalse(
            QuotaResetReceiver.shouldDeliverResetAlert(
                accountId = "c-1",
                accounts = listOf(acct),
                settings = settingsOn,
                windowKind = WindowKind.ROLLING_5H,
                snapshot = snapFull7d
            )
        )
        assertTrue(
            QuotaResetReceiver.shouldDeliverResetAlert(
                accountId = "c-1",
                accounts = listOf(acct),
                settings = settingsOn,
                windowKind = WindowKind.WEEKLY_7D,
                snapshot = snapFull7d
            )
        )

        // Legacy dedup key infers ROLLING_5H cleanly.
        assertEquals(
            WindowKind.ROLLING_5H,
            QuotaResetReceiver.resolveWindowKind(
                null,
                QuotaAlertManager.buildResetDedupKey("c-1", "five_hour", "2026-12-07T07:30:00Z")
            )
        )

        // Model-specific weekly sub-cap (Opus 100%) must NOT suppress 5h alerts.
        val winOpusFull = QuotaWindow.fromUsed(
            windowId = "seven_day_opus",
            label = "7d Opus",
            shortLabel = "Opus",
            windowKind = WindowKind.WEEKLY_7D,
            usedPercent = 100.0,
            resetsAt = "2026-12-11T01:00:00Z",
            modelTag = "Opus"
        )
        val snapOpusOnly = TestFixtures.sampleSnapshot(
            accountId = "c-1",
            windows = listOf(win5h, winOpusFull)
        )
        assertFalse(QuotaAlertEvaluator.isWeeklyCapExhausted(snapOpusOnly))
        assertTrue(QuotaAlertEvaluator.shouldScheduleResetAlarm(win5h, snapOpusOnly))
        val opusAlerts = QuotaAlertEvaluator.evaluateAccountAlerts(acct, snapOpusOnly, nowMs) { false }
        assertEquals(2, opusAlerts.size)
    }

    @Test
    fun authExpiryAlertFiresOnceForWebSessionRearmsOnActiveAndIgnoresOtherMethods() {
        val fired = mutableSetOf<String>()
        val expiredWeb = TestFixtures.sampleAccount(
            accountId = "c-web",
            alias = "Personal",
            authStatus = AuthStatus.AUTH_EXPIRED
        ).copy(authMethod = AuthMethod.WEB_SESSION)
        val disabledWeb = expiredWeb.copy(accountId = "c-off", enabled = false)
        val legacyPkce = expiredWeb.copy(accountId = "g-pkce", authMethod = AuthMethod.OAUTH_PKCE)
        val cliOauth = expiredWeb.copy(accountId = "c-cli", authMethod = AuthMethod.CLI_OAUTH)

        // Ignored methods and disabled accounts never emit.
        assertNull(
            QuotaAlertEvaluator.evaluateAuthExpiryAlert(disabledWeb, { it in fired }, { fired.remove(it) })
        )
        assertNull(
            QuotaAlertEvaluator.evaluateAuthExpiryAlert(legacyPkce, { it in fired }, { fired.remove(it) })
        )
        assertNull(
            QuotaAlertEvaluator.evaluateAuthExpiryAlert(cliOauth, { it in fired }, { fired.remove(it) })
        )

        // First expiration for enabled WEB_SESSION fires once.
        val first = QuotaAlertEvaluator.evaluateAuthExpiryAlert(
            expiredWeb,
            hasAlertFired = { it in fired },
            clearAlertFired = { fired.remove(it) }
        )
        assertEquals("auth_expired:c-web", first?.dedupKey)
        assertTrue(first!!.title.contains("[인증 만료] Personal (Claude)"))
        fired += first.dedupKey

        // Subsequent poll while still expired does not repeat.
        assertNull(
            QuotaAlertEvaluator.evaluateAuthExpiryAlert(expiredWeb, { it in fired }, { fired.remove(it) })
        )

        // Returning to ACTIVE clears dedup marker and re-arms.
        val recovered = expiredWeb.copy(authStatus = AuthStatus.ACTIVE)
        assertNull(
            QuotaAlertEvaluator.evaluateAuthExpiryAlert(recovered, { it in fired }, { fired.remove(it) })
        )
        assertFalse("auth_expired:c-web" in fired)

        // Second expiration fires again.
        val second = QuotaAlertEvaluator.evaluateAuthExpiryAlert(
            expiredWeb,
            hasAlertFired = { it in fired },
            clearAlertFired = { fired.remove(it) }
        )
        assertEquals("auth_expired:c-web", second?.dedupKey)
    }

    @Test
    fun alertIsRecordedOnlyAfterItWasReallyPosted() {
        val store = TestFixtures.createStore().store
        val key = "c-1:five_hour:ts:70"

        // Notifications are off: nothing is recorded, so the alert is still due.
        assertFalse(store.fireAlertOnce(key) { false })
        assertFalse(store.hasAlertFired(key))
        // A crash while posting does not swallow the alert either.
        val failed = runCatching { store.fireAlertOnce(key) { error("notify failed") } }
        assertTrue(failed.isFailure)
        assertFalse(store.hasAlertFired(key))

        // Once allowed it is posted exactly once.
        var posts = 0
        assertTrue(store.fireAlertOnce(key) { posts++; true })
        assertFalse(store.fireAlertOnce(key) { posts++; true })
        assertEquals(1, posts)
    }

    @Test
    fun notificationAccessDistinguishesAppAndChannelBlocks() {
        val none = android.app.NotificationManager.IMPORTANCE_NONE
        val high = android.app.NotificationManager.IMPORTANCE_HIGH
        assertEquals(NotificationAccess.ALLOWED, NotificationAccess.resolve(true, high))
        assertEquals(NotificationAccess.ALLOWED, NotificationAccess.resolve(true, null))
        assertEquals(NotificationAccess.ALERTS_BLOCKED, NotificationAccess.resolve(true, none))
        assertEquals(NotificationAccess.APP_BLOCKED, NotificationAccess.resolve(false, high))
        assertNull(NotificationAccess.ALLOWED.messageKo)
    }

    @Test
    fun subSecondResetTimeJitterIsOneCycle() {
        val fired = mutableSetOf<String>()
        val acct = TestFixtures.sampleAccount(accountId = "c-1")
        val nowMs = Instant.parse("2026-12-10T03:00:00Z").toEpochMilli()
        fun poll(resetsAt: String): Int {
            val snap = TestFixtures.sampleSnapshot(
                windows = listOf(
                    QuotaWindow.fromUsed(
                        "seven_day", "7d 주간 전체", "7d", WindowKind.WEEKLY_7D, 76.0, resetsAt
                    )
                )
            )
            val alerts = QuotaAlertEvaluator.evaluateAccountAlerts(acct, snap, nowMs) { it in fired }
            fired += alerts.map { it.dedupKey }
            return alerts.size
        }
        assertEquals(1, poll("2026-12-14T15:00:00.147237+00:00"))
        assertEquals(0, poll("2026-12-14T15:00:00.183375+00:00"))
        assertEquals(0, poll("2026-12-14T14:59:59.943648+00:00"))
        assertEquals(1, poll("2026-12-21T15:00:00.020000+00:00"))

        // Alarms scheduled by an older version for one reset all map to the same key.
        val keys = listOf("2026-12-14T15:00:00.147237+00:00", "2026-12-14T14:59:59.943648+00:00")
            .map { AlertKeys.normalize("reset_done:c-1:seven_day:$it") }
        assertEquals(1, keys.toSet().size)
        assertEquals(
            QuotaAlertManager.buildResetDedupKey("c-1", "seven_day", "2026-12-14T15:00:00Z"),
            keys.first()
        )
    }

    @Test
    fun extraUsageWithoutResetTimeRearmsAfterFallingBelow70() {
        val fired = mutableSetOf<String>()
        val acct = TestFixtures.sampleAccount(accountId = "c-1")
        fun poll(used: Double): Int {
            val snap = TestFixtures.sampleSnapshot(
                windows = listOf(
                    QuotaWindow.fromUsed(
                        "extra_usage", "추가 사용량 (Extra)", "Extra", WindowKind.MONTHLY_EXTRA, used, null
                    )
                )
            )
            fired -= QuotaAlertEvaluator.alertKeysToRearm(acct, snap).toSet()
            val alerts = QuotaAlertEvaluator.evaluateAccountAlerts(acct, snap, 0L) { it in fired }
            alerts.forEach { alert ->
                fired += alert.dedupKey
                alert.alsoSuppressKey?.let { fired += it }
            }
            return alerts.size
        }
        assertEquals(1, poll(72.0))
        assertEquals(1, poll(90.0))
        assertEquals(0, poll(75.0))
        // Next month: usage starts over, so the same thresholds are announced again.
        assertEquals(0, poll(3.0))
        assertEquals(1, poll(71.0))
        assertEquals(1, poll(86.0))
    }
}
