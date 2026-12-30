package com.usagepulse.android

import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.data.KeyValueBackend
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.data.StoreFiles
import com.usagepulse.android.data.VaultKeySource
import java.util.concurrent.ConcurrentHashMap
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

class InMemoryKeyValueBackend : KeyValueBackend {
    private val map = ConcurrentHashMap<String, String>()
    override fun getString(key: String): String? = map[key]
    override fun putString(key: String, value: String) {
        map[key] = value
    }
    override fun remove(key: String) {
        map.remove(key)
    }
    override fun keys(): Set<String> = map.keys.toSet()
    override fun removeAll(keys: Collection<String>) {
        keys.forEach(map::remove)
    }
}

/** Stands for the Android Keystore; [failure] makes it unavailable. */
class TestVaultKeys : VaultKeySource {
    var key: SecretKey? = null
    var failure: Exception? = null

    override fun find(): SecretKey? {
        failure?.let { throw it }
        return key
    }

    override fun create(): SecretKey {
        failure?.let { throw it }
        return KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
    }
}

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
        val files: StoreFiles,
        val vaultKeys: TestVaultKeys,
        val store: SecureAccountStore
    )

    fun createStore(seed: (StoreFiles) -> Unit = {}): TestStoreHandle {
        val files = StoreFiles(
            credentials = InMemoryKeyValueBackend(),
            accounts = InMemoryKeyValueBackend(),
            snapshots = InMemoryKeyValueBackend(),
            settings = InMemoryKeyValueBackend(),
            alerts = InMemoryKeyValueBackend()
        )
        seed(files)
        val vaultKeys = TestVaultKeys()
        return TestStoreHandle(files, vaultKeys, SecureAccountStore(files, vaultKeys))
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
