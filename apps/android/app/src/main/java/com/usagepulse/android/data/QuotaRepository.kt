package com.usagepulse.android.data

import android.content.Context
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import java.time.Instant
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.min
import kotlin.random.Random

class QuotaRepository(
    val store: SecureAccountStore,
    private val claudeClient: ClaudeQuotaClient = ClaudeQuotaClient(),
    private val geminiClient: GeminiQuotaClient = GeminiQuotaClient()
) {
    private data class RuntimePollMeta(
        var consecutiveFailures: Int = 0,
        var lastAttemptEpochMs: Long = 0L,
        var lastManualEpochMs: Long = 0L
    )

    private val runtimeMap = ConcurrentHashMap<String, RuntimePollMeta>()

    @Volatile
    var onPostRefreshHook: ((Map<String, AccountQuotaSnapshot>) -> Unit)? = null

    suspend fun refreshAll(isManual: Boolean): List<AccountQuotaSnapshot> {
        val accounts = store.accountsFlow.value
        val intervalMs = store.settingsFlow.value.pollingIntervalSeconds.coerceAtLeast(60L) * 1000L
        val nowMs = System.currentTimeMillis()
        val updated = mutableListOf<AccountQuotaSnapshot>()

        for (account in accounts) {
            if (!account.enabled) continue
            if (!isManual) {
                val meta = runtimeMap[account.accountId]
                if (meta != null && (nowMs - meta.lastAttemptEpochMs) < intervalMs) {
                    continue
                }
            }
            val snap = refreshAccount(account, isManual)
            if (snap != null) {
                updated += snap
            }
        }

        if (updated.isNotEmpty()) {
            onPostRefreshHook?.invoke(store.snapshotsFlow.value)
        }
        return updated
    }

    suspend fun refreshAccountById(accountId: String, isManual: Boolean): AccountQuotaSnapshot? {
        val account = store.accountsFlow.value.find { it.accountId == accountId } ?: return null
        val snap = refreshAccount(account, isManual)
        if (snap != null) {
            onPostRefreshHook?.invoke(store.snapshotsFlow.value)
        }
        return snap
    }

    private suspend fun refreshAccount(
        account: ProviderAccount,
        isManual: Boolean
    ): AccountQuotaSnapshot? {
        if (!account.enabled) return null
        if (!isManual && account.authStatus == AuthStatus.AUTH_EXPIRED) return null

        val nowMs = System.currentTimeMillis()
        if (!isManual && !account.backoffUntil.isNullOrBlank()) {
            val untilMs = try {
                Instant.parse(account.backoffUntil).toEpochMilli()
            } catch (_: Exception) {
                0L
            }
            if (nowMs < untilMs) {
                return store.snapshotsFlow.value[account.accountId]
            }
        }

        val meta = runtimeMap.getOrPut(account.accountId) { RuntimePollMeta() }
        if (isManual) {
            if (nowMs - meta.lastManualEpochMs < MANUAL_COOLDOWN_MS) {
                return store.snapshotsFlow.value[account.accountId]
            }
            meta.lastManualEpochMs = nowMs
        }
        meta.lastAttemptEpochMs = nowMs

        val cred = store.getCredential(account.provider, account.accountId)
        if (cred == null) {
            store.upsertAccountMetadata(account.copy(authStatus = AuthStatus.AUTH_EXPIRED))
            return markStaleSnapshot(account, "암호화 저장소에 인증 정보가 없습니다.")
        }

        return try {
            val (snapshot, orgId, planLabel) = when (account.provider) {
                ProviderType.CLAUDE -> {
                    val webCred = cred as? StoredCredential.ClaudeWebCredential
                        ?: throw QuotaFetchException.AuthExpired("유효하지 않은 Claude 자격 증명")
                    val res = claudeClient.fetchQuota(account, webCred)
                    Triple(res.snapshot, res.discoveredOrgId, res.discoveredPlanLabel)
                }
                ProviderType.GEMINI -> {
                    val gemCred = cred as? StoredCredential.GeminiPkceCredential
                        ?: throw QuotaFetchException.AuthExpired("유효하지 않은 Gemini 자격 증명")
                    val res = geminiClient.fetchQuota(account, gemCred, store)
                    Triple(res.snapshot, null, res.discoveredPlanLabel)
                }
            }

            meta.consecutiveFailures = 0
            store.upsertAccountMetadata(
                account.copy(
                    authStatus = AuthStatus.ACTIVE,
                    backoffUntil = null,
                    lastSuccessAt = snapshot.fetchedAt,
                    organizationId = orgId ?: account.organizationId,
                    planLabel = account.planLabel ?: planLabel
                )
            )
            store.saveSnapshot(snapshot)
            snapshot
        } catch (err: QuotaFetchException) {
            val attempt = meta.consecutiveFailures
            meta.consecutiveFailures = (attempt + 1).coerceAtMost(10)

            val updatedAccount = when (err) {
                is QuotaFetchException.RateLimited -> {
                    val delaySec = computeBackoffSeconds(attempt, err.retryAfterSeconds)
                    account.copy(
                        authStatus = AuthStatus.RATE_LIMITED,
                        backoffUntil = Instant.ofEpochMilli(nowMs + delaySec * 1000L).toString()
                    )
                }
                is QuotaFetchException.AuthExpired -> {
                    account.copy(
                        authStatus = AuthStatus.AUTH_EXPIRED,
                        backoffUntil = null
                    )
                }
                else -> {
                    val delaySec = computeBackoffSeconds(attempt, null)
                    account.copy(
                        authStatus = AuthStatus.ERROR,
                        backoffUntil = Instant.ofEpochMilli(nowMs + delaySec * 1000L).toString()
                    )
                }
            }
            store.upsertAccountMetadata(updatedAccount)
            markStaleSnapshot(account, err.message ?: "조회 오류")
        }
    }

    private fun markStaleSnapshot(
        account: ProviderAccount,
        errorMsg: String
    ): AccountQuotaSnapshot {
        val existing = store.snapshotsFlow.value[account.accountId]
        val stale = existing?.copy(isStale = true, errorMessage = errorMsg)
            ?: AccountQuotaSnapshot(
                accountId = account.accountId,
                provider = account.provider,
                fetchedAt = Instant.now().toString(),
                windows = emptyList(),
                peakUsedPercent = 0.0,
                isStale = true,
                errorMessage = errorMsg
            )
        store.saveSnapshot(stale)
        return stale
    }

    companion object {
        private const val MANUAL_COOLDOWN_MS = 15_000L

        fun computeBackoffSeconds(attempt: Int, retryAfterSeconds: Long?): Long {
            if (retryAfterSeconds != null) {
                return retryAfterSeconds.coerceAtLeast(60L) + Random.nextLong(0L, 11L)
            }
            val shift = attempt.coerceIn(0, 5)
            val base = min(1800L, 60L * (1L shl shift))
            return base + Random.nextLong(0L, 16L)
        }

        @Volatile
        private var instance: QuotaRepository? = null

        fun getInstance(context: Context): QuotaRepository {
            return instance ?: synchronized(this) {
                instance ?: QuotaRepository(
                    store = SecureAccountStore.getInstance(context.applicationContext)
                ).also { instance = it }
            }
        }
    }
}
