package com.usagepulse.android.ui.dashboard

import android.app.Application
import android.content.Intent
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.usagepulse.android.auth.GeminiAppAuthManager
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.data.QuotaRepository
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.data.StoredCredential
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.time.Instant
import java.util.UUID

class UsagePulseViewModel(application: Application) : AndroidViewModel(application) {

    private val store = SecureAccountStore.getInstance(application)
    private val repository = QuotaRepository.getInstance(application)
    private val geminiAuthManager = GeminiAppAuthManager(application, store)

    val accountsFlow: StateFlow<List<ProviderAccount>> = store.accountsFlow
    val snapshotsFlow: StateFlow<Map<String, AccountQuotaSnapshot>> = store.snapshotsFlow
    val settingsFlow: StateFlow<AndroidAppSettings> = store.settingsFlow

    private val _isRefreshing = MutableStateFlow(false)
    val isRefreshing: StateFlow<Boolean> = _isRefreshing.asStateFlow()

    private val _statusBanner = MutableStateFlow<String?>(null)
    val statusBanner: StateFlow<String?> = _statusBanner.asStateFlow()

    private val _nowEpochMs = MutableStateFlow(System.currentTimeMillis())
    val nowEpochMs: StateFlow<Long> = _nowEpochMs.asStateFlow()

    private var pendingGeminiAlias: String = "Personal"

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

    fun prepareGeminiPkceIntent(alias: String): Intent {
        pendingGeminiAlias = alias.trim().ifEmpty { "Personal" }
        return geminiAuthManager.buildAuthIntent()
    }

    fun completeGeminiPkceCallback(resultIntent: Intent?) {
        viewModelScope.launch {
            _isRefreshing.value = true
            try {
                val res = geminiAuthManager.handleAuthorizationCallback(
                    resultIntent = resultIntent,
                    alias = pendingGeminiAlias
                )
                res.onSuccess { account ->
                    _statusBanner.value = "${account.alias} (Gemini) 계정이 연결되었습니다."
                    repository.refreshAccountById(account.accountId, isManual = true)
                }.onFailure { err ->
                    _statusBanner.value = "Gemini 로그인 오류: ${err.message}"
                }
            } finally {
                _isRefreshing.value = false
            }
        }
    }

    fun deleteAccount(accountId: String) {
        store.deleteAccount(accountId)
        _statusBanner.value = "계정 및 암호화된 인증 정보가 삭제되었습니다."
    }
}
