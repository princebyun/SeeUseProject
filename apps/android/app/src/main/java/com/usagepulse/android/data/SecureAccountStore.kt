package com.usagepulse.android.data

import android.content.Context
import android.content.SharedPreferences
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.util.Log
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.notification.AlertKeys
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.util.concurrent.ConcurrentHashMap
import javax.crypto.AEADBadTagException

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
    fun keys(): Set<String>
    fun removeAll(keys: Collection<String>)
}

class SharedPrefsBackend(private val prefs: SharedPreferences) : KeyValueBackend {
    override fun getString(key: String): String? = prefs.getString(key, null)

    override fun putString(key: String, value: String) {
        prefs.edit().putString(key, value).apply()
    }

    override fun remove(key: String) {
        prefs.edit().remove(key).apply()
    }

    override fun keys(): Set<String> = prefs.all.keys.toSet()

    override fun removeAll(keys: Collection<String>) {
        val editor = prefs.edit()
        keys.forEach(editor::remove)
        editor.apply()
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
    override fun keys(): Set<String> = map.keys.toSet()
    override fun removeAll(keys: Collection<String>) {
        keys.forEach(map::remove)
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

    private val _accountsFlow = MutableStateFlow(readJson<List<ProviderAccount>>(KEY_ACCOUNTS, emptyList()))
    val accountsFlow: StateFlow<List<ProviderAccount>> = _accountsFlow.asStateFlow()

    private val _snapshotsFlow = MutableStateFlow(
        readJson<Map<String, AccountQuotaSnapshot>>(KEY_SNAPSHOTS, emptyMap())
    )
    val snapshotsFlow: StateFlow<Map<String, AccountQuotaSnapshot>> = _snapshotsFlow.asStateFlow()

    private val _settingsFlow = MutableStateFlow(loadSettingsFromDisk())
    val settingsFlow: StateFlow<AndroidAppSettings> = _settingsFlow.asStateFlow()

    init {
        migrateLegacyGeminiDataOnce()
        pruneAlertKeys(System.currentTimeMillis())
    }

    /**
     * Drops alert markers of cycles that ended more than a day ago, and rewrites markers saved
     * before T22.9 with one key per poll, so the metadata file stops growing.
     */
    internal fun pruneAlertKeys(nowEpochMs: Long) {
        val obsolete = metadataStore.keys().filter { storedKey ->
            if (!storedKey.startsWith(ALERT_KEY_PREFIX)) return@filter false
            val key = storedKey.removePrefix(ALERT_KEY_PREFIX)
            val resetMs = ResetTimeFormatter.parseIsoInstant(AlertKeys.resetTimeOf(key))
                ?.toEpochMilli() ?: return@filter false
            val normalized = AlertKeys.normalize(key)
            when {
                resetMs < nowEpochMs - ALERT_KEY_RETENTION_MS -> true
                normalized != key -> {
                    if (!hasAlertFired(normalized)) markAlertFired(normalized)
                    true
                }
                else -> false
            }
        }
        if (obsolete.isNotEmpty()) metadataStore.removeAll(obsolete)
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
            persistAccounts(accounts.filterNot { it.provider == ProviderType.GEMINI })
        }

        if (geminiSnapshotIds.isNotEmpty()) {
            persistSnapshots(snapshots.filterKeys { it !in geminiSnapshotIds })
        }
    }

    private fun vaultKey(provider: ProviderType, accountId: String): String =
        "usagepulse:${provider.name.lowercase()}:$accountId"

    private fun persistAccounts(accounts: List<ProviderAccount>) {
        metadataStore.putString(KEY_ACCOUNTS, json.encodeToString(accounts))
        _accountsFlow.value = accounts
    }

    private fun persistSnapshots(snapshots: Map<String, AccountQuotaSnapshot>) {
        metadataStore.putString(KEY_SNAPSHOTS, json.encodeToString(snapshots))
        _snapshotsFlow.value = snapshots
    }

    private fun persistSettings(settings: AndroidAppSettings) {
        metadataStore.putString(KEY_SETTINGS, json.encodeToString(settings))
        _settingsFlow.value = settings
    }

    private inline fun <reified T> readJson(key: String, default: T): T {
        val raw = metadataStore.getString(key) ?: return default
        return try {
            json.decodeFromString<T>(raw)
        } catch (_: Exception) {
            default
        }
    }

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
        return try {
            // EncryptedSharedPreferences throws SecurityException for a value it cannot decrypt.
            val raw = secretVault.getString(vaultKey(provider, accountId)) ?: return null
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
        persistAccounts(current)
        return account
    }

    /**
     * Updates an existing account in place and persists `accounts_v1` (AD-2).
     * Returns `null` without writing when [accountId] is absent (e.g., deleted concurrently),
     * preventing in-flight refreshes from resurrecting removed accounts as ghost cards.
     */
    @Synchronized
    fun updateAccountIfPresent(
        accountId: String,
        transform: (ProviderAccount) -> ProviderAccount
    ): ProviderAccount? {
        val current = _accountsFlow.value.toMutableList()
        val idx = current.indexOfFirst { it.accountId == accountId }
        if (idx < 0) return null
        val updated = transform(current[idx])
        current[idx] = updated
        persistAccounts(current)
        return updated
    }

    @Synchronized
    fun deleteAccount(accountId: String): Boolean {
        val current = _accountsFlow.value.toMutableList()
        val target = current.find { it.accountId == accountId } ?: return false
        secretVault.remove(vaultKey(target.provider, accountId))
        current.removeAll { it.accountId == accountId }
        persistAccounts(current)

        val nextSnaps = _snapshotsFlow.value.toMutableMap()
        if (nextSnaps.remove(accountId) != null) {
            persistSnapshots(nextSnaps)
        }
        clearAlertFired("auth_expired:$accountId")
        return true
    }

    @Synchronized
    fun saveSnapshot(snapshot: AccountQuotaSnapshot) {
        val next = _snapshotsFlow.value.toMutableMap()
        next[snapshot.accountId] = snapshot
        persistSnapshots(next)
    }

    /**
     * Persists [snapshot] only if its account still exists in `accounts_v1` (AD-2).
     * Returns `false` without writing if the account was deleted.
     */
    @Synchronized
    fun saveSnapshotIfAccountExists(snapshot: AccountQuotaSnapshot): Boolean {
        if (_accountsFlow.value.none { it.accountId == snapshot.accountId }) {
            return false
        }
        val next = _snapshotsFlow.value.toMutableMap()
        next[snapshot.accountId] = snapshot
        persistSnapshots(next)
        return true
    }

    @Synchronized
    fun updateSettings(settings: AndroidAppSettings): AndroidAppSettings {
        val safe = settings.normalized()
        persistSettings(safe)
        return safe
    }

    fun hasAlertFired(dedupKey: String): Boolean =
        metadataStore.getString(ALERT_KEY_PREFIX + dedupKey) == "1"

    fun markAlertFired(dedupKey: String) {
        metadataStore.putString(ALERT_KEY_PREFIX + dedupKey, "1")
    }

    fun clearAlertFired(dedupKey: String) {
        metadataStore.remove(ALERT_KEY_PREFIX + dedupKey)
    }

    /**
     * Atomically marks [dedupKey] as fired and returns `true` only if it had not fired before.
     */
    @Synchronized
    fun markAlertFiredIfNew(dedupKey: String): Boolean {
        if (hasAlertFired(dedupKey)) return false
        markAlertFired(dedupKey)
        return true
    }

    /**
     * Runs [post] once per [dedupKey] and keeps it marked as fired only when [post] really posted
     * the notification, so an alert blocked by a missing permission is delivered later instead of
     * being lost (AN-5). Returns `true` when it was posted now.
     */
    inline fun fireAlertOnce(dedupKey: String, post: () -> Boolean): Boolean {
        if (!markAlertFiredIfNew(dedupKey)) return false
        var posted = false
        try {
            posted = post()
        } finally {
            if (!posted) clearAlertFired(dedupKey)
        }
        return posted
    }

    private fun loadSettingsFromDisk(): AndroidAppSettings {
        val raw = metadataStore.getString(KEY_SETTINGS) ?: return AndroidAppSettings()
        return try {
            val decoded = json.decodeFromString<AndroidAppSettings>(raw)
            val normalized = decoded.normalized()
            if (normalized.statusBarMode != decoded.statusBarMode) {
                metadataStore.putString(KEY_SETTINGS, json.encodeToString(normalized))
            }
            normalized
        } catch (_: Exception) {
            AndroidAppSettings()
        }
    }

    companion object {
        private const val TAG = "SecureAccountStore"
        private const val VAULT_PREFS_NAME = "usagepulse_encrypted_credentials"
        private const val MAX_CAUSE_DEPTH = 10
        private const val ALERT_KEY_PREFIX = "alert:"
        private const val ALERT_KEY_RETENTION_MS = 24 * 60 * 60_000L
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
            val secretVault = openVaultOrFallback(
                open = { openEncryptedVault(appContext) },
                reset = { appContext.deleteSharedPreferences(VAULT_PREFS_NAME) }
            )
            val metadataPrefs = appContext.getSharedPreferences(
                "usagepulse_metadata_store",
                Context.MODE_PRIVATE
            )
            return SecureAccountStore(
                secretVault = secretVault,
                metadataStore = SharedPrefsBackend(metadataPrefs)
            )
        }

        private fun openEncryptedVault(appContext: Context): KeyValueBackend {
            val masterKey = MasterKey.Builder(appContext)
                .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
                .build()
            return SharedPrefsBackend(
                EncryptedSharedPreferences.create(
                    appContext,
                    VAULT_PREFS_NAME,
                    masterKey,
                    EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
                    EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM
                )
            )
        }

        /**
         * Opens the credential vault without ever crashing the app (XS-2):
         * - Undecryptable vault (its Keystore key is gone): [reset] it once, so the accounts stay
         *   listed and only ask for a new login.
         * - Any other failure (e.g. Keystore temporarily unavailable): keep the file untouched and
         *   use an in-memory vault until the next app start.
         */
        internal fun openVaultOrFallback(
            open: () -> KeyValueBackend,
            reset: () -> Unit
        ): KeyValueBackend {
            try {
                return open()
            } catch (e: Exception) {
                Log.w(TAG, "Credential vault could not be opened: ${e.javaClass.simpleName}")
                if (!isUndecryptable(e)) return InMemoryKeyValueBackend()
            }
            return try {
                reset()
                open()
            } catch (e: Exception) {
                Log.w(TAG, "Credential vault reset failed: ${e.javaClass.simpleName}")
                InMemoryKeyValueBackend()
            }
        }

        private fun isUndecryptable(error: Throwable): Boolean =
            generateSequence(error) { it.cause }.take(MAX_CAUSE_DEPTH).any {
                it is AEADBadTagException ||
                    it is KeyPermanentlyInvalidatedException ||
                    // Shaded protobuf class inside Tink: the stored keyset itself is corrupt.
                    it.javaClass.simpleName == "InvalidProtocolBufferException"
            }
    }
}
