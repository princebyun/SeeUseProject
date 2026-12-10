package com.usagepulse.android.core

import com.usagepulse.android.TestFixtures
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.Instant
import java.time.ZoneId

/** UI_DATA_SPEC.md §7.1 parity vectors (same as Windows `formatLastRefreshed` Vitest cases). */
class RefreshStatusFormatterTest {

    private val kst: ZoneId = ZoneId.of("Asia/Seoul")
    private val nowMs = Instant.parse("2026-12-07T05:48:00Z").toEpochMilli() // 14:48 KST

    @Test
    fun formatsLastRefreshedSameDayAndOtherDay() {
        assertEquals(
            "마지막 갱신 14:32",
            RefreshStatusFormatter.formatLastRefreshed("2026-12-07T05:32:10Z", nowMs, kst)
        )
        assertEquals(
            "마지막 갱신 12/06 23:50",
            RefreshStatusFormatter.formatLastRefreshed("2026-12-06T14:50:00Z", nowMs, kst)
        )
        // `+00:00` offsets parse on every API level (B11 parity).
        assertEquals(
            "마지막 갱신 14:32",
            RefreshStatusFormatter.formatLastRefreshed("2026-12-07T05:32:10+00:00", nowMs, kst)
        )
        assertNull(RefreshStatusFormatter.formatLastRefreshed(null, nowMs, kst))
        assertNull(RefreshStatusFormatter.formatLastRefreshed("not-a-date", nowMs, kst))
    }

    @Test
    fun latestFetchedAtUsesNewestEnabledAccountSnapshot() {
        val a = TestFixtures.sampleAccount(accountId = "a", alias = "A")
        val b = TestFixtures.sampleAccount(accountId = "b", alias = "B")
        val disabled = TestFixtures.sampleAccount(accountId = "c", alias = "C").copy(enabled = false)
        val accounts = listOf(a, b, disabled)

        assertNull(RefreshStatusFormatter.latestFetchedAtMs(accounts, emptyMap()))

        fun snap(id: String, at: String) = AccountQuotaSnapshot(
            accountId = id,
            provider = ProviderType.CLAUDE,
            fetchedAt = at,
            windows = emptyList(),
            peakUsedPercent = 0.0
        )
        val snapshots = mapOf(
            "a" to snap("a", "2026-12-07T05:30:00Z"),
            "b" to snap("b", "2026-12-07T05:47:00+00:00"),
            "c" to snap("c", "2026-12-07T05:59:00Z") // disabled: ignored
        )
        assertEquals(
            Instant.parse("2026-12-07T05:47:00Z").toEpochMilli(),
            RefreshStatusFormatter.latestFetchedAtMs(accounts, snapshots)
        )

        // Never-succeeded staleEmpty snapshots (empty or legacy stamped) must be excluded (AD-13 / AU-6).
        val staleEmpty = AccountQuotaSnapshot.staleEmpty("a", ProviderType.CLAUDE, "network error")
        assertEquals("", staleEmpty.fetchedAt)
        assertNull(RefreshStatusFormatter.effectiveFetchedAt(staleEmpty))
        assertNull(RefreshStatusFormatter.formatLastRefreshed(staleEmpty.fetchedAt, nowMs, kst))
        assertNull(RefreshStatusFormatter.latestFetchedAtMs(listOf(a), mapOf("a" to staleEmpty)))

        val legacyStamped = staleEmpty.copy(fetchedAt = "2026-12-07T05:47:00Z")
        assertNull(RefreshStatusFormatter.effectiveFetchedAt(legacyStamped))
        assertNull(RefreshStatusFormatter.latestFetchedAtMs(listOf(a), mapOf("a" to legacyStamped)))
    }
}
