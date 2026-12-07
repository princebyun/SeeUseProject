package com.usagepulse.android.data

import android.content.Context
import android.content.SharedPreferences
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.StatusBarHeaderMode
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.util.concurrent.ConcurrentHashMap

@Serializable
sealed interface StoredCredential {

    @Serializable
    @SerialName("claude_web")
    data class ClaudeWebCredential(
        val sessionKey: String
    ) : StoredCredential {
        override fun toString(): String = "ClaudeWebCredential(sessionKey=[REDACTED])"
    }
}

interface KeyValueBackend {
    fun getString(key: String): String?
    fun putString(key: String, value: String)
    fun remove(key: String)
}

class SharedPrefsBackend(private val prefs: SharedPreferences) : KeyValueBackend {
    override fun getString(key: String): String? = prefs.getString(key, null)

    override fun putString(key: String, value: String) {
        prefs.edit().putString(key, value).apply()
    }

    override fun remove(key: String) {
        prefs.edit().remove(key).apply()
    }
}

class InMemoryKeyValueBackend : KeyValueBackend {
    private val map = ConcurrentHashMap<String, String>()
    override fun getString(key: String): String? = map[key]
    override fun putString(key: String, value: String) {
        map[key] = value
    }
    override fun remove(key: String) {
        map.remove(key)
    }
}

class SecureAccountStore(
    private val secretVault: KeyValueBackend,
    private val metadataStore: KeyValueBackend
) {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    private val _accountsFlow = MutableStateFlow(loadAccountsFromDisk())
    val accountsFlow: StateFlow<List<ProviderAccount>> = _accountsFlow.asStateFlow()

    private val _snapshotsFlow = MutableStateFlow(loadSnapshotsFromDisk())
    val snapshotsFlow: StateFlow<Map<String, AccountQuotaSnapshot>> = _snapshotsFlow.asStateFlow()

    private val _settingsFlow = MutableStateFlow(loadSettingsFromDisk())
    val settingsFlow: StateFlow<AndroidAppSettings> = _settingsFlow.asStateFlow()

    init {
        migrateLegacyGeminiDataOnce()
    }

    @Suppress("DEPRECATION")
    private fun migrateLegacyGeminiDataOnce() {
        val accounts = _accountsFlow.value
        val geminiAccountIds = accounts
            .filter { it.provider == ProviderType.GEMINI }
            .map { it.accountId }
            .toSet()

        val snapshots = _snapshotsFlow.value
        val geminiSnapshotIds = snapshots
            .filter { (id, snap) -> snap.provider == ProviderType.GEMINI || id in geminiAccountIds }
            .keys

        val idsToPurge = geminiAccountIds + geminiSnapshotIds
        if (idsToPurge.isNotEmpty()) {
            // Delete legacy Gemini credentials directly by vault key without decoding gemini_pkce blobs.
            for (accountId in idsToPurge) {
                secretVault.remove(vaultKey(ProviderType.GEMINI, accountId))
            }
        }

        if (geminiAccountIds.isNotEmpty()) {
            val remainingAccounts = accounts.filterNot { it.provider == ProviderType.GEMINI }
            metadataStore.putString(KEY_ACCOUNTS, json.encodeToString(remainingAccounts))
            _accountsFlow.value = remainingAccounts
        }

        if (geminiSnapshotIds.isNotEmpty()) {
            val remainingSnapshots = snapshots.filterKeys { it !in geminiSnapshotIds }
            metadataStore.putString(KEY_SNAPSHOTS, json.encodeToString(remainingSnapshots))
            _snapshotsFlow.value = remainingSnapshots
        }
    }

    private fun vaultKey(provider: ProviderType, accountId: String): String =
        "usagepulse:${provider.name.lowercase()}:$accountId"

    @Synchronized
    fun upsertAccountWithCredential(
        account: ProviderAccount,
        credential: StoredCredential
    ): ProviderAccount {
        secretVault.putString(
            vaultKey(account.provider, account.accountId),
            json.encodeToString(credential)
        )
        return upsertAccountMetadata(account)
    }

    @Synchronized
    fun updateCredential(provider: ProviderType, accountId: String, credential: StoredCredential) {
        secretVault.putString(vaultKey(provider, accountId), json.encodeToString(credential))
    }

    fun getCredential(provider: ProviderType, accountId: String): StoredCredential? {
        val raw = secretVault.getString(vaultKey(provider, accountId)) ?: return null
        return try {
            json.decodeFromString<StoredCredential>(raw)
        } catch (_: Exception) {
            null
        }
    }

    @Synchronized
    fun upsertAccountMetadata(account: ProviderAccount): ProviderAccount {
        val current = _accountsFlow.value.toMutableList()
        val idx = current.indexOfFirst { it.accountId == account.accountId }
        if (idx >= 0) {
            current[idx] = account
        } else {
            current.add(account)
        }
        metadataStore.putString(KEY_ACCOUNTS, json.encodeToString(current))
        _accountsFlow.value = current
        return account
    }

    @Synchronized
    fun deleteAccount(accountId: String): Boolean {
        val current = _accountsFlow.value.toMutableList()
        val target = current.find { it.accountId == accountId } ?: return false
        secretVault.remove(vaultKey(target.provider, accountId))
        current.removeAll { it.accountId == accountId }
        metadataStore.putString(KEY_ACCOUNTS, json.encodeToString(current))
        _accountsFlow.value = current

        val nextSnaps = _snapshotsFlow.value.toMutableMap()
        if (nextSnaps.remove(accountId) != null) {
            metadataStore.putString(KEY_SNAPSHOTS, json.encodeToString(nextSnaps))
            _snapshotsFlow.value = nextSnaps
        }
        return true
    }

    @Synchronized
    fun saveSnapshot(snapshot: AccountQuotaSnapshot) {
        val next = _snapshotsFlow.value.toMutableMap()
        next[snapshot.accountId] = snapshot
        metadataStore.putString(KEY_SNAPSHOTS, json.encodeToString(next))
        _snapshotsFlow.value = next
    }

    @Synchronized
    fun updateSettings(settings: AndroidAppSettings): AndroidAppSettings {
        val safe = settings.copy(
            pollingIntervalSeconds = settings.pollingIntervalSeconds.coerceAtLeast(60L),
            statusBarMode = StatusBarHeaderMode.SINGLE_PEAK
        )
        metadataStore.putString(KEY_SETTINGS, json.encodeToString(safe))
        _settingsFlow.value = safe
        return safe
    }

    fun hasAlertFired(dedupKey: String): Boolean =
        metadataStore.getString("alert:$dedupKey") == "1"

    fun markAlertFired(dedupKey: String) {
        metadataStore.putString("alert:$dedupKey", "1")
    }

    private fun loadAccountsFromDisk(): List<ProviderAccount> {
        val raw = metadataStore.getString(KEY_ACCOUNTS) ?: return emptyList()
        return try {
            json.decodeFromString<List<ProviderAccount>>(raw)
        } catch (_: Exception) {
            emptyList()
        }
    }

    private fun loadSnapshotsFromDisk(): Map<String, AccountQuotaSnapshot> {
        val raw = metadataStore.getString(KEY_SNAPSHOTS) ?: return emptyMap()
        return try {
            json.decodeFromString<Map<String, AccountQuotaSnapshot>>(raw)
        } catch (_: Exception) {
            emptyMap()
        }
    }

    @Suppress("DEPRECATION")
    private fun loadSettingsFromDisk(): AndroidAppSettings {
        val raw = metadataStore.getString(KEY_SETTINGS) ?: return AndroidAppSettings()
        return try {
            val decoded = json.decodeFromString<AndroidAppSettings>(raw)
            val normalized = decoded.copy(
                pollingIntervalSeconds = decoded.pollingIntervalSeconds.coerceAtLeast(60L),
                statusBarMode = if (decoded.statusBarMode == StatusBarHeaderMode.DUAL_CLAUDE_GEMINI) {
                    StatusBarHeaderMode.SINGLE_PEAK
                } else {
                    decoded.statusBarMode
                }
            )
            if (normalized.statusBarMode != decoded.statusBarMode) {
                metadataStore.putString(KEY_SETTINGS, json.encodeToString(normalized))
            }
            normalized
        } catch (_: Exception) {
            AndroidAppSettings()
        }
    }

    companion object {
        private const val KEY_ACCOUNTS = "accounts_v1"
        private const val KEY_SNAPSHOTS = "snapshots_v1"
        private const val KEY_SETTINGS = "settings_v1"

        @Volatile
        private var instance: SecureAccountStore? = null

        fun getInstance(context: Context): SecureAccountStore {
            return instance ?: synchronized(this) {
                instance ?: createAndroidKeystoreInstance(context.applicationContext).also {
                    instance = it
                }
            }
        }

        private fun createAndroidKeystoreInstance(appContext: Context): SecureAccountStore {
            val masterKey = MasterKey.Builder(appContext)
                .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
                .build()

            val encryptedVaultPrefs = EncryptedSharedPreferences.create(
                appContext,
                "usagepulse_encrypted_credentials",
                masterKey,
                EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
                EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM
            )
            val metadataPrefs = appContext.getSharedPreferences(
                "usagepulse_metadata_store",
                Context.MODE_PRIVATE
            )
            return SecureAccountStore(
                secretVault = SharedPrefsBackend(encryptedVaultPrefs),
                metadataStore = SharedPrefsBackend(metadataPrefs)
            )
        }
    }
}
