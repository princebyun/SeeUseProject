package com.usagepulse.android.core

import java.time.ZoneId

/**
 * Last refreshed display per shared/UI_DATA_SPEC.md §7.1 (Phase 13, parity with Windows
 * `formatLastRefreshed`): lets users see that background refresh is running.
 */
object RefreshStatusFormatter {

    /**
     * Returns [snapshot]'s `fetchedAt` only when a fetch actually succeeded (`UI_DATA_SPEC.md` §7.1,
     * AD-13 / AU-6), suppressing never-succeeded `staleEmpty` snapshots.
     */
    fun effectiveFetchedAt(snapshot: AccountQuotaSnapshot?): String? =
        snapshot?.takeIf { it.hasSuccessfulFetch() }?.fetchedAt

    /**
     * `"마지막 갱신 14:32"` (same local day) / `"마지막 갱신 12/08 23:50"` (other day),
     * or `null` when [fetchedAt] is missing or unparseable.
     */
    fun formatLastRefreshed(
        fetchedAt: String?,
        nowEpochMs: Long = System.currentTimeMillis(),
        zoneId: ZoneId = ZoneId.systemDefault()
    ): String? = ResetTimeFormatter.formatShortLocalTime(fetchedAt, nowEpochMs, zoneId)
        ?.let { "마지막 갱신 $it" }

    /**
     * Most recent successful `fetchedAt` (epoch ms) across enabled accounts, used as the
     * foreground notification `when` timestamp; `null` when nothing has been fetched yet.
     */
    fun latestFetchedAtMs(
        accounts: List<ProviderAccount>,
        snapshots: Map<String, AccountQuotaSnapshot>
    ): Long? = accounts
        .asSequence()
        .filter { it.enabled }
        .mapNotNull { snapshots[it.accountId] }
        .filter { it.hasSuccessfulFetch() }
        .mapNotNull { ResetTimeFormatter.parseIsoInstant(it.fetchedAt)?.toEpochMilli() }
        .maxOrNull()
}
