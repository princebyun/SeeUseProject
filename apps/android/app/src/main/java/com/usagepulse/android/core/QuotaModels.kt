package com.usagepulse.android.core

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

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
}

@Serializable
enum class QuotaDisplayMode {
    @SerialName("used") USED,
    @SerialName("remaining") REMAINING
}

@Serializable
enum class CompactResetMode {
    @SerialName("datetime") DATETIME,
    @SerialName("countdown") COUNTDOWN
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
)

@Serializable
data class AccountQuotaSnapshot(
    val accountId: String,
    val provider: ProviderType,
    val fetchedAt: String,
    val windows: List<QuotaWindow>,
    val peakUsedPercent: Double,
    val isStale: Boolean = false,
    val errorMessage: String? = null
)

@Serializable
data class AndroidAppSettings(
    val quotaDisplayMode: QuotaDisplayMode = QuotaDisplayMode.USED,
    val compactResetMode: CompactResetMode = CompactResetMode.DATETIME,
    val pollingIntervalSeconds: Long = 180L,
    val statusBarEnabled: Boolean = true,
    val statusBarMode: StatusBarHeaderMode = StatusBarHeaderMode.SINGLE_PEAK,
    val thresholdAlertsEnabled: Boolean = true,
    val resetCompletedAlertsEnabled: Boolean = true,
    /** Global Pace Marker visibility toggle (UI_DATA_SPEC.md §4.3); legacy settings without the key load as `true`. */
    val showPaceMarker: Boolean = true
)
