package com.usagepulse.android.data

import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.WindowKind
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.time.Instant

sealed class QuotaFetchException(message: String) : Exception(message) {
    class RateLimited(val retryAfterSeconds: Long?) : QuotaFetchException("HTTP 429 Rate Limited")
    class AuthExpired(msg: String) : QuotaFetchException(msg)
    class ServerError(val code: Int) : QuotaFetchException("HTTP $code Server Error")
    class NetworkError(msg: String) : QuotaFetchException(msg)
    class ParseError(msg: String) : QuotaFetchException(msg)
}

data class ClaudeFetchResult(
    val snapshot: AccountQuotaSnapshot,
    val discoveredOrgId: String? = null,
    val discoveredPlanLabel: String? = null
)

class ClaudeQuotaClient(
    private val httpClient: OkHttpClient = OkHttpClient()
) {
    private val json = Json { ignoreUnknownKeys = true }

    suspend fun fetchQuota(
        account: ProviderAccount,
        credential: StoredCredential.ClaudeWebCredential
    ): ClaudeFetchResult = withContext(Dispatchers.IO) {
        val cookieHeader = "sessionKey=${credential.sessionKey.trim()}"
        var discoveredOrgId: String? = null
        var discoveredPlanLabel: String? = null

        val orgId = account.organizationId?.takeIf { it.isNotBlank() } ?: run {
            val orgReq = Request.Builder()
                .url("https://claude.ai/api/organizations")
                .header("Cookie", cookieHeader)
                .header("User-Agent", BROWSER_USER_AGENT)
                .header("Accept", "application/json")
                .build()

            val orgBody = executeAndReadBody(orgReq)
            val orgs = try {
                json.decodeFromString<List<ClaudeOrganizationDto>>(orgBody)
            } catch (e: Exception) {
                throw QuotaFetchException.ParseError(e.message ?: "조직 응답 파싱 실패")
            }

            val best = orgs.maxByOrNull { org ->
                var score = 0
                if (org.capabilities.any { it.contains("claude_max") }) score += 100
                if (org.capabilities.any { it.contains("claude_pro") }) score += 60
                if (org.capabilities.any { it == "chat" }) score += 20
                score
            } ?: throw QuotaFetchException.ParseError("연결된 Claude 조직을 찾을 수 없습니다.")

            discoveredOrgId = best.uuid
            discoveredPlanLabel = inferPlanLabel(best.rateLimitTier)
            best.uuid
        }

        val usageReq = Request.Builder()
            .url("https://claude.ai/api/organizations/$orgId/usage")
            .header("Cookie", cookieHeader)
            .header("User-Agent", BROWSER_USER_AGENT)
            .header("Accept", "application/json")
            .build()

        val usageBody = executeAndReadBody(usageReq)
        val snapshot = parseUsageResponse(
            accountId = account.accountId,
            rawJson = usageBody,
            fetchedAtIso = Instant.now().toString()
        )
        ClaudeFetchResult(
            snapshot = snapshot,
            discoveredOrgId = discoveredOrgId,
            discoveredPlanLabel = discoveredPlanLabel
        )
    }

    private fun executeAndReadBody(request: Request): String {
        val resp: Response = try {
            httpClient.newCall(request).execute()
        } catch (e: Exception) {
            throw QuotaFetchException.NetworkError(e.message ?: "네트워크 연결 실패")
        }
        resp.use { r ->
            if (!r.isSuccessful) {
                val code = r.code
                when {
                    code == 429 -> throw QuotaFetchException.RateLimited(
                        parseRetryAfterSeconds(r.header("Retry-After"))
                    )
                    code == 401 || code == 403 -> throw QuotaFetchException.AuthExpired("HTTP $code")
                    code >= 500 -> throw QuotaFetchException.ServerError(code)
                    else -> throw QuotaFetchException.NetworkError("HTTP $code")
                }
            }
            return r.body?.string() ?: throw QuotaFetchException.ParseError("빈 응답 본문")
        }
    }

    private fun inferPlanLabel(tier: String?): String? {
        val lower = tier?.lowercase() ?: return null
        return when {
            lower.contains("20x") -> "Claude Max (20x)"
            lower.contains("5x") || lower.contains("max") -> "Claude Max (5x)"
            lower.contains("team") -> "Claude Team"
            lower.contains("pro") -> "Claude Pro"
            else -> null
        }
    }

    companion object {
        private const val BROWSER_USER_AGENT =
            "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Mobile Safari/537.36"

        private val parserJson = Json { ignoreUnknownKeys = true }

        fun parseRetryAfterSeconds(rawHeader: String?): Long? {
            val trimmed = rawHeader?.trim()?.takeIf { it.isNotEmpty() } ?: return null
            return trimmed.toLongOrNull()
        }

        fun parseUsageResponse(
            accountId: String,
            rawJson: String,
            fetchedAtIso: String
        ): AccountQuotaSnapshot {
            val dto = try {
                parserJson.decodeFromString<ClaudeUsageResponseDto>(rawJson)
            } catch (e: Exception) {
                throw QuotaFetchException.ParseError(e.message ?: "Claude usage JSON 파싱 오류")
            }

            val windows = mutableListOf<QuotaWindow>()
            fun addWindow(
                id: String,
                label: String,
                shortLabel: String,
                kind: WindowKind,
                modelTag: String?,
                raw: ClaudeWindowDto?
            ) {
                val util = raw?.utilization ?: return
                val used = ThresholdEvaluator.clampPercent(util)
                windows += QuotaWindow(
                    windowId = id,
                    label = label,
                    shortLabel = shortLabel,
                    windowKind = kind,
                    cycleDurationSeconds = kind.defaultCycleSeconds,
                    usedPercent = used,
                    remainingPercent = ThresholdEvaluator.clampPercent(100.0 - used),
                    resetsAt = raw.resetsAt,
                    modelTag = modelTag
                )
            }

            addWindow("five_hour", "5h 세션 한도", "5h", WindowKind.ROLLING_5H, null, dto.fiveHour)
            addWindow("seven_day", "7d 주간 전체", "7d", WindowKind.WEEKLY_7D, null, dto.sevenDay)
            addWindow(
                "seven_day_opus",
                "7d Opus",
                "Opus",
                WindowKind.WEEKLY_7D,
                "Opus",
                dto.sevenDayOpus
            )
            addWindow(
                "seven_day_sonnet",
                "7d Sonnet",
                "Sonnet",
                WindowKind.WEEKLY_7D,
                "Sonnet",
                dto.sevenDaySonnet
            )

            val peak = windows.maxOfOrNull { it.usedPercent } ?: 0.0

            val extra = dto.extraUsage
            if (extra != null && extra.isEnabled) {
                val usedCents = extra.usedCredits ?: 0.0
                val limitCents = extra.monthlyLimit ?: 0.0
                val util = extra.utilization ?: if (limitCents > 0.0) {
                    (usedCents / limitCents) * 100.0
                } else {
                    0.0
                }
                val used = ThresholdEvaluator.clampPercent(util)
                windows += QuotaWindow(
                    windowId = "extra_usage",
                    label = "추가 사용량 (Extra)",
                    shortLabel = "Extra",
                    windowKind = WindowKind.MONTHLY_EXTRA,
                    cycleDurationSeconds = WindowKind.MONTHLY_EXTRA.defaultCycleSeconds,
                    usedPercent = used,
                    remainingPercent = ThresholdEvaluator.clampPercent(100.0 - used),
                    resetsAt = null,
                    extraCreditsUsedUsd = (usedCents / 100.0).coerceAtLeast(0.0),
                    extraCreditsLimitUsd = if (limitCents > 0.0) limitCents / 100.0 else null
                )
            }

            return AccountQuotaSnapshot(
                accountId = accountId,
                provider = ProviderType.CLAUDE,
                fetchedAt = fetchedAtIso,
                windows = windows,
                peakUsedPercent = peak,
                isStale = false
            )
        }
    }

    @Serializable
    private data class ClaudeOrganizationDto(
        val uuid: String,
        @SerialName("rate_limit_tier") val rateLimitTier: String? = null,
        val capabilities: List<String> = emptyList()
    )

    @Serializable
    private data class ClaudeWindowDto(
        val utilization: Double? = null,
        @SerialName("resets_at") val resetsAt: String? = null
    )

    @Serializable
    private data class ClaudeExtraUsageDto(
        @SerialName("is_enabled") val isEnabled: Boolean = false,
        @SerialName("monthly_limit") val monthlyLimit: Double? = null,
        @SerialName("used_credits") val usedCredits: Double? = null,
        val utilization: Double? = null
    )

    @Serializable
    private data class ClaudeUsageResponseDto(
        @SerialName("five_hour") val fiveHour: ClaudeWindowDto? = null,
        @SerialName("seven_day") val sevenDay: ClaudeWindowDto? = null,
        @SerialName("seven_day_opus") val sevenDayOpus: ClaudeWindowDto? = null,
        @SerialName("seven_day_sonnet") val sevenDaySonnet: ClaudeWindowDto? = null,
        @SerialName("extra_usage") val extraUsage: ClaudeExtraUsageDto? = null
    )
}
