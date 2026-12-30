package com.usagepulse.android.data

import com.usagepulse.android.auth.ClaudeWeb
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.ClaudeOrganizationOption
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.WindowKind
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.IOException
import java.time.DateTimeException
import java.time.Duration
import java.time.Instant
import java.time.format.DateTimeFormatter
import java.util.concurrent.TimeUnit

/** [userMessage] names the cause for the user (UI_DATA_SPEC.md §7.5); `message` has the details. */
sealed class QuotaFetchException(message: String, val userMessage: String) : Exception(message) {
    class RateLimited(val retryAfterSeconds: Long?) :
        QuotaFetchException("HTTP 429 Rate Limited", "요청 제한 (HTTP 429)")
    class AuthExpired(msg: String, userMessage: String = "로그인 만료 ($msg)") :
        QuotaFetchException(msg, userMessage)

    /** The login is stored but can not be decrypted right now; it did not expire. */
    class StorageUnavailable(cause: VaultUnavailableException) : QuotaFetchException(
        cause.message.orEmpty(),
        "보안 저장소를 일시적으로 사용할 수 없음"
    )

    /** A web firewall in front of claude.ai refused the request, not claude.ai itself. */
    class TemporarilyBlocked : QuotaFetchException(
        "blocked by a web firewall (HTTP 403)",
        "접속이 일시적으로 차단됨 (HTTP 403)"
    )
    class ServerError(val code: Int) :
        QuotaFetchException("HTTP $code Server Error", "서버 오류 (HTTP $code)")

    /** Any other unsuccessful status (`4xx`). */
    class UnexpectedStatus(val code: Int) :
        QuotaFetchException("HTTP $code", "예상하지 못한 응답 (HTTP $code)")
    class NetworkError(msg: String) : QuotaFetchException(msg, "네트워크 연결 실패")
    class ParseError(msg: String) : QuotaFetchException(msg, "응답 형식을 해석하지 못함")
    class NoOrganization :
        QuotaFetchException("no organization", "연결된 Claude 조직을 찾을 수 없음")
}

data class ClaudeFetchResult(
    val snapshot: AccountQuotaSnapshot,
    val discoveredOrgId: String? = null,
    val discoveredPlanLabel: String? = null
)

/** Reads claude.ai usage with the web session of one account. */
class ClaudeQuotaClient(
    private val httpClient: OkHttpClient = defaultHttpClient()
) {
    /**
     * Polls the saved organization, or looks it up first. When the saved one is refused (`403`) or
     * gone (`404`), the organizations are listed once more before the poll fails: the user may have
     * left it or signed in with another login (T23.2). While the login still belongs to the saved
     * one, the refusal is reported instead of silently showing another organization (T23.5).
     */
    suspend fun fetchQuota(
        account: ProviderAccount,
        credential: StoredCredential.ClaudeWebCredential
    ): ClaudeFetchResult = withContext(Dispatchers.IO) {
        val cookieHeader = ClaudeWeb.cookieHeader(credential.sessionKey)
        fun fetchUsage(orgId: String): AccountQuotaSnapshot = parseUsageResponse(
            accountId = account.accountId,
            rawJson = executeAndReadBody(claudeGet(ClaudeWeb.usageUrl(orgId), cookieHeader)),
            fetchedAtIso = Instant.now().toString()
        )

        val savedOrgId = account.organizationId?.takeIf { it.isNotBlank() }
        var refusal: QuotaFetchException? = null
        if (savedOrgId != null) {
            try {
                return@withContext ClaudeFetchResult(fetchUsage(savedOrgId))
            } catch (e: QuotaFetchException) {
                val organizationRefused = e is QuotaFetchException.AuthExpired ||
                    (e is QuotaFetchException.UnexpectedStatus && e.code == 404)
                if (!organizationRefused) throw e
                refusal = e
            }
        }

        val organizations = fetchOrganizations(cookieHeader)
        if (refusal != null && organizations.any { it.uuid == savedOrgId }) throw refusal
        val best = selectBestOrganization(organizations)
        ClaudeFetchResult(
            snapshot = fetchUsage(best.uuid),
            discoveredOrgId = best.uuid,
            discoveredPlanLabel = inferPlanLabel(best)
        )
    }

    /** Lists the organizations of a login so the user can choose which one to monitor. */
    suspend fun listOrganizations(
        credential: StoredCredential.ClaudeWebCredential
    ): List<ClaudeOrganizationOption> = withContext(Dispatchers.IO) {
        fetchOrganizations(ClaudeWeb.cookieHeader(credential.sessionKey)).map { org ->
            ClaudeOrganizationOption(id = org.uuid, name = org.name, planLabel = inferPlanLabel(org))
        }
    }

    private fun fetchOrganizations(cookieHeader: String): List<ClaudeOrganizationDto> {
        val orgBody = executeAndReadBody(claudeGet(ClaudeWeb.ORGANIZATIONS_URL, cookieHeader))
        return try {
            parserJson.decodeFromString<List<ClaudeOrganizationDto>>(orgBody)
        } catch (e: Exception) {
            throw QuotaFetchException.ParseError(e.message ?: "조직 응답 파싱 실패")
        }
    }

    private fun selectBestOrganization(orgs: List<ClaudeOrganizationDto>): ClaudeOrganizationDto =
        orgs.maxByOrNull { org ->
            var score = 0
            if (org.hasCapability("claude_max")) score += 100
            if (org.hasCapability("claude_pro")) score += 60
            if (org.capabilities.any { it == "chat" }) score += 20
            score
        } ?: throw QuotaFetchException.NoOrganization()

    private fun claudeGet(url: String, cookieHeader: String): Request =
        Request.Builder()
            .url(url)
            .header("Cookie", cookieHeader)
            .header("User-Agent", ClaudeWeb.BROWSER_USER_AGENT)
            .header("Accept", "application/json")
            .build()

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
                    code == 403 && isFirewallPage(r) -> throw QuotaFetchException.TemporarilyBlocked()
                    code == 401 || code == 403 -> throw QuotaFetchException.AuthExpired("HTTP $code")
                    code >= 500 -> throw QuotaFetchException.ServerError(code)
                    else -> throw QuotaFetchException.UnexpectedStatus(code)
                }
            }
            return try {
                r.body?.string() ?: throw QuotaFetchException.ParseError("빈 응답 본문")
            } catch (e: IOException) {
                throw QuotaFetchException.NetworkError(e.message ?: "응답 본문 읽기 실패")
            }
        }
    }

    /** `null` when neither the tier nor the capabilities name a plan: a guess could be wrong. */
    private fun inferPlanLabel(org: ClaudeOrganizationDto): String? {
        val tier = org.rateLimitTier.orEmpty().lowercase()
        return when {
            tier.contains("20x") -> "Claude Max (20x)"
            tier.contains("5x") || tier.contains("max") || org.hasCapability("claude_max") ->
                "Claude Max (5x)"
            tier.contains("team") -> "Claude Team"
            tier.contains("pro") || org.hasCapability("claude_pro") -> "Claude Pro"
            else -> null
        }
    }

    companion object {
        private val parserJson = Json { ignoreUnknownKeys = true }

        /**
         * claude.ai never answers these requests with a redirect. OkHttp would send the session
         * cookie along to whatever host a redirect names.
         */
        internal fun defaultHttpClient(): OkHttpClient = OkHttpClient.Builder()
            .followRedirects(false)
            .followSslRedirects(false)
            .callTimeout(20, TimeUnit.SECONDS)
            .build()

        /**
         * claude.ai explains a refused login in JSON. A web page or a `cf-mitigated` header comes
         * from the firewall in front of it (`PROVIDER_SPECS.md` §3).
         */
        private fun isFirewallPage(response: Response): Boolean =
            response.header("Content-Type").orEmpty().trim().startsWith("text/html", ignoreCase = true) ||
                response.header("cf-mitigated") != null

        /** Accepts both `Retry-After` forms, seconds and HTTP-date (Windows parity, AD-4). */
        fun parseRetryAfterSeconds(rawHeader: String?, now: Instant = Instant.now()): Long? {
            val trimmed = rawHeader?.trim()?.takeIf { it.isNotEmpty() } ?: return null
            trimmed.toLongOrNull()?.let { return it }
            return try {
                val until = Instant.from(DateTimeFormatter.RFC_1123_DATE_TIME.parse(trimmed))
                Duration.between(now, until).seconds.coerceAtLeast(0L)
            } catch (_: DateTimeException) {
                null
            }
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
                windows += QuotaWindow.fromUsed(
                    windowId = id,
                    label = label,
                    shortLabel = shortLabel,
                    windowKind = kind,
                    usedPercent = util,
                    resetsAt = raw.resetsAt?.let(ResetTimeFormatter::normalizeResetIso),
                    modelTag = modelTag
                )
            }

            addWindow("five_hour", "5h 세션 한도", "5h", WindowKind.ROLLING_5H, null, dto.fiveHour)
            addWindow("seven_day", "7d 주간 전체", "7d", WindowKind.WEEKLY_7D, null, dto.sevenDay)
            addWindow("seven_day_opus", "7d Opus", "Opus", WindowKind.WEEKLY_7D, "Opus", dto.sevenDayOpus)
            addWindow("seven_day_sonnet", "7d Sonnet", "Sonnet", WindowKind.WEEKLY_7D, "Sonnet", dto.sevenDaySonnet)

            val extra = dto.extraUsage
            if (extra != null && extra.isEnabled) {
                val usedCents = extra.usedCredits ?: 0.0
                val limitCents = extra.monthlyLimit ?: 0.0
                val util = extra.utilization ?: if (limitCents > 0.0) {
                    (usedCents / limitCents) * 100.0
                } else {
                    0.0
                }
                windows += QuotaWindow.fromUsed(
                    windowId = "extra_usage",
                    label = "추가 사용량 (Extra)",
                    shortLabel = "Extra",
                    windowKind = WindowKind.MONTHLY_EXTRA,
                    usedPercent = util,
                    resetsAt = null,
                    extraCreditsUsedUsd = (usedCents / 100.0).coerceAtLeast(0.0),
                    extraCreditsLimitUsd = if (limitCents > 0.0) limitCents / 100.0 else null
                )
            }

            val peak = windows
                .filter { it.windowKind.countsTowardPeak }
                .maxOfOrNull { it.usedPercent } ?: 0.0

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
        val name: String? = null,
        @SerialName("rate_limit_tier") val rateLimitTier: String? = null,
        val capabilities: List<String> = emptyList()
    ) {
        fun hasCapability(name: String): Boolean = capabilities.any { it.contains(name) }
    }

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
