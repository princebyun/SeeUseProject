package com.usagepulse.android.ui.dashboard

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.usagepulse.android.auth.GeminiAppAuthManager
import com.usagepulse.android.auth.PendingGeminiLogin
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.data.QuotaRepository
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.data.StoredCredential
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.time.Instant
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException

class UsagePulseViewModel(application: Application) : AndroidViewModel(application) {

    private val store = SecureAccountStore.getInstance(application)
    private val repository = QuotaRepository.getInstance(application)
    private val geminiAuthManager = GeminiAppAuthManager(store)

    val accountsFlow: StateFlow<List<ProviderAccount>> = store.accountsFlow
    val snapshotsFlow: StateFlow<Map<String, AccountQuotaSnapshot>> = store.snapshotsFlow
    val settingsFlow: StateFlow<AndroidAppSettings> = store.settingsFlow

    private val _isRefreshing = MutableStateFlow(false)
    val isRefreshing: StateFlow<Boolean> = _isRefreshing.asStateFlow()

    private val _statusBanner = MutableStateFlow<String?>(null)
    val statusBanner: StateFlow<String?> = _statusBanner.asStateFlow()

    private val _nowEpochMs = MutableStateFlow(System.currentTimeMillis())
    val nowEpochMs: StateFlow<Long> = _nowEpochMs.asStateFlow()

    private var pendingGeminiLogin: PendingGeminiLogin? = null
    private var geminiLoginJob: Job? = null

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
        val next = transform(settingsFlow.value)
        store.updateSettings(next)
    }

    fun refreshAll(isManual: Boolean = true) {
        viewModelScope.launch {
            _isRefreshing.value = true
            try {
                repository.refreshAll(isManual = isManual)
                _nowEpochMs.value = System.currentTimeMillis()
            } finally {
                _isRefreshing.value = false
            }
        }
    }

    fun refreshAccount(accountId: String) {
        viewModelScope.launch {
            _isRefreshing.value = true
            try {
                repository.refreshAccountById(accountId, isManual = true)
                _nowEpochMs.value = System.currentTimeMillis()
            } finally {
                _isRefreshing.value = false
            }
        }
    }

    fun registerClaudeWebSession(alias: String, sessionKey: String) {
        val accountId = UUID.randomUUID().toString()
        val account = ProviderAccount(
            accountId = accountId,
            provider = ProviderType.CLAUDE,
            alias = alias.trim().ifEmpty { "Personal" },
            emailOrIdentifier = "claude.ai 보안 세션",
            authMethod = AuthMethod.WEB_SESSION,
            planLabel = "Claude Pro / Max",
            enabled = true,
            authStatus = AuthStatus.ACTIVE,
            createdAt = Instant.now().toString()
        )
        store.upsertAccountWithCredential(
            account = account,
            credential = StoredCredential.ClaudeWebCredential(sessionKey = sessionKey)
        )
        _statusBanner.value = "${account.alias} (Claude) 계정이 Keystore에 암호화 저장되었습니다."
        refreshAccount(accountId)
    }

    /**
     * Starts a Gemini login and returns the Google authorization URL to open in Chrome Custom
     * Tabs, or `null` (with a banner) if the loopback receiver could not start. The redirect is
     * awaited in the background; a new login replaces one still pending.
     */
    suspend fun beginGeminiLogin(alias: String): String? {
        val pending = try {
            geminiAuthManager.startLogin()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            _statusBanner.value = "Gemini 로그인 준비 오류: ${e.message ?: e.javaClass.simpleName}"
            return null
        }
        cancelPendingGeminiLogin()
        pendingGeminiLogin = pending
        val normalizedAlias = alias.trim().ifEmpty { "Personal" }
        geminiLoginJob = viewModelScope.launch {
            var showsSpinner = false
            try {
                geminiAuthManager.completeLogin(
                    pending = pending,
                    alias = normalizedAlias,
                    onAuthorizationCodeReceived = {
                        showsSpinner = true
                        _isRefreshing.value = true
                    }
                ).onSuccess { account ->
                    _statusBanner.value = "${account.alias} (Gemini) 계정이 연결되었습니다."
                    repository.refreshAccountById(account.accountId, isManual = true)
                    _nowEpochMs.value = System.currentTimeMillis()
                }.onFailure { err ->
                    _statusBanner.value =
                        "Gemini 로그인 오류: ${err.message ?: err.javaClass.simpleName}"
                }
            } finally {
                if (showsSpinner) _isRefreshing.value = false
                if (pendingGeminiLogin === pending) pendingGeminiLogin = null
            }
        }
        return pending.authorizationUrl
    }

    /** No browser could open the Google login page. */
    fun onGeminiBrowserUnavailable() {
        cancelPendingGeminiLogin()
        _statusBanner.value =
            "Google 로그인 페이지를 열 브라우저가 없습니다. Chrome 등 브라우저를 설치하거나 사용 설정해 주세요."
    }

    private fun cancelPendingGeminiLogin() {
        geminiLoginJob?.cancel()
        geminiLoginJob = null
        pendingGeminiLogin?.cancel()
        pendingGeminiLogin = null
    }

    override fun onCleared() {
        cancelPendingGeminiLogin()
        super.onCleared()
    }

    fun deleteAccount(accountId: String) {
        store.deleteAccount(accountId)
        _statusBanner.value = "계정 및 암호화된 인증 정보가 삭제되었습니다."
    }
}
