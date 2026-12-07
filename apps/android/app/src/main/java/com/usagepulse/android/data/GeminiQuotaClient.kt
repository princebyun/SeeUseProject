package com.usagepulse.android.data

import com.usagepulse.android.auth.GoogleOAuthConfig
import com.usagepulse.android.auth.GoogleOAuthException
import com.usagepulse.android.auth.GoogleTokenClient
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.WindowKind
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.time.Instant
import java.util.Locale

data class GeminiFetchResult(
    val snapshot: AccountQuotaSnapshot,
    val discoveredPlanLabel: String? = null
)

class GeminiQuotaClient(
    private val httpClient: OkHttpClient = OkHttpClient(),
    tokenEndpoint: String = GoogleOAuthConfig.TOKEN_ENDPOINT
) {
    private val json = Json { ignoreUnknownKeys = true }
    private val tokenClient = GoogleTokenClient(httpClient, tokenEndpoint)

    suspend fun fetchQuota(
        account: ProviderAccount,
        credential: StoredCredential.GeminiPkceCredential,
        store: SecureAccountStore
    ): GeminiFetchResult = withContext(Dispatchers.IO) {
        var currentCred = credential
        val nowMs = System.currentTimeMillis()

        val needsProactiveRefresh = currentCred.accessToken.isBlank() ||
            (currentCred.expiryEpochMs != null && nowMs >= currentCred.expiryEpochMs - 60_000L)

        if (needsProactiveRefresh && !currentCred.refreshToken.isNullOrBlank()) {
            currentCred = refreshAccessToken(currentCred)
            store.updateCredential(ProviderType.GEMINI, account.accountId, currentCred)
        }

        var discoveredPlanLabel: String? = null
        if (currentCred.companionProject.isNullOrBlank()) {
            val assistResult = tryLoadCodeAssist(currentCred.accessToken)
            if (assistResult != null) {
                discoveredPlanLabel = assistResult.second
                if (!assistResult.first.isNullOrBlank()) {
                    currentCred = currentCred.copy(companionProject = assistResult.first)
                    store.updateCredential(ProviderType.GEMINI, account.accountId, currentCred)
                }
            }
        }

        val payloadJson = if (!currentCred.companionProject.isNullOrBlank()) {
            """{"project":"${currentCred.companionProject}"}"""
        } else {
            "{}"
        }

        var response = executeQuotaPost(currentCred.accessToken, payloadJson)

        // Reactive 1x refresh on 401/403 if refreshToken exists
        if ((response.first == 401 || response.first == 403) && !currentCred.refreshToken.isNullOrBlank()) {
            currentCred = refreshAccessToken(currentCred)
            store.updateCredential(ProviderType.GEMINI, account.accountId, currentCred)
            response = executeQuotaPost(currentCred.accessToken, payloadJson)
        }

        val (statusCode, bodyOrHeader) = response
        if (statusCode !in 200..299) {
            when {
                statusCode == 429 -> throw QuotaFetchException.RateLimited(
                    ClaudeQuotaClient.parseRetryAfterSeconds(bodyOrHeader)
                )
                statusCode == 401 || statusCode == 403 ->
                    throw QuotaFetchException.AuthExpired("HTTP $statusCode")
                statusCode >= 500 -> throw QuotaFetchException.ServerError(statusCode)
                else -> throw QuotaFetchException.NetworkError("HTTP $statusCode")
            }
        }

        val now = Instant.now()
        val snapshot = parseQuotaResponse(
            accountId = account.accountId,
            rawJson = bodyOrHeader,
            nowEpochMs = now.toEpochMilli(),
            fetchedAtIso = now.toString()
        )
        GeminiFetchResult(snapshot = snapshot, discoveredPlanLabel = discoveredPlanLabel)
    }

    private fun executeQuotaPost(accessToken: String, payloadJson: String): Pair<Int, String> {
        val req = Request.Builder()
            .url("https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota")
            .header("Authorization", "Bearer $accessToken")
            .post(payloadJson.toRequestBody(JSON_MEDIA_TYPE))
            .build()

        val resp = try {
            httpClient.newCall(req).execute()
        } catch (e: Exception) {
            throw QuotaFetchException.NetworkError(e.message ?: "네트워크 오류")
        }
        resp.use { r ->
            if (r.code == 429) {
                return 429 to (r.header("Retry-After") ?: "")
            }
            return r.code to (r.body?.string() ?: "")
        }
    }

    private fun tryLoadCodeAssist(accessToken: String): Pair<String?, String?>? {
        return try {
            val body =
                """{"metadata":{"ideType":"IDE_UNSPECIFIED","platform":"PLATFORM_UNSPECIFIED","pluginType":"GEMINI"}}"""
            val req = Request.Builder()
                .url("https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist")
                .header("Authorization", "Bearer $accessToken")
                .post(body.toRequestBody(JSON_MEDIA_TYPE))
                .build()
            httpClient.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return null
                val raw = resp.body?.string() ?: return null
                val dto = json.decodeFromString<LoadCodeAssistDto>(raw)
                dto.cloudaicompanionProject to dto.currentTier?.name
            }
        } catch (_: Exception) {
            null
        }
    }

    private fun refreshAccessToken(
        cred: StoredCredential.GeminiPkceCredential
    ): StoredCredential.GeminiPkceCredential {
        val refreshToken = cred.refreshToken
            ?: throw QuotaFetchException.AuthExpired("리프레시 토큰 없음")
        val clientId = cred.clientId ?: GoogleOAuthConfig.DEFAULT_CLIENT_ID
        val tokens = try {
            tokenClient.refreshAccessToken(
                clientId = clientId,
                clientSecret = GoogleOAuthConfig.resolveClientSecret(clientId, cred.clientSecret),
                refreshToken = refreshToken
            )
        } catch (e: GoogleOAuthException) {
            throw when {
                e.httpStatus >= 500 -> QuotaFetchException.ServerError(e.httpStatus)
                e.httpStatus == 429 -> QuotaFetchException.RateLimited(null)
                else -> QuotaFetchException.AuthExpired("Google 토큰 갱신 실패: ${e.message}")
            }
        } catch (e: IOException) {
            throw QuotaFetchException.NetworkError(e.message ?: "토큰 갱신 네트워크 오류")
        } catch (_: SerializationException) {
            // The parser message may quote the response body, so it is not shown.
            throw QuotaFetchException.ParseError("Google 토큰 갱신 응답을 해석할 수 없습니다.")
        }
        return cred.copy(
            accessToken = tokens.accessToken,
            expiryEpochMs = tokens.expiresInSeconds?.let { System.currentTimeMillis() + it * 1000L }
        )
    }

    companion object {
        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()
        private val parserJson = Json { ignoreUnknownKeys = true }

        private fun classifyTier(modelId: String): Pair<String, String> {
            val lower = modelId.lowercase(Locale.US)
            return when {
                lower.contains("carbon") -> "Gemini 4 Carbon" to "Carbon"
                lower.contains("ultra") -> "Gemini Ultra" to "Ultra"
                lower.contains("pro") -> {
                    val full = when {
                        lower.contains("3.1") -> "Gemini 3.1 Pro"
                        lower.contains("2.5") -> "Gemini 2.5 Pro"
                        else -> "Gemini Pro"
                    }
                    full to "Pro"
                }
                lower.contains("lite") -> "Gemini Flash-Lite" to "Lite"
                lower.contains("flash") -> {
                    val full = if (lower.contains("3")) "Gemini 3 Flash" else "Gemini Flash"
                    full to "Flash"
                }
                else -> modelId to modelId
            }
        }

        /**
         * Parses `retrieveUserQuota` JSON safely including Proto3 zero-value omission:
         * When `remainingFraction` is omitted (`null`) AND `resetTime` is non-null -> 0.0 remaining (100% used).
         */
        fun parseQuotaResponse(
            accountId: String,
            rawJson: String,
            nowEpochMs: Long,
            fetchedAtIso: String
        ): AccountQuotaSnapshot {
            val dto = try {
                parserJson.decodeFromString<RetrieveUserQuotaDto>(rawJson)
            } catch (e: Exception) {
                throw QuotaFetchException.ParseError(e.message ?: "Gemini quota JSON 파싱 오류")
            }

            val windows = mutableListOf<QuotaWindow>()
            val seenDedup = mutableSetOf<String>()

            dto.buckets.forEachIndexed { idx, bucket ->
                val rawModelId = bucket.modelId ?: "tier_${idx + 1}"
                val remFraction = when {
                    bucket.remainingFraction != null -> bucket.remainingFraction.coerceIn(0.0, 1.0)
                    bucket.resetTime != null -> 0.0 // Proto3 omitted 0.0 exhausted bucket
                    else -> 1.0
                }
                val usedPercent = ThresholdEvaluator.clampPercent((1.0 - remFraction) * 100.0)
                val remainingPercent = ThresholdEvaluator.clampPercent(remFraction * 100.0)

                val (friendlyLabel, shortLabel) = classifyTier(rawModelId)
                val dedupKey = String.format(
                    Locale.US,
                    "%s|%s|%.1f",
                    friendlyLabel,
                    bucket.resetTime ?: "-",
                    usedPercent
                )
                if (!seenDedup.add(dedupKey)) return@forEachIndexed

                val resetInstant = ResetTimeFormatter.parseIsoInstant(bucket.resetTime)
                val diffSec = if (resetInstant != null) {
                    (resetInstant.toEpochMilli() - nowEpochMs) / 1000L
                } else {
                    0L
                }
                val windowKind = when {
                    diffSec > 86_400L -> WindowKind.WEEKLY_7D
                    diffSec in 1..18_000L && rawModelId.contains("carbon", ignoreCase = true) ->
                        WindowKind.ROLLING_5H
                    else -> WindowKind.DAILY_24H
                }

                windows += QuotaWindow(
                    windowId = "gemini_$rawModelId",
                    label = friendlyLabel,
                    shortLabel = shortLabel,
                    windowKind = windowKind,
                    cycleDurationSeconds = windowKind.defaultCycleSeconds,
                    usedPercent = usedPercent,
                    remainingPercent = remainingPercent,
                    resetsAt = bucket.resetTime,
                    modelTag = shortLabel
                )
            }

            val peak = windows.maxOfOrNull { it.usedPercent } ?: 0.0

            return AccountQuotaSnapshot(
                accountId = accountId,
                provider = ProviderType.GEMINI,
                fetchedAt = fetchedAtIso,
                windows = windows,
                peakUsedPercent = peak,
                isStale = false
            )
        }
    }

    @Serializable
    private data class RetrieveUserQuotaDto(
        val buckets: List<GeminiBucketDto> = emptyList()
    )

    @Serializable
    private data class GeminiBucketDto(
        val modelId: String? = null,
        val tokenType: String? = null,
        val remainingFraction: Double? = null,
        val resetTime: String? = null
    )

    @Serializable
    private data class LoadCodeAssistDto(
        val cloudaicompanionProject: String? = null,
        val currentTier: TierDto? = null
    )

    @Serializable
    private data class TierDto(val name: String? = null)
}
