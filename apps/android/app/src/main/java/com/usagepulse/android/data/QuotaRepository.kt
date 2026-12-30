package com.usagepulse.android.data

import android.content.Context
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ClaudeOrganizationOption
import com.usagepulse.android.core.DEFAULT_CLAUDE_PLAN_PLACEHOLDER
import com.usagepulse.android.core.DiagnosticLog
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.runIsolated
import kotlinx.coroutines.CancellationException
import java.time.Instant
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.max
import kotlin.random.Random

class QuotaRepository(
    val store: SecureAccountStore,
    private val claudeClient: ClaudeQuotaClient = ClaudeQuotaClient(),
    private val clock: () -> Long = System::currentTimeMillis
) {
    private data class RuntimePollMeta(
        var lastAttemptEpochMs: Long = 0L,
        var lastManualEpochMs: Long = 0L,
        /** Failure in the diagnostic log, so that a lasting one is written only once. */
        var loggedError: String? = null
    )

    private val runtimeMap = ConcurrentHashMap<String, RuntimePollMeta>()

    @Volatile
    var onPostRefreshHook: ((Map<String, AccountQuotaSnapshot>) -> Unit)? = null

    fun removeAccountRuntime(accountId: String) {
        runtimeMap.remove(accountId)
    }

    suspend fun refreshAll(
        isManual: Boolean,
        bypassIntervalGate: Boolean = false
    ): List<AccountQuotaSnapshot> {
        val accounts = store.accountsFlow.value
        val intervalMs = store.settingsFlow.value.pollingIntervalMs
        val nowMs = clock()
        val updated = mutableListOf<AccountQuotaSnapshot>()

        for (account in accounts) {
            if (!account.enabled) continue
            if (!isManual && !bypassIntervalGate) {
                val meta = runtimeMap[account.accountId]
                if (meta != null && (nowMs - meta.lastAttemptEpochMs) < intervalMs) {
                    continue
                }
            }
            val snap = runIsolated(TAG, "Account refresh") { refreshAccount(account, isManual) }
            if (snap != null) {
                updated += snap
            }
        }

        if (updated.isNotEmpty()) {
            runPostRefreshHook()
        }
        return updated
    }

    suspend fun refreshAccountById(accountId: String, isManual: Boolean): AccountQuotaSnapshot? {
        val account = store.accountsFlow.value.find { it.accountId == accountId } ?: return null
        val snap = refreshAccount(account, isManual)
        if (snap != null) {
            runPostRefreshHook()
        }
        return snap
    }

    suspend fun listOrganizations(account: ProviderAccount): List<ClaudeOrganizationOption> {
        val credential = store.getCredential(account.provider, account.accountId)
            as? StoredCredential.ClaudeWebCredential
            ?: throw QuotaFetchException.AuthExpired("유효하지 않은 Claude 자격 증명")
        return claudeClient.listOrganizations(credential)
    }

    /**
     * Monitors another organization of the same login. The previous values are dropped at once
     * because they belong to the other organization; the caller refreshes the account.
     */
    fun selectOrganization(accountId: String, organization: ClaudeOrganizationOption) {
        val updated = store.updateAccountIfPresent(accountId) { it.withOrganization(organization) }
            ?: return
        store.saveSnapshotIfAccountExists(
            AccountQuotaSnapshot.staleEmpty(
                accountId = accountId,
                provider = updated.provider,
                errorMessage = "선택한 조직의 한도를 불러오는 중입니다."
            )
        )
        removeAccountRuntime(accountId)
    }

    /**
     * The login or the organization was changed while a request ran, so its answer belongs to the
     * previous one.
     */
    private fun sourceChanged(polled: ProviderAccount): Boolean =
        store.accountsFlow.value
            .find { it.accountId == polled.accountId }
            ?.let { it.organizationId != polled.organizationId } == true

    /** Alerts are secondary: a failure there must not lose the fetched quota or stop polling. */
    private fun runPostRefreshHook() {
        runIsolated(TAG, "Post-refresh hook") {
            onPostRefreshHook?.invoke(store.snapshotsFlow.value)
        }
    }

    /** Writes the result to the diagnostic log when it differs from the previous poll. */
    private fun logPollResult(accountId: String, error: String?) {
        val meta = runtimeMap[accountId] ?: return
        if (meta.loggedError == error) return
        meta.loggedError = error
        DiagnosticLog.log("poll ${accountId.take(8)}: ${error ?: "works again"}")
    }

    private suspend fun refreshAccount(
        account: ProviderAccount,
        isManual: Boolean
    ): AccountQuotaSnapshot? {
        if (!account.enabled || account.provider != ProviderType.CLAUDE) return null
        if (!isManual && account.authStatus == AuthStatus.AUTH_EXPIRED) return null

        val nowMs = clock()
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
            logPollResult(account.accountId, "no saved credential")
            val updated = store.updateAccountIfPresent(account.accountId) { existing ->
                existing.copy(authStatus = AuthStatus.AUTH_EXPIRED)
            } ?: run {
                runtimeMap.remove(account.accountId)
                return null
            }
            return markStaleSnapshot(updated, "암호화 저장소에 인증 정보가 없습니다.")
        }

        return try {
            val webCred = cred as? StoredCredential.ClaudeWebCredential
                ?: throw QuotaFetchException.AuthExpired("유효하지 않은 Claude 자격 증명")
            val res = claudeClient.fetchQuota(account, webCred)
            logPollResult(account.accountId, error = null)
            if (sourceChanged(account)) return null
            val snapshot = res.snapshot
            val updated = store.updateAccountIfPresent(account.accountId) { existing ->
                val resolvedPlan = if (
                    existing.planLabel.isNullOrBlank() ||
                    existing.planLabel == DEFAULT_CLAUDE_PLAN_PLACEHOLDER
                ) {
                    res.discoveredPlanLabel ?: existing.planLabel
                } else {
                    existing.planLabel
                }
                existing.copy(
                    authStatus = AuthStatus.ACTIVE,
                    backoffUntil = null,
                    lastSuccessAt = snapshot.fetchedAt,
                    organizationId = res.discoveredOrgId ?: existing.organizationId,
                    planLabel = resolvedPlan
                )
            } ?: run {
                runtimeMap.remove(account.accountId)
                return null
            }
            if (store.saveSnapshotIfAccountExists(snapshot)) {
                snapshot
            } else {
                runtimeMap.remove(updated.accountId)
                null
            }
        } catch (err: QuotaFetchException) {
            logPollResult(account.accountId, "${err.userMessage}: ${err.message}")
            if (sourceChanged(account)) return null
            val updated = store.updateAccountIfPresent(account.accountId) { existing ->
                when (err) {
                    is QuotaFetchException.RateLimited ->
                        accountWithBackoff(existing, AuthStatus.RATE_LIMITED, nowMs, err.retryAfterSeconds)
                    is QuotaFetchException.AuthExpired ->
                        existing.copy(authStatus = AuthStatus.AUTH_EXPIRED, backoffUntil = null)
                    else ->
                        accountWithBackoff(existing, AuthStatus.ERROR, nowMs, retryAfterSeconds = null)
                }
            } ?: run {
                runtimeMap.remove(account.accountId)
                return null
            }
            markStaleSnapshot(updated, err.userMessage)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            logPollResult(account.accountId, e.toString())
            if (sourceChanged(account)) return null
            val updated = store.updateAccountIfPresent(account.accountId) { existing ->
                accountWithBackoff(existing, AuthStatus.ERROR, nowMs, retryAfterSeconds = null)
            } ?: run {
                runtimeMap.remove(account.accountId)
                return null
            }
            markStaleSnapshot(updated, "예기치 않은 오류 (${e.javaClass.simpleName})")
        }
    }

    private fun accountWithBackoff(
        account: ProviderAccount,
        status: AuthStatus,
        nowMs: Long,
        retryAfterSeconds: Long?
    ): ProviderAccount {
        val delaySec = computeBackoffSeconds(retryAfterSeconds)
        return account.copy(
            authStatus = status,
            backoffUntil = Instant.ofEpochMilli(nowMs + delaySec * 1000L).toString()
        )
    }

    private fun markStaleSnapshot(
        account: ProviderAccount,
        errorMsg: String
    ): AccountQuotaSnapshot? {
        val existing = store.snapshotsFlow.value[account.accountId]
        val stale = existing?.copy(isStale = true, errorMessage = errorMsg)
            ?: AccountQuotaSnapshot.staleEmpty(
                accountId = account.accountId,
                provider = account.provider,
                errorMessage = errorMsg
            )
        return if (store.saveSnapshotIfAccountExists(stale)) {
            stale
        } else {
            runtimeMap.remove(account.accountId)
            null
        }
    }

    companion object {
        private const val TAG = "QuotaRepository"
        private const val MANUAL_COOLDOWN_MS = 15_000L
        private const val MIN_BACKOFF_SECONDS = 60L

        /**
         * Retry delay after a remote poll failure (`PROVIDER_SPECS.md` §3, T15.2 / T16.2 / T17.9,
         * Windows parity): fixed `max(retryAfter ?: 0, 60) + jitter(0..15)` with no growth on
         * consecutive failures. `429` passes `Retry-After` (honoring values > 60s); `5xx`, network,
         * and parse errors pass `null` (fixed 60s + jitter, RP-1 Option A).
         */
        fun computeBackoffSeconds(retryAfterSeconds: Long?): Long =
            max(retryAfterSeconds ?: 0L, MIN_BACKOFF_SECONDS) + Random.nextLong(0L, 16L)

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
