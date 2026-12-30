package com.usagepulse.android.core

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

const val DEFAULT_ACCOUNT_ALIAS = "Personal"
const val DEFAULT_CLAUDE_PLAN_PLACEHOLDER = "Claude Pro / Max"

@Serializable
enum class ProviderType {
    @SerialName("claude") CLAUDE,
    @Deprecated("Android is Claude-only; retained for legacy deserialization compatibility")
    @SerialName("gemini") GEMINI;

    val displayTitle: String
        get() = when (this) {
            CLAUDE -> "Claude"
            @Suppress("DEPRECATION")
            GEMINI -> "Gemini"
        }
}

@Serializable
enum class AuthMethod {
    @SerialName("web_session") WEB_SESSION,
    @SerialName("cli_oauth") CLI_OAUTH,
    @SerialName("antigravity_local") ANTIGRAVITY_LOCAL,
    @Deprecated("Removed in Phase 7; retained for legacy deserialization compatibility")
    @SerialName("oauth_pkce") OAUTH_PKCE
}

@Serializable
enum class AuthStatus {
    @SerialName("active") ACTIVE,
    @SerialName("rate_limited") RATE_LIMITED,
    @SerialName("auth_expired") AUTH_EXPIRED,
    @SerialName("error") ERROR
}

@Serializable
enum class WindowKind(val defaultCycleSeconds: Long?) {
    @SerialName("rolling_5h") ROLLING_5H(18_000L),
    @SerialName("daily_24h") DAILY_24H(86_400L),
    @SerialName("weekly_7d") WEEKLY_7D(604_800L),
    @SerialName("monthly_extra") MONTHLY_EXTRA(2_592_000L),
    @SerialName("unknown") UNKNOWN(null);

    val isShortTerm: Boolean
        get() = this == ROLLING_5H || this == DAILY_24H || this == UNKNOWN

    /** Monthly extra credit is excluded from peak utilization per UI_DATA_SPEC.md §1.4. */
    val countsTowardPeak: Boolean
        get() = this != MONTHLY_EXTRA
}

@Serializable
enum class QuotaDisplayMode {
    @SerialName("used") USED,
    @SerialName("remaining") REMAINING
}

@Serializable
enum class CompactResetMode(val labelKo: String) {
    @SerialName("datetime") DATETIME("날짜·시각"),
    @SerialName("countdown") COUNTDOWN("카운트다운");

    fun toggled(): CompactResetMode = when (this) {
        DATETIME -> COUNTDOWN
        COUNTDOWN -> DATETIME
    }
}

@Serializable
enum class StatusBarHeaderMode {
    @SerialName("single_peak") SINGLE_PEAK,
    @Deprecated("Removed in Phase 7; mapped to SINGLE_PEAK on load")
    @SerialName("dual_claude_gemini") DUAL_CLAUDE_GEMINI
}

enum class ThresholdLevel(
    val labelKo: String,
    val argbHex: Long,
    val alertPercent: Int?
) {
    NORMAL("안정", 0xFF10B981, null),
    WARNING("주의", 0xFFF59E0B, ThresholdEvaluator.WARNING_ALERT_PERCENT),
    CRITICAL("경고", 0xFFEF4444, ThresholdEvaluator.CRITICAL_ALERT_PERCENT);

    val isElevated: Boolean
        get() = this != NORMAL
}

enum class PaceVerdict(val labelKo: String) {
    UNDER_PACE("안정적 여유"),
    ON_PACE("적정 속도"),
    OVER_PACE("소진 빠름")
}

@Serializable
data class ProviderAccount(
    val accountId: String,
    val provider: ProviderType,
    val alias: String,
    val emailOrIdentifier: String? = null,
    val organizationId: String? = null,
    val authMethod: AuthMethod,
    val planLabel: String? = null,
    val enabled: Boolean = true,
    val authStatus: AuthStatus = AuthStatus.ACTIVE,
    val createdAt: String,
    val lastSuccessAt: String? = null,
    val backoffUntil: String? = null
) {
    val aliasWithProvider: String
        get() = "$alias (${provider.displayTitle})"

    val providerWithAlias: String
        get() = "${provider.displayTitle} · $alias"

    /**
     * This account after a re-login. The organization is looked up again because the user may have
     * signed in with another login (T23.2).
     */
    fun withRenewedSession(newAlias: String): ProviderAccount = copy(
        alias = newAlias.trim().ifEmpty { alias },
        organizationId = null,
        enabled = true,
        authStatus = AuthStatus.ACTIVE,
        backoffUntil = null
    )

    /** This account showing the limits of [organization], chosen by the user (T23.5). */
    fun withOrganization(organization: ClaudeOrganizationOption): ProviderAccount = copy(
        organizationId = organization.id,
        planLabel = organization.planLabel ?: planLabel
    )
}

/** One organization of a claude.ai login, offered for selection (T23.5). */
data class ClaudeOrganizationOption(
    val id: String,
    val name: String?,
    /** Plan named by the organization itself, when it is known. */
    val planLabel: String?
)

@Serializable
data class QuotaWindow(
    val windowId: String,
    val label: String,
    val shortLabel: String,
    val windowKind: WindowKind,
    val cycleDurationSeconds: Long? = null,
    val usedPercent: Double,
    val remainingPercent: Double,
    val resetsAt: String? = null,
    val modelTag: String? = null,
    val extraCreditsUsedUsd: Double? = null,
    val extraCreditsLimitUsd: Double? = null
) {
    companion object {
        fun fromUsed(
            windowId: String,
            label: String,
            shortLabel: String,
            windowKind: WindowKind,
            usedPercent: Double,
            resetsAt: String? = null,
            modelTag: String? = null,
            extraCreditsUsedUsd: Double? = null,
            extraCreditsLimitUsd: Double? = null
        ): QuotaWindow {
            val used = ThresholdEvaluator.clampPercent(usedPercent)
            return QuotaWindow(
                windowId = windowId,
                label = label,
                shortLabel = shortLabel,
                windowKind = windowKind,
                cycleDurationSeconds = windowKind.defaultCycleSeconds,
                usedPercent = used,
                remainingPercent = ThresholdEvaluator.clampPercent(100.0 - used),
                resetsAt = resetsAt,
                modelTag = modelTag,
                extraCreditsUsedUsd = extraCreditsUsedUsd,
                extraCreditsLimitUsd = extraCreditsLimitUsd
            )
        }
    }
}

@Serializable
data class AccountQuotaSnapshot(
    val accountId: String,
    val provider: ProviderType,
    val fetchedAt: String,
    val windows: List<QuotaWindow>,
    val peakUsedPercent: Double,
    val isStale: Boolean = false,
    val errorMessage: String? = null
) {
    /**
     * `true` only when [fetchedAt] records a real successful fetch (excludes never-succeeded
     * `staleEmpty` snapshots, including legacy ones persisted before T17.6; UI_DATA_SPEC.md §7.1).
     */
    fun hasSuccessfulFetch(): Boolean =
        fetchedAt.isNotBlank() && !(isStale && windows.isEmpty())

    companion object {
        fun staleEmpty(
            accountId: String,
            provider: ProviderType,
            errorMessage: String
        ): AccountQuotaSnapshot = AccountQuotaSnapshot(
            accountId = accountId,
            provider = provider,
            fetchedAt = "",
            windows = emptyList(),
            peakUsedPercent = 0.0,
            isStale = true,
            errorMessage = errorMessage
        )
    }
}

@Serializable
data class AndroidAppSettings(
    val quotaDisplayMode: QuotaDisplayMode = QuotaDisplayMode.USED,
    val compactResetMode: CompactResetMode = CompactResetMode.DATETIME,
    val pollingIntervalSeconds: Long = DEFAULT_POLLING_INTERVAL_SECONDS,
    val statusBarEnabled: Boolean = true,
    val statusBarMode: StatusBarHeaderMode = StatusBarHeaderMode.SINGLE_PEAK,
    val thresholdAlertsEnabled: Boolean = true,
    val resetCompletedAlertsEnabled: Boolean = true,
    /** Global Pace Marker visibility toggle (UI_DATA_SPEC.md §4.3); legacy settings without the key load as `true`. */
    val showPaceMarker: Boolean = true
) {
    val pollingIntervalMs: Long
        get() = pollingIntervalSeconds.coerceAtLeast(MIN_POLLING_INTERVAL_SECONDS) * 1000L

    fun normalized(): AndroidAppSettings = copy(
        pollingIntervalSeconds = pollingIntervalSeconds.coerceAtLeast(MIN_POLLING_INTERVAL_SECONDS),
        statusBarMode = StatusBarHeaderMode.SINGLE_PEAK
    )

    companion object {
        const val DEFAULT_POLLING_INTERVAL_SECONDS = 180L
        const val MIN_POLLING_INTERVAL_SECONDS = 60L

        /** Choices in the settings (UI_DATA_SPEC.md §7.7). */
        val POLLING_INTERVAL_OPTIONS_SECONDS = listOf(60L, 180L, 300L)
    }
}
