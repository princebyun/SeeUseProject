package com.usagepulse.android.data

import android.content.Context
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.DEFAULT_CLAUDE_PLAN_PLACEHOLDER
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.ResetTimeFormatter
import java.time.Instant
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.max
import kotlin.math.min
import kotlin.random.Random

class QuotaRepository(
    val store: SecureAccountStore,
    private val claudeClient: ClaudeQuotaClient = ClaudeQuotaClient()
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
        val intervalMs = store.settingsFlow.value.pollingIntervalMs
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
        if (!account.enabled || account.provider != ProviderType.CLAUDE) return null
        if (!isManual && account.authStatus == AuthStatus.AUTH_EXPIRED) return null

        val nowMs = System.currentTimeMillis()
        val honorBackoff = !isManual || account.authStatus == AuthStatus.RATE_LIMITED
        if (honorBackoff && !account.backoffUntil.isNullOrBlank()) {
            val untilMs = ResetTimeFormatter.parseIsoInstant(account.backoffUntil)
                ?.toEpochMilli()
                ?: 0L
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
            val webCred = cred as? StoredCredential.ClaudeWebCredential
                ?: throw QuotaFetchException.AuthExpired("유효하지 않은 Claude 자격 증명")
            val res = claudeClient.fetchQuota(account, webCred)
            val snapshot = res.snapshot
            val resolvedPlan = if (
                account.planLabel.isNullOrBlank() ||
                account.planLabel == DEFAULT_CLAUDE_PLAN_PLACEHOLDER
            ) {
                res.discoveredPlanLabel ?: account.planLabel
            } else {
                account.planLabel
            }

            meta.consecutiveFailures = 0
            store.upsertAccountMetadata(
                account.copy(
                    authStatus = AuthStatus.ACTIVE,
                    backoffUntil = null,
                    lastSuccessAt = snapshot.fetchedAt,
                    organizationId = res.discoveredOrgId ?: account.organizationId,
                    planLabel = resolvedPlan
                )
            )
            store.saveSnapshot(snapshot)
            snapshot
        } catch (err: QuotaFetchException) {
            val attempt = meta.consecutiveFailures
            meta.consecutiveFailures = (attempt + 1).coerceAtMost(10)

            val updatedAccount = when (err) {
                is QuotaFetchException.RateLimited ->
                    accountWithBackoff(account, AuthStatus.RATE_LIMITED, nowMs, attempt, err.retryAfterSeconds)
                is QuotaFetchException.AuthExpired ->
                    account.copy(authStatus = AuthStatus.AUTH_EXPIRED, backoffUntil = null)
                else ->
                    accountWithBackoff(account, AuthStatus.ERROR, nowMs, attempt, retryAfterSeconds = null)
            }
            store.upsertAccountMetadata(updatedAccount)
            markStaleSnapshot(account, err.message ?: "조회 오류")
        }
    }

    private fun accountWithBackoff(
        account: ProviderAccount,
        status: AuthStatus,
        nowMs: Long,
        attempt: Int,
        retryAfterSeconds: Long?
    ): ProviderAccount {
        val delaySec = if (status == AuthStatus.RATE_LIMITED) {
            computeRateLimitBackoffSeconds(retryAfterSeconds)
        } else {
            computeErrorBackoffSeconds(attempt)
        }
        return account.copy(
            authStatus = status,
            backoffUntil = Instant.ofEpochMilli(nowMs + delaySec * 1000L).toString()
        )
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
        private const val MIN_BACKOFF_SECONDS = 60L
        private const val MAX_BACKOFF_SECONDS = 1800L

        /**
         * `429` retry delay, PROVIDER_SPECS.md §3 (T15.2, Windows parity):
         * fixed `max(retryAfter ?: 0, 60) + jitter(0..15)` that does not grow with consecutive
         * `429`s (user decision); a longer `Retry-After` is honored as-is.
         */
        fun computeRateLimitBackoffSeconds(retryAfterSeconds: Long?): Long =
            max(retryAfterSeconds ?: 0L, MIN_BACKOFF_SECONDS) + Random.nextLong(0L, 16L)

        /** `5xx` / network backoff: `min(1800, 60 * 2^attempt) + jitter(0..15)`. */
        fun computeErrorBackoffSeconds(attempt: Int): Long {
            val shift = attempt.coerceIn(0, 5)
            return min(MAX_BACKOFF_SECONDS, MIN_BACKOFF_SECONDS * (1L shl shift)) +
                Random.nextLong(0L, 16L)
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
