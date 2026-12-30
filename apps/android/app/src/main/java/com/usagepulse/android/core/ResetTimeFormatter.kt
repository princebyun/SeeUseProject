package com.usagepulse.android.core

import java.time.DayOfWeek
import java.time.Instant
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.temporal.ChronoUnit
import java.util.Locale

data class CountdownStrings(
    val compact: String,
    val withSuffix: String
)

data class StaleContext(
    val isStale: Boolean,
    val authStatus: AuthStatus,
    val authMethod: AuthMethod,
    val provider: ProviderType,
    val backoffUntil: String? = null,
    val errorMessage: String? = null,
    /** The user paused the account (UI_DATA_SPEC.md §7.4). */
    val isPaused: Boolean = false
) {
    /** True when the account/snapshot is stale AND [resetsAt] is strictly in the past (§3.4). */
    fun isPastReset(resetsAt: String?, nowEpochMs: Long): Boolean =
        isStale && ResetTimeFormatter.isResetPast(resetsAt, nowEpochMs)

    companion object {
        /**
         * Single factory for building [StaleContext] across dashboard cards, Glance widgets,
         * and the foreground status-bar notification (AU-7).
         */
        fun of(account: ProviderAccount, snapshot: AccountQuotaSnapshot?): StaleContext =
            StaleContext(
                isStale = !account.enabled ||
                    snapshot?.isStale == true ||
                    account.authStatus != AuthStatus.ACTIVE,
                authStatus = account.authStatus,
                authMethod = account.authMethod,
                provider = account.provider,
                backoffUntil = account.backoffUntil,
                errorMessage = snapshot?.errorMessage,
                isPaused = !account.enabled
            )

        /**
         * Maximum `usedPercent` across primary windows that are NOT stale-past-reset (§3.4 / AD-3).
         * Returns `null` when [snapshot] has no windows or every primary window's reset already passed.
         */
        fun effectivePeakUsedPercent(
            account: ProviderAccount,
            snapshot: AccountQuotaSnapshot?,
            nowEpochMs: Long
        ): Double? = mostCriticalWindow(account, snapshot, nowEpochMs)?.usedPercent

        /** The window behind [effectivePeakUsedPercent]; the first one when several are equal. */
        fun mostCriticalWindow(
            account: ProviderAccount,
            snapshot: AccountQuotaSnapshot?,
            nowEpochMs: Long
        ): QuotaWindow? {
            if (snapshot == null) return null
            val ctx = of(account, snapshot)
            return snapshot.windows
                .filter { it.windowKind.countsTowardPeak }
                .filterNot { ctx.isPastReset(it.resetsAt, nowEpochMs) }
                .maxByOrNull { it.usedPercent }
        }
    }
}

object ResetTimeFormatter {

    private fun dayOfWeekKo(dow: DayOfWeek): String = when (dow) {
        DayOfWeek.SUNDAY -> "일"
        DayOfWeek.MONDAY -> "월"
        DayOfWeek.TUESDAY -> "화"
        DayOfWeek.WEDNESDAY -> "수"
        DayOfWeek.THURSDAY -> "목"
        DayOfWeek.FRIDAY -> "금"
        DayOfWeek.SATURDAY -> "토"
    }

    private fun pad2(n: Int): String = String.format(Locale.US, "%02d", n)

    fun formatMeridiemKo(hour24: Int, minute: Int): String {
        val mm = pad2(minute)
        return when {
            hour24 == 0 -> "오전 12:$mm"
            hour24 < 12 -> "오전 $hour24:$mm"
            hour24 == 12 -> "오후 12:$mm"
            else -> "오후 ${hour24 - 12}:$mm"
        }
    }

    fun formatTime24(hour24: Int, minute: Int): String = "${pad2(hour24)}:${pad2(minute)}"

    fun formatDateWithDayKo(zdt: ZonedDateTime): String =
        "${pad2(zdt.monthValue)}/${pad2(zdt.dayOfMonth)}(${dayOfWeekKo(zdt.dayOfWeek)})"

    fun parseIsoInstant(iso: String?): Instant? {
        if (iso.isNullOrBlank()) return null
        return try {
            Instant.parse(iso)
        } catch (_: Exception) {
            try {
                OffsetDateTime.parse(iso).toInstant()
            } catch (_: Exception) {
                null
            }
        }
    }

    /**
     * Rounds a reset time to the nearest minute in UTC, or returns text that is not a timestamp
     * unchanged. The Claude API sends different sub-second digits for the same reset on every call,
     * so raw strings must never identify a cycle (UI_DATA_SPEC.md §8.0, T22.9).
     */
    fun normalizeResetIso(raw: String): String =
        parseIsoInstant(raw)?.plusSeconds(30)?.truncatedTo(ChronoUnit.MINUTES)?.toString() ?: raw

    fun formatCountdown(diffMs: Long): CountdownStrings {
        if (diffMs <= 0L) {
            return CountdownStrings(compact = "0m", withSuffix = "곧 리셋")
        }
        if (diffMs < 60_000L) {
            return CountdownStrings(compact = "<1m", withSuffix = "1m 미만 후")
        }
        val totalMinutes = diffMs / 60_000L
        val days = totalMinutes / 1440L
        val hours = (totalMinutes % 1440L) / 60L
        val minutes = totalMinutes % 60L

        val base = when {
            days >= 1L -> "${days}d ${hours}h"
            hours >= 1L -> "${hours}h ${minutes}m"
            else -> "${minutes}m"
        }
        return CountdownStrings(compact = base, withSuffix = "$base 후")
    }

    /**
     * Full reset string per shared/UI_DATA_SPEC.md Section 3.2:
     * - Same-day short-term: "오늘 오후 4:30 (1h 42m 후)"
     * - Next-day short-term: "내일 12/08(화) 오전 2:15 (4h 10m 후)"
     * - Weekly (7d) or >1d: "12/11(금) 오전 10:00 (3d 22h 후)"
     */
    fun formatResetFull(
        resetIso: String?,
        windowKind: WindowKind,
        nowEpochMs: Long = System.currentTimeMillis(),
        zoneId: ZoneId = ZoneId.systemDefault()
    ): String {
        val resetInstant = parseIsoInstant(resetIso) ?: return "리셋 시각 미정"
        val nowInstant = Instant.ofEpochMilli(nowEpochMs)

        val nowLocal = nowInstant.atZone(zoneId)
        val resetLocal = resetInstant.atZone(zoneId)
        val dayDiff = ChronoUnit.DAYS.between(nowLocal.toLocalDate(), resetLocal.toLocalDate())

        val meridiem = formatMeridiemKo(resetLocal.hour, resetLocal.minute)
        val dateWithDay = formatDateWithDayKo(resetLocal)
        val countdown = formatCountdown(resetInstant.toEpochMilli() - nowEpochMs)

        if (windowKind.isShortTerm) {
            if (dayDiff == 0L) {
                return "오늘 $meridiem (${countdown.withSuffix})"
            }
            if (dayDiff == 1L) {
                return "내일 $dateWithDay $meridiem (${countdown.withSuffix})"
            }
        }
        return "$dateWithDay $meridiem (${countdown.withSuffix})"
    }

    /**
     * Compact widget toggle string per shared/UI_DATA_SPEC.md Section 3.3:
     * - DATETIME: "오늘 16:30" (same-day short-term) or "12/11(금) 10:00" / "12/08(화) 02:15"
     * - COUNTDOWN: "3d 22h" / "1h 42m"
     */
    fun formatResetCompact(
        resetIso: String?,
        windowKind: WindowKind,
        mode: CompactResetMode,
        nowEpochMs: Long = System.currentTimeMillis(),
        zoneId: ZoneId = ZoneId.systemDefault()
    ): String {
        val resetInstant = parseIsoInstant(resetIso) ?: return "-"
        if (mode == CompactResetMode.COUNTDOWN) {
            return formatCountdown(resetInstant.toEpochMilli() - nowEpochMs).compact
        }

        val nowLocal = Instant.ofEpochMilli(nowEpochMs).atZone(zoneId)
        val resetLocal = resetInstant.atZone(zoneId)
        val dayDiff = ChronoUnit.DAYS.between(nowLocal.toLocalDate(), resetLocal.toLocalDate())
        val time24 = formatTime24(resetLocal.hour, resetLocal.minute)

        if (windowKind.isShortTerm && dayDiff == 0L) {
            return "오늘 $time24"
        }
        return "${formatDateWithDayKo(resetLocal)} $time24"
    }

    /**
     * Returns true when [resetIso] parses to an instant strictly earlier than [nowEpochMs].
     */
    fun isResetPast(resetIso: String?, nowEpochMs: Long = System.currentTimeMillis()): Boolean {
        val resetInstant = parseIsoInstant(resetIso) ?: return false
        return resetInstant.toEpochMilli() < nowEpochMs
    }

    /**
     * Concise local timestamp for staleness banners & retry notices:
     * - Same local day as [nowEpochMs]: "HH:MM" (e.g., "08:58")
     * - Different local day: "MM/DD HH:MM" (e.g., "12/08 14:00")
     */
    fun formatShortLocalTime(
        iso: String?,
        nowEpochMs: Long = System.currentTimeMillis(),
        zoneId: ZoneId = ZoneId.systemDefault()
    ): String? {
        val targetInstant = parseIsoInstant(iso) ?: return null
        val nowLocal = Instant.ofEpochMilli(nowEpochMs).atZone(zoneId)
        val targetLocal = targetInstant.atZone(zoneId)
        val time24 = formatTime24(targetLocal.hour, targetLocal.minute)
        return if (nowLocal.toLocalDate() == targetLocal.toLocalDate()) {
            time24
        } else {
            "${pad2(targetLocal.monthValue)}/${pad2(targetLocal.dayOfMonth)} $time24"
        }
    }

    /**
     * Cause-specific user action text for stale past-reset windows (UI_DATA_SPEC.md §3.4).
     */
    @Suppress("DEPRECATION")
    fun resolveStaleResetActionKo(
        ctx: StaleContext,
        nowEpochMs: Long = System.currentTimeMillis(),
        zoneId: ZoneId = ZoneId.systemDefault()
    ): String {
        if (ctx.isPaused) return "다시 시작하면 갱신됩니다"
        if (ctx.authStatus == AuthStatus.RATE_LIMITED) {
            val retryText = formatShortLocalTime(ctx.backoffUntil, nowEpochMs, zoneId)
            return if (retryText != null) "$retryText 자동 재시도" else "자동 재시도 대기"
        }
        if (ctx.authStatus == AuthStatus.AUTH_EXPIRED) {
            return if (ctx.authMethod == AuthMethod.OAUTH_PKCE) {
                "계정 삭제 필요"
            } else {
                "다시 로그인 필요"
            }
        }
        if (ctx.authStatus == AuthStatus.ACTIVE) {
            if (ctx.provider == ProviderType.CLAUDE && ctx.authMethod == AuthMethod.CLI_OAUTH) {
                return "Claude Code를 실행하면 갱신됩니다"
            }
            if (ctx.provider == ProviderType.GEMINI && ctx.authMethod == AuthMethod.ANTIGRAVITY_LOCAL) {
                return "Antigravity를 실행하면 갱신됩니다"
            }
            if (ctx.provider == ProviderType.GEMINI && ctx.authMethod == AuthMethod.CLI_OAUTH) {
                return "Gemini CLI를 실행하면 갱신됩니다"
            }
        }
        return "연결 확인 후 자동 재시도"
    }

    /**
     * Formats stale past-reset label per UI_DATA_SPEC.md §3.4 (parity with Windows).
     */
    fun formatStalePastResetLabel(
        ctx: StaleContext,
        nowEpochMs: Long = System.currentTimeMillis(),
        zoneId: ZoneId = ZoneId.systemDefault()
    ): String = "리셋 지남 · ${resolveStaleResetActionKo(ctx, nowEpochMs, zoneId)}"
}
