package com.usagepulse.android.widget

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.CompactResetMode
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.StatusBarHeaderMode
import com.usagepulse.android.core.ThresholdLevel
import com.usagepulse.android.core.WindowKind
import com.usagepulse.android.data.ClaudeQuotaClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

class WidgetComponentsTest {

    @Test
    fun `buildWidgetWindowRows formats fresh and stale past-reset rows consistently for widgets`() {
        val nowMs = Instant.parse("2026-12-09T05:00:00Z").toEpochMilli()
        val account = TestFixtures.sampleAccount(
            accountId = "acct-1",
            authStatus = AuthStatus.RATE_LIMITED
        )
        val snapshot = AccountQuotaSnapshot(
            accountId = "acct-1",
            provider = ProviderType.CLAUDE,
            fetchedAt = "2026-12-08T12:00:00Z",
            peakUsedPercent = 72.0,
            isStale = true,
            windows = listOf(
                QuotaWindow.fromUsed(
                    windowId = "five_hour",
                    label = "5h 세션 한도",
                    shortLabel = "5h",
                    windowKind = WindowKind.ROLLING_5H,
                    usedPercent = 50.0,
                    resetsAt = "2026-12-08T18:00:00Z" // Past!
                ),
                QuotaWindow.fromUsed(
                    windowId = "seven_day",
                    label = "7d 주간 전체",
                    shortLabel = "7d",
                    windowKind = WindowKind.WEEKLY_7D,
                    usedPercent = 72.0,
                    resetsAt = "2026-12-12T05:00:00Z" // Future!
                )
            )
        )
        val settings = AndroidAppSettings(
            quotaDisplayMode = QuotaDisplayMode.USED,
            compactResetMode = CompactResetMode.COUNTDOWN
        )

        val rows = buildWidgetWindowRows(account, snapshot, settings, nowMs, maxRows = 2)
        assertEquals(2, rows.size)

        // Past reset while stale -> "리셋 지남" + "마지막 50%"
        assertTrue(rows[0].isStalePast)
        assertEquals("리셋 지남", rows[0].resetLabel)
        assertEquals("50%", rows[0].formattedPercent)
        assertEquals("마지막 50%", rows[0].detailedPercentText)

        // Future reset -> countdown "3d 0h"; fetched 17h ago -> "마지막 72%" + cause (T22.1)
        assertFalse(rows[1].isStalePast)
        assertEquals("3d 0h", rows[1].resetLabel)
        assertEquals("72%", rows[1].formattedPercent)
        assertEquals("요청 제한", rows[1].notice)
        assertEquals("마지막 72%", rows[1].detailedPercentText)
        assertEquals(ThresholdLevel.WARNING, rows[1].threshold)
    }

    @Test
    fun `expired account rows are dimmed and ask for a login instead of looking live`() {
        val nowMs = Instant.parse("2026-12-09T05:00:00Z").toEpochMilli()
        val snapshot = TestFixtures.sampleSnapshot(
            fetchedAt = "2026-12-09T04:58:00Z",
            windows = listOf(
                QuotaWindow.fromUsed(
                    "five_hour", "5h 세션 한도", "5h", WindowKind.ROLLING_5H, 88.0, "2026-12-09T08:00:00Z"
                )
            )
        )
        fun row(status: AuthStatus) = buildWidgetWindowRows(
            account = TestFixtures.sampleAccount(authStatus = status),
            snapshot = snapshot,
            settings = AndroidAppSettings(compactResetMode = CompactResetMode.COUNTDOWN),
            nowMs = nowMs,
            maxRows = 1
        ).single()

        val live = row(AuthStatus.ACTIVE)
        assertFalse(live.isOutdated)
        assertEquals("3h 0m", live.compactStatusLabel)

        val expired = row(AuthStatus.AUTH_EXPIRED)
        assertTrue(expired.isOutdated)
        assertFalse(expired.isStalePast)
        assertEquals("로그인 필요", expired.compactStatusLabel)
        assertEquals("마지막 88%", expired.detailedPercentText)
        assertEquals("3h 0m", expired.resetLabel)
    }

    @Test
    fun `widgets never hide the limit that is reached first`() {
        val nowMs = Instant.parse("2026-12-09T05:00:00Z").toEpochMilli()
        fun window(id: String, kind: WindowKind, used: Double, resetsAt: String = "2026-12-12T05:00:00Z") =
            QuotaWindow.fromUsed(id, id, id, kind, used, resetsAt)
        val windows = listOf(
            window("5h", WindowKind.ROLLING_5H, 20.0),
            window("7d", WindowKind.WEEKLY_7D, 60.0),
            window("opus", WindowKind.WEEKLY_7D, 91.0),
            window("extra", WindowKind.MONTHLY_EXTRA, 99.0)
        )
        val account = TestFixtures.sampleAccount()
        fun shown(snapshot: AccountQuotaSnapshot?, maxRows: Int) =
            buildWidgetWindowRows(account, snapshot, AndroidAppSettings(), nowMs, maxRows)
                .map { it.shortLabel }

        val snapshot = TestFixtures.sampleSnapshot(windows = windows)
        assertEquals(listOf("opus"), shown(snapshot, 1))
        assertEquals(listOf("5h", "opus"), shown(snapshot, 2))
        assertEquals(listOf("5h", "7d"), shown(snapshot.copy(windows = windows.take(2)), 2))
        assertEquals(emptyList<String>(), shown(null, 1))

        // A value from before the reset no longer counts; without a current one the first is shown.
        val past = "2026-12-09T04:00:00Z"
        val stale = snapshot.copy(isStale = true, windows = listOf(
            window("5h", WindowKind.ROLLING_5H, 95.0, past),
            window("7d", WindowKind.WEEKLY_7D, 60.0)
        ))
        assertEquals(listOf("7d"), shown(stale, 1))
        assertEquals(listOf("5h"), shown(stale.copy(windows = stale.windows.take(1)), 1))
    }

    @Test
    fun `compact widget shows the accounts closest to a limit in list order`() {
        val nowMs = Instant.parse("2026-12-09T05:00:00Z").toEpochMilli()
        val used = mapOf("a" to 30.0, "b" to null, "c" to 80.0, "d" to 95.0)
        val state = WidgetState.fromValues(
            accounts = used.keys.map { TestFixtures.sampleAccount(accountId = it) },
            snapshots = used.mapNotNull { (id, percent) ->
                percent?.let {
                    id to TestFixtures.sampleSnapshot(
                        accountId = id,
                        windows = listOf(
                            QuotaWindow.fromUsed("w", "w", "w", WindowKind.ROLLING_5H, it, null)
                        )
                    )
                }
            }.toMap(),
            settings = AndroidAppSettings(),
            nowMs = nowMs
        )
        fun shown(max: Int) = state.mostCriticalAccounts(max).map { it.accountId }
        assertEquals(listOf("c", "d"), shown(2))
        assertEquals(listOf("a", "c", "d"), shown(3))
        assertEquals(listOf("a", "b", "c", "d"), shown(9))
    }

    @Test
    fun `AndroidAppSettings normalized enforces 60s floor and SINGLE_PEAK while CompactResetMode toggles`() {
        @Suppress("DEPRECATION")
        val raw = AndroidAppSettings(
            pollingIntervalSeconds = 10L,
            statusBarMode = StatusBarHeaderMode.DUAL_CLAUDE_GEMINI
        )
        val norm = raw.normalized()
        assertEquals(AndroidAppSettings.MIN_POLLING_INTERVAL_SECONDS, norm.pollingIntervalSeconds)
        assertEquals(60_000L, norm.pollingIntervalMs)
        assertEquals(StatusBarHeaderMode.SINGLE_PEAK, norm.statusBarMode)

        assertEquals(CompactResetMode.COUNTDOWN, CompactResetMode.DATETIME.toggled())
        assertEquals(CompactResetMode.DATETIME, CompactResetMode.COUNTDOWN.toggled())
    }

    @Test
    fun `markAlertFiredIfNew fires once and MonthlyExtra is excluded from peak`() {
        val (_, _, store) = TestFixtures.createStore()
        assertTrue(store.markAlertFiredIfNew("acct:5h:ts:70"))
        assertFalse(store.markAlertFiredIfNew("acct:5h:ts:70"))
        assertTrue(store.hasAlertFired("acct:5h:ts:70"))

        val json = """
            {
              "five_hour": { "utilization": 40.0, "resets_at": "2026-12-09T10:00:00+00:00" },
              "extra_usage": { "is_enabled": true, "monthly_limit": 5000, "used_credits": 4750, "utilization": 95.0 }
            }
        """.trimIndent()
        val snap = ClaudeQuotaClient.parseUsageResponse("acct-1", json, "2026-12-09T05:00:00Z")
        assertEquals(2, snap.windows.size)
        assertEquals(40.0, snap.peakUsedPercent, 0.001)
    }

    @Test
    fun `WidgetState fromValues filters disabled accounts and mirrors live store flows`() {
        val (_, _, store) = TestFixtures.createStore()
        val enabledAcct = TestFixtures.sampleAccount(accountId = "a-on", alias = "Personal", enabled = true)
        val disabledAcct = TestFixtures.sampleAccount(accountId = "a-off", alias = "Work", enabled = false)
        store.upsertAccountMetadata(enabledAcct)
        store.upsertAccountMetadata(disabledAcct)
        val snap = TestFixtures.sampleSnapshot(accountId = "a-on", peakUsedPercent = 55.0)
        store.saveSnapshot(snap)

        val state1 = WidgetState.fromValues(
            accounts = store.accountsFlow.value,
            snapshots = store.snapshotsFlow.value,
            settings = store.settingsFlow.value,
            nowMs = 1_700_000_000_000L
        )
        assertEquals(listOf("a-on"), state1.accounts.map { it.accountId })
        assertEquals(55.0, state1.snapshots["a-on"]?.peakUsedPercent ?: 0.0, 0.001)
        assertEquals(CompactResetMode.DATETIME, state1.settings.compactResetMode)

        // Updating settings / snapshots updates the reactive StateFlows immediately.
        store.updateSettings(store.settingsFlow.value.copy(compactResetMode = CompactResetMode.COUNTDOWN))
        val state2 = WidgetState.fromValues(
            accounts = store.accountsFlow.value,
            snapshots = store.snapshotsFlow.value,
            settings = store.settingsFlow.value,
            nowMs = 1_700_000_010_000L
        )
        assertEquals(CompactResetMode.COUNTDOWN, state2.settings.compactResetMode)

        // An empty widget says whether accounts are missing or only paused (§7.4).
        assertEquals("no account", state2.copy(accounts = emptyList()).emptyText("no account"))
        val allPaused = WidgetState.fromValues(listOf(disabledAcct), emptyMap(), state2.settings)
        assertEquals("모든 계정이 일시 중지되었습니다", allPaused.emptyText("no account"))
    }
}
