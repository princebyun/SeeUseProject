package com.usagepulse.android.ui.dashboard

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ClaudeOrganizationOption
import com.usagepulse.android.core.DEFAULT_ACCOUNT_ALIAS
import com.usagepulse.android.core.DEFAULT_CLAUDE_PLAN_PLACEHOLDER
import com.usagepulse.android.core.DiagnosticLog
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.data.QuotaFetchException
import com.usagepulse.android.data.QuotaRepository
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.data.StoredCredential
import com.usagepulse.android.data.VaultUnavailableException
import com.usagepulse.android.notification.NotificationAccess
import com.usagepulse.android.notification.QuotaAlertEvaluator
import com.usagepulse.android.notification.QuotaAlertManager
import com.usagepulse.android.sync.QuotaSyncCoordinator
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.time.Instant
import java.util.UUID
import java.util.concurrent.atomic.AtomicInteger

/** Organization selection of one account: loading until [organizations] or [error] is set. */
data class OrganizationChooser(
    val accountId: String,
    val organizations: List<ClaudeOrganizationOption>? = null,
    val error: String? = null
)

class UsagePulseViewModel(application: Application) : AndroidViewModel(application) {

    private val appContext = application.applicationContext
    private val store = SecureAccountStore.getInstance(appContext)

    val accountsFlow: StateFlow<List<ProviderAccount>> = store.accountsFlow
    val snapshotsFlow: StateFlow<Map<String, AccountQuotaSnapshot>> = store.snapshotsFlow
    val settingsFlow: StateFlow<AndroidAppSettings> = store.settingsFlow

    private val activeRefreshCount = AtomicInteger(0)
    private val _isRefreshing = MutableStateFlow(false)
    val isRefreshing: StateFlow<Boolean> = _isRefreshing.asStateFlow()

    private val _statusBanner = MutableStateFlow<String?>(null)
    val statusBanner: StateFlow<String?> = _statusBanner.asStateFlow()

    private val _notificationAccess = MutableStateFlow(NotificationAccess.current(appContext))
    val notificationAccess: StateFlow<NotificationAccess> = _notificationAccess.asStateFlow()

    /** Call when the app returns to the foreground: the user may have changed system settings. */
    fun refreshNotificationAccess() {
        _notificationAccess.value = NotificationAccess.current(appContext)
    }

    private val _nowEpochMs = MutableStateFlow(System.currentTimeMillis())
    val nowEpochMs: StateFlow<Long> = _nowEpochMs.asStateFlow()

    private val _reloginAccountId = MutableStateFlow<String?>(null)
    val reloginAccountId: StateFlow<String?> = _reloginAccountId.asStateFlow()

    /** Ignores accounts that no longer exist, for example from a notification posted earlier. */
    fun requestRelogin(accountId: String) {
        if (accountsFlow.value.any { it.accountId == accountId }) {
            _reloginAccountId.value = accountId
        } else {
            _statusBanner.value = "이미 삭제된 계정입니다."
        }
    }

    fun consumeReloginRequest() {
        _reloginAccountId.value = null
    }

    private val _organizationChooser = MutableStateFlow<OrganizationChooser?>(null)
    val organizationChooser: StateFlow<OrganizationChooser?> = _organizationChooser.asStateFlow()
    private var organizationJob: Job? = null

    /** Also retries after a failure. */
    fun openOrganizationChooser(accountId: String) {
        val account = accountsFlow.value.find { it.accountId == accountId } ?: return
        organizationJob?.cancel()
        _organizationChooser.value = OrganizationChooser(accountId)
        organizationJob = viewModelScope.launch {
            _organizationChooser.value = try {
                val organizations = QuotaRepository.getInstance(appContext).listOrganizations(account)
                OrganizationChooser(accountId, organizations = organizations)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                val cause = (e as? QuotaFetchException)?.userMessage ?: e.javaClass.simpleName
                OrganizationChooser(
                    accountId,
                    error = "조직 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요. ($cause)"
                )
            }
        }
    }

    fun closeOrganizationChooser() {
        organizationJob?.cancel()
        _organizationChooser.value = null
    }

    fun selectOrganization(accountId: String, organization: ClaudeOrganizationOption) {
        closeOrganizationChooser()
        cancelResetAlarms(accountId)
        QuotaRepository.getInstance(appContext).selectOrganization(accountId, organization)
        refreshAccount(accountId)
    }

    /** A paused account is not polled and raises no alerts (UI_DATA_SPEC.md §7.4). */
    fun setAccountEnabled(accountId: String, enabled: Boolean) {
        store.updateAccountIfPresent(accountId) { it.copy(enabled = enabled) } ?: return
        if (enabled) {
            QuotaRepository.getInstance(appContext).removeAccountRuntime(accountId)
            refreshAccount(accountId)
        } else {
            cancelResetAlarms(accountId)
            viewModelScope.launch { QuotaSyncCoordinator.notifyDataChanged(appContext) }
        }
    }

    private fun cancelResetAlarms(accountId: String) {
        QuotaAlertManager.cancelResetAlarmsForAccount(
            appContext,
            accountId,
            store.snapshotsFlow.value[accountId]
        )
    }

    init {
        // Live 30s ticker so reset countdowns and Pace Markers stay accurate
        viewModelScope.launch {
            while (isActive) {
                delay(30_000L)
                _nowEpochMs.value = System.currentTimeMillis()
            }
        }
        refreshAll(isManual = false)
    }

    fun dismissBanner() {
        _statusBanner.value = null
    }

    fun updateSettings(transform: (AndroidAppSettings) -> AndroidAppSettings) {
        viewModelScope.launch {
            QuotaSyncCoordinator.applySettings(appContext, transform)
        }
    }

    private fun launchRefresh(block: suspend () -> Unit) {
        viewModelScope.launch {
            activeRefreshCount.incrementAndGet()
            _isRefreshing.value = true
            try {
                block()
                _nowEpochMs.value = System.currentTimeMillis()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                DiagnosticLog.failure(TAG, "Refresh", e)
                _statusBanner.value = "새로고침 중 오류가 발생했습니다. 잠시 후 다시 시도해 주세요."
            } finally {
                if (activeRefreshCount.decrementAndGet() <= 0) {
                    activeRefreshCount.set(0)
                    _isRefreshing.value = false
                }
            }
        }
    }

    fun refreshAll(isManual: Boolean = true) {
        launchRefresh {
            QuotaSyncCoordinator.refreshAll(appContext, isManual = isManual)
        }
    }

    fun refreshAccount(accountId: String) {
        launchRefresh {
            QuotaSyncCoordinator.refreshAccount(appContext, accountId, isManual = true)
        }
    }

    fun registerClaudeWebSession(
        alias: String,
        sessionKey: String,
        reloginAccountId: String? = null
    ) {
        val existing = reloginAccountId?.let { id ->
            store.accountsFlow.value.find { it.accountId == id }
        }
        val account = existing?.withRenewedSession(alias) ?: ProviderAccount(
            accountId = UUID.randomUUID().toString(),
            provider = ProviderType.CLAUDE,
            alias = alias.trim().ifEmpty { DEFAULT_ACCOUNT_ALIAS },
            emailOrIdentifier = "claude.ai 보안 세션",
            authMethod = AuthMethod.WEB_SESSION,
            planLabel = DEFAULT_CLAUDE_PLAN_PLACEHOLDER,
            enabled = true,
            authStatus = AuthStatus.ACTIVE,
            createdAt = Instant.now().toString()
        )
        try {
            store.upsertAccountWithCredential(
                account = account,
                credential = StoredCredential.ClaudeWebCredential(sessionKey = sessionKey)
            )
        } catch (e: VaultUnavailableException) {
            DiagnosticLog.failure(TAG, "Saving the login", e)
            _statusBanner.value =
                "보안 저장소를 사용할 수 없어 로그인을 저장하지 못했습니다. 잠시 후 다시 로그인해 주세요."
            return
        }
        // The new login may show other limits: a fresh snapshot schedules the alarms again.
        existing?.let { cancelResetAlarms(it.accountId) }
        store.clearAlertFired(QuotaAlertEvaluator.buildAuthExpiredDedupKey(account.accountId))
        QuotaAlertManager.cancelAuthExpiredNotification(appContext, account.accountId)
        _statusBanner.value = if (existing != null) {
            "${account.aliasWithProvider} 세션이 갱신되었습니다."
        } else {
            "${account.aliasWithProvider} 계정이 Keystore에 암호화 저장되었습니다."
        }
        refreshAccount(account.accountId)
    }

    fun deleteAccount(accountId: String) {
        cancelResetAlarms(accountId)
        QuotaAlertManager.cancelAuthExpiredNotification(appContext, accountId)
        store.deleteAccount(accountId)
        QuotaRepository.getInstance(appContext).removeAccountRuntime(accountId)
        viewModelScope.launch {
            QuotaSyncCoordinator.notifyDataChanged(appContext)
        }
        _statusBanner.value = "계정 및 암호화된 인증 정보가 삭제되었습니다."
    }

    private companion object {
        const val TAG = "UsagePulseViewModel"
    }
}
