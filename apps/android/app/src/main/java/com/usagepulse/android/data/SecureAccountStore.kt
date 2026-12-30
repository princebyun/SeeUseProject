package com.usagepulse.android.data

import android.content.Context
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.DiagnosticLog
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.notification.AlertKeys
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonArray

/** Accounts, their logins and last values, the settings and which alerts were already shown. */
class SecureAccountStore(
    private val files: StoreFiles,
    vaultKeys: VaultKeySource = AndroidKeystoreKey
) {
    private val vault = CredentialVault(files.credentials, vaultKeys)
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    private val _accountsFlow = MutableStateFlow(loadAccounts())
    val accountsFlow: StateFlow<List<ProviderAccount>> = _accountsFlow.asStateFlow()

    private val _snapshotsFlow = MutableStateFlow(loadSnapshots())
    val snapshotsFlow: StateFlow<Map<String, AccountQuotaSnapshot>> = _snapshotsFlow.asStateFlow()

    private val _settingsFlow = MutableStateFlow(loadSettings())
    val settingsFlow: StateFlow<AndroidAppSettings> = _settingsFlow.asStateFlow()

    init {
        pruneAlertKeys(System.currentTimeMillis())
    }

    /** Drops alert markers of cycles that ended more than a day ago, so the file stops growing. */
    internal fun pruneAlertKeys(nowEpochMs: Long) {
        val finished = files.alerts.keys().filter { key ->
            val resetMs = ResetTimeFormatter.parseIsoInstant(AlertKeys.resetTimeOf(key))
                ?.toEpochMilli()
            resetMs != null && resetMs < nowEpochMs - ALERT_KEY_RETENTION_MS
        }
        if (finished.isNotEmpty()) files.alerts.removeAll(finished)
    }

    private fun vaultKey(provider: ProviderType, accountId: String): String =
        "usagepulse:${provider.name.lowercase()}:$accountId"

    private fun persistAccounts(accounts: List<ProviderAccount>) {
        files.accounts.putString(KEY_ACCOUNTS, json.encodeToString(accounts))
        _accountsFlow.value = accounts
    }

    private fun persistSnapshots(snapshots: Map<String, AccountQuotaSnapshot>) {
        files.snapshots.putString(KEY_SNAPSHOTS, json.encodeToString(snapshots))
        _snapshotsFlow.value = snapshots
    }

    /** Accounts that can not be read are left out, and the saved text is kept as a copy. */
    private fun loadAccounts(): List<ProviderAccount> {
        val raw = files.accounts.getString(KEY_ACCOUNTS) ?: return emptyList()
        val saved = try {
            json.parseToJsonElement(raw).jsonArray
        } catch (_: IllegalArgumentException) {
            keepUnreadable(files.accounts, KEY_ACCOUNTS, raw)
            return emptyList()
        }
        val accounts = saved.mapNotNull { element ->
            try {
                json.decodeFromJsonElement<ProviderAccount>(element)
            } catch (_: IllegalArgumentException) {
                null
            }
        }
        if (accounts.size < saved.size) keepUnreadable(files.accounts, KEY_ACCOUNTS, raw)
        return accounts
    }

    /** Unreadable snapshots need no copy: the next poll brings new ones. */
    private fun loadSnapshots(): Map<String, AccountQuotaSnapshot> {
        val raw = files.snapshots.getString(KEY_SNAPSHOTS) ?: return emptyMap()
        return try {
            json.decodeFromString(raw)
        } catch (_: IllegalArgumentException) {
            emptyMap()
        }
    }

    private fun loadSettings(): AndroidAppSettings {
        val raw = files.settings.getString(KEY_SETTINGS) ?: return AndroidAppSettings()
        return try {
            json.decodeFromString<AndroidAppSettings>(raw).normalized()
        } catch (_: IllegalArgumentException) {
            keepUnreadable(files.settings, KEY_SETTINGS, raw)
            AndroidAppSettings()
        }
    }

    /** The next change overwrites the original. */
    private fun keepUnreadable(file: KeyValueBackend, key: String, raw: String) {
        file.putString(key + UNREADABLE_SUFFIX, raw)
        DiagnosticLog.log("$key could not be read completely; a copy was kept")
    }

    /** Throws [VaultUnavailableException] without saving anything. */
    @Synchronized
    fun upsertAccountWithCredential(
        account: ProviderAccount,
        credential: StoredCredential
    ): ProviderAccount {
        vault.put(vaultKey(account.provider, account.accountId), credential)
        return upsertAccountMetadata(account)
    }

    /** See [CredentialVault.get]. */
    fun getCredential(provider: ProviderType, accountId: String): StoredCredential? =
        vault.get(vaultKey(provider, accountId))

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
        vault.remove(vaultKey(target.provider, accountId))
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
        files.settings.putString(KEY_SETTINGS, json.encodeToString(safe))
        _settingsFlow.value = safe
        return safe
    }

    fun hasAlertFired(dedupKey: String): Boolean =
        files.alerts.getString(dedupKey) != null

    fun markAlertFired(dedupKey: String) {
        files.alerts.putString(dedupKey, "1")
    }

    fun clearAlertFired(dedupKey: String) {
        files.alerts.remove(dedupKey)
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

    companion object {
        private const val ALERT_KEY_RETENTION_MS = 24 * 60 * 60_000L
        private const val KEY_ACCOUNTS = "accounts_v1"
        private const val KEY_SNAPSHOTS = "snapshots_v1"
        private const val KEY_SETTINGS = "settings_v1"
        private const val UNREADABLE_SUFFIX = ".unreadable"

        @Volatile
        private var instance: SecureAccountStore? = null

        fun getInstance(context: Context): SecureAccountStore {
            return instance ?: synchronized(this) {
                instance ?: SecureAccountStore(StoreFiles.open(context.applicationContext)).also {
                    instance = it
                }
            }
        }
    }
}
