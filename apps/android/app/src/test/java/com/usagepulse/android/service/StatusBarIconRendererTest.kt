package com.usagepulse.android.service

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.StaleContext
import com.usagepulse.android.core.WindowKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant
import java.time.ZoneId

class StatusBarIconRendererTest {

    @Test
    fun formatsStatusBarNumberAccordingToUsedOrRemainingMode() {
        assertEquals("--", StatusBarIconRenderer.computeDisplayNumberText(null, QuotaDisplayMode.USED))
        assertEquals("--", StatusBarIconRenderer.computeDisplayNumberText(Double.NaN, QuotaDisplayMode.USED))
        assertEquals("--", StatusBarIconRenderer.computeDisplayNumberText(Double.POSITIVE_INFINITY, QuotaDisplayMode.REMAINING))
        assertEquals("74", StatusBarIconRenderer.computeDisplayNumberText(73.6, QuotaDisplayMode.USED))
        assertEquals("26", StatusBarIconRenderer.computeDisplayNumberText(73.6, QuotaDisplayMode.REMAINING))
        assertEquals("100", StatusBarIconRenderer.computeDisplayNumberText(100.0, QuotaDisplayMode.USED))
    }

    @Test
    fun foregroundNotificationHonorsStalePastResetAndExcludesObsoletePeak() {
        val kst = ZoneId.of("Asia/Seoul")
        val nowMs = Instant.parse("2026-12-10T01:00:00Z").toEpochMilli() // 10:00 KST
        val acct = TestFixtures.sampleAccount(
            accountId = "c-1",
            alias = "Personal",
            authStatus = AuthStatus.RATE_LIMITED
        ).copy(backoffUntil = "2026-12-10T01:30:00Z") // 10:30 KST

        val past5h = QuotaWindow.fromUsed(
            windowId = "five_hour",
            label = "5h 세션 한도",
            shortLabel = "5h",
            windowKind = WindowKind.ROLLING_5H,
            usedPercent = 94.0,
            resetsAt = "2026-12-09T23:00:00Z" // Past while stale!
        )
        val future7d = QuotaWindow.fromUsed(
            windowId = "seven_day",
            label = "7d 주간 전체",
            shortLabel = "7d",
            windowKind = WindowKind.WEEKLY_7D,
            usedPercent = 42.0,
            resetsAt = "2026-12-14T01:00:00Z" // Future
        )
        val snap = AccountQuotaSnapshot(
            accountId = "c-1",
            provider = ProviderType.CLAUDE,
            fetchedAt = "2026-12-09T20:00:00Z",
            windows = listOf(past5h, future7d),
            peakUsedPercent = 94.0,
            isStale = true
        )

        val ctx = StaleContext.of(acct, snap)
        assertTrue(ctx.isPastReset(past5h.resetsAt, nowMs))
        assertFalse(ctx.isPastReset(future7d.resetsAt, nowMs))

        // Expanded notification line must show "마지막 94% · 리셋 지남 · 10:30 자동 재시도", never "곧 리셋" (AD-3).
        val pastLine = QuotaForegroundService.formatExpandedWindowLine(
            acct, snap, past5h, QuotaDisplayMode.USED, nowMs, kst
        )
        assertEquals("Personal 5h: 마지막 94% · 리셋 지남 · 10:30 자동 재시도", pastLine)
        assertFalse(pastLine.contains("곧 리셋"))

        // Effective peak excludes obsolete 94% 5h window -> 42%.
        assertEquals(
            42.0,
            QuotaForegroundService.computeEffectivePeakUsed(listOf(acct), mapOf("c-1" to snap), nowMs)!!,
            0.001
        )

        // When every window has passed reset while stale -> peak is null ("--").
        val allPastSnap = snap.copy(windows = listOf(past5h))
        assertNull(
            QuotaForegroundService.computeEffectivePeakUsed(listOf(acct), mapOf("c-1" to allPastSnap), nowMs)
        )
    }

    @Test
    fun expiredAccountIsNeverShownAsALivePercentage() {
        val nowMs = Instant.parse("2026-12-10T01:00:00Z").toEpochMilli()
        val snap = TestFixtures.sampleSnapshot(
            fetchedAt = "2026-12-10T00:59:00Z",
            windows = listOf(
                QuotaWindow.fromUsed(
                    "five_hour", "5h", "5h", WindowKind.ROLLING_5H, 72.0, "2026-12-10T03:00:00Z"
                )
            )
        )
        val snaps = mapOf("c-1" to snap, "c-2" to snap.copy(accountId = "c-2"))
        val live = TestFixtures.sampleAccount(accountId = "c-1", alias = "Personal")
        val expired = TestFixtures.sampleAccount(
            accountId = "c-2", alias = "Work", authStatus = AuthStatus.AUTH_EXPIRED
        )
        fun title(vararg accounts: com.usagepulse.android.core.ProviderAccount) =
            QuotaForegroundService.buildSummaryTitle(
                accounts.toList(), snaps, QuotaDisplayMode.USED, nowMs
            )

        assertEquals("Claude 실시간 한도 · 72% 사용 (주의)", title(live))
        assertEquals("Claude 실시간 한도 — 로그인 필요", title(expired))
        assertEquals("Claude 실시간 한도 · 72% 사용 (주의) · Work 로그인 필요", title(live, expired))
        assertNull(QuotaForegroundService.computeEffectivePeakUsed(listOf(expired), snaps, nowMs))
        assertTrue(
            QuotaForegroundService.formatExpandedWindowLine(
                expired, snaps.getValue("c-2"), snap.windows[0], QuotaDisplayMode.USED, nowMs
            ).startsWith("Work 5h: 마지막 72% · 로그인 필요 · ")
        )
    }
}
