package com.usagepulse.android

import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.data.InMemoryKeyValueBackend
import com.usagepulse.android.data.SecureAccountStore

object TestFixtures {
    fun sampleAccount(
        accountId: String = "c-1",
        alias: String = "Personal",
        emailOrIdentifier: String? = null,
        organizationId: String? = null,
        planLabel: String? = "Claude Max (5x)",
        enabled: Boolean = true,
        authStatus: AuthStatus = AuthStatus.ACTIVE,
        createdAt: String = "2026-12-07T03:00:00Z"
    ): ProviderAccount = ProviderAccount(
        accountId = accountId,
        provider = ProviderType.CLAUDE,
        alias = alias,
        emailOrIdentifier = emailOrIdentifier,
        organizationId = organizationId,
        authMethod = AuthMethod.WEB_SESSION,
        planLabel = planLabel,
        enabled = enabled,
        authStatus = authStatus,
        createdAt = createdAt
    )

    fun sampleSnapshot(
        accountId: String = "c-1",
        fetchedAt: String = "2026-12-07T03:10:00Z",
        windows: List<QuotaWindow> = emptyList(),
        peakUsedPercent: Double = windows.maxOfOrNull { it.usedPercent } ?: 0.0,
        isStale: Boolean = false,
        errorMessage: String? = null
    ): AccountQuotaSnapshot = AccountQuotaSnapshot(
        accountId = accountId,
        provider = ProviderType.CLAUDE,
        fetchedAt = fetchedAt,
        windows = windows,
        peakUsedPercent = peakUsedPercent,
        isStale = isStale,
        errorMessage = errorMessage
    )

    data class TestStoreHandle(
        val secretBackend: InMemoryKeyValueBackend,
        val metadataBackend: InMemoryKeyValueBackend,
        val store: SecureAccountStore
    )

    fun createStore(
        seed: (secret: InMemoryKeyValueBackend, metadata: InMemoryKeyValueBackend) -> Unit = { _, _ -> }
    ): TestStoreHandle {
        val secret = InMemoryKeyValueBackend()
        val metadata = InMemoryKeyValueBackend()
        seed(secret, metadata)
        return TestStoreHandle(
            secretBackend = secret,
            metadataBackend = metadata,
            store = SecureAccountStore(secret, metadata)
        )
    }

    fun legacySettingsJson(
        statusBarMode: String,
        pollingIntervalSeconds: Long
    ): String = """
        {
          "quotaDisplayMode": "remaining",
          "compactResetMode": "countdown",
          "pollingIntervalSeconds": $pollingIntervalSeconds,
          "statusBarEnabled": true,
          "statusBarMode": "$statusBarMode",
          "thresholdAlertsEnabled": false,
          "resetCompletedAlertsEnabled": true
        }
    """.trimIndent()
}
