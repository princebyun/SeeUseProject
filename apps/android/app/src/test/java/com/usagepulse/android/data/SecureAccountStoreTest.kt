package com.usagepulse.android.data

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.StatusBarHeaderMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.security.GeneralSecurityException
import javax.crypto.AEADBadTagException

class SecureAccountStoreTest {

    @Test
    fun isolatesMultiAccountClaudeCredentialsAndRedactsSecretsInToString() {
        val (_, metadataBackend, store) = TestFixtures.createStore()

        val claudePersonal = TestFixtures.sampleAccount(
            accountId = "c-personal",
            alias = "Personal",
            planLabel = "Claude Max (5x)"
        )
        val claudeWork = TestFixtures.sampleAccount(
            accountId = "c-work",
            alias = "Work",
            emailOrIdentifier = "work@company.com",
            planLabel = "Claude Pro",
            createdAt = "2026-12-07T03:05:00Z"
        )

        val personalCred = StoredCredential.ClaudeWebCredential("sk-ant-sid-personal-secret")
        val workCred = StoredCredential.ClaudeWebCredential("sk-ant-sid-work-secret")

        assertFalse(personalCred.toString().contains("sk-ant-sid"))
        assertTrue(personalCred.toString().contains("[REDACTED]"))

        store.upsertAccountWithCredential(claudePersonal, personalCred)
        store.upsertAccountWithCredential(claudeWork, workCred)

        // Ensure metadata JSON never contains raw secrets
        val rawAccountsJson = metadataBackend.getString("accounts_v1").orEmpty()
        assertFalse(rawAccountsJson.contains("sk-ant-sid"))

        assertEquals(2, store.accountsFlow.value.size)
        assertEquals(personalCred, store.getCredential(ProviderType.CLAUDE, "c-personal"))
        assertEquals(workCred, store.getCredential(ProviderType.CLAUDE, "c-work"))

        // Polling floor >= 60s enforcement
        val savedSettings = store.updateSettings(AndroidAppSettings(pollingIntervalSeconds = 15L))
        assertEquals(60L, savedSettings.pollingIntervalSeconds)

        // Delete removes both metadata and encrypted vault entry
        assertTrue(store.deleteAccount("c-personal"))
        assertNull(store.getCredential(ProviderType.CLAUDE, "c-personal"))
        assertEquals(1, store.accountsFlow.value.size)
    }

    @Test
    fun legacyDualSettingLoadsAsSinglePeakAndPersistsNormalizedSetting() {
        val (_, metadataBackend, store) = TestFixtures.createStore { _, metadata ->
            metadata.putString(
                "settings_v1",
                TestFixtures.legacySettingsJson(
                    statusBarMode = "dual_claude_gemini",
                    pollingIntervalSeconds = 120L
                )
            )
        }

        val loaded = store.settingsFlow.value
        assertEquals(StatusBarHeaderMode.SINGLE_PEAK, loaded.statusBarMode)
        assertEquals(120L, loaded.pollingIntervalSeconds)
        assertFalse(loaded.thresholdAlertsEnabled)
        assertTrue(
            metadataBackend.getString("settings_v1").orEmpty().contains("\"single_peak\"")
        )
        assertFalse(
            metadataBackend.getString("settings_v1").orEmpty().contains("dual_claude_gemini")
        )
    }

    @Test
    fun legacySettingsWithoutShowPaceMarkerLoadAsTrueAndFalsePersists() {
        // v0.2.0 settings_v1 written before the showPaceMarker key existed.
        val (secretBackend, metadataBackend, store) = TestFixtures.createStore { _, metadata ->
            metadata.putString(
                "settings_v1",
                TestFixtures.legacySettingsJson(
                    statusBarMode = "single_peak",
                    pollingIntervalSeconds = 240L
                )
            )
        }

        val loaded = store.settingsFlow.value
        assertTrue(loaded.showPaceMarker)
        // Existing values are preserved (no settings wipe).
        assertEquals(240L, loaded.pollingIntervalSeconds)
        assertFalse(loaded.thresholdAlertsEnabled)

        val saved = store.updateSettings(loaded.copy(showPaceMarker = false))
        assertFalse(saved.showPaceMarker)
        assertTrue(
            metadataBackend.getString("settings_v1").orEmpty().contains("\"showPaceMarker\":false")
        )

        val reloaded = SecureAccountStore(secretBackend, metadataBackend).settingsFlow.value
        assertFalse(reloaded.showPaceMarker)
        assertEquals(240L, reloaded.pollingIntervalSeconds)
    }

    @Test
    fun legacyMixedAccountsPreserveClaudeAndPurgeGeminiOnce() {
        val (secretBackend, metadataBackend, store) = TestFixtures.createStore { secret, metadata ->
            metadata.putString(
                "accounts_v1",
                """
                [
                  {
                    "accountId": "c-personal",
                    "provider": "claude",
                    "alias": "Personal",
                    "authMethod": "web_session",
                    "planLabel": "Claude Max",
                    "enabled": true,
                    "authStatus": "active",
                    "createdAt": "2026-12-07T03:00:00Z"
                  },
                  {
                    "accountId": "g-legacy",
                    "provider": "gemini",
                    "alias": "Work",
                    "emailOrIdentifier": "work@example.com",
                    "authMethod": "oauth_pkce",
                    "planLabel": "Google AI Pro",
                    "enabled": true,
                    "authStatus": "active",
                    "createdAt": "2026-12-07T03:05:00Z"
                  }
                ]
                """.trimIndent()
            )
            metadata.putString(
                "snapshots_v1",
                """
                {
                  "c-personal": {
                    "accountId": "c-personal",
                    "provider": "claude",
                    "fetchedAt": "2026-12-07T03:10:00Z",
                    "windows": [],
                    "peakUsedPercent": 42.0
                  },
                  "g-legacy": {
                    "accountId": "g-legacy",
                    "provider": "gemini",
                    "fetchedAt": "2026-12-07T03:10:00Z",
                    "windows": [],
                    "peakUsedPercent": 55.0
                  }
                }
                """.trimIndent()
            )
            secret.putString(
                "usagepulse:claude:c-personal",
                """{"type":"claude_web","sessionKey":"sk-ant-sid-keep-me"}"""
            )
            // Stored legacy gemini_pkce payload is removed directly by vault key without decoding.
            secret.putString(
                "usagepulse:gemini:g-legacy",
                """{"type":"gemini_pkce","accessToken":"legacy-access","refreshToken":"legacy-refresh"}"""
            )
        }

        // Claude account, credential, and snapshot stay intact
        assertEquals(1, store.accountsFlow.value.size)
        assertEquals("c-personal", store.accountsFlow.value[0].accountId)
        assertEquals(ProviderType.CLAUDE, store.accountsFlow.value[0].provider)
        assertEquals(
            StoredCredential.ClaudeWebCredential("sk-ant-sid-keep-me"),
            store.getCredential(ProviderType.CLAUDE, "c-personal")
        )
        assertTrue(store.snapshotsFlow.value.containsKey("c-personal"))

        // Gemini account, credential, and snapshot are purged from memory and disk
        assertFalse(store.snapshotsFlow.value.containsKey("g-legacy"))
        assertNull(secretBackend.getString("usagepulse:gemini:g-legacy"))
        assertFalse(metadataBackend.getString("accounts_v1").orEmpty().contains("g-legacy"))
        assertFalse(metadataBackend.getString("snapshots_v1").orEmpty().contains("g-legacy"))
    }

    @Test
    fun updateAccountIfPresentAndSaveSnapshotIfExistsNeverResurrectDeletedAccount() {
        val (_, _, store) = TestFixtures.createStore()
        val acct = TestFixtures.sampleAccount(accountId = "c-race", alias = "Before")
        store.upsertAccountMetadata(acct)

        val renamed = store.updateAccountIfPresent("c-race") { it.copy(alias = "After") }
        assertEquals("After", renamed?.alias)

        val snap = TestFixtures.sampleSnapshot(accountId = "c-race")
        assertTrue(store.saveSnapshotIfAccountExists(snap))
        assertTrue(store.snapshotsFlow.value.containsKey("c-race"))

        assertTrue(store.deleteAccount("c-race"))
        assertNull(store.updateAccountIfPresent("c-race") { it.copy(alias = "Ghost") })
        assertFalse(store.saveSnapshotIfAccountExists(snap))
        assertTrue(store.accountsFlow.value.isEmpty())
        assertTrue(store.snapshotsFlow.value.isEmpty())
    }

    @Test
    fun undecryptableVaultIsResetOnceAndReopened() {
        val reopened = InMemoryKeyValueBackend()
        val undecryptable = GeneralSecurityException("keyset", AEADBadTagException("mac mismatch"))
        var resets = 0

        val vault = SecureAccountStore.openVaultOrFallback(
            open = { if (resets == 0) throw undecryptable else reopened },
            reset = { resets++ }
        )

        assertSame(reopened, vault)
        assertEquals(1, resets)

        // Still failing after the reset: fall back to memory instead of crashing or looping
        resets = 0
        val fallback = SecureAccountStore.openVaultOrFallback(
            open = { throw undecryptable },
            reset = { resets++ }
        )
        assertTrue(fallback is InMemoryKeyValueBackend)
        assertEquals(1, resets)
    }

    @Test
    fun temporaryKeystoreFailureNeverResetsTheVault() {
        var resets = 0
        val vault = SecureAccountStore.openVaultOrFallback(
            open = { throw GeneralSecurityException("Keystore busy") },
            reset = { resets++ }
        )
        assertTrue(vault is InMemoryKeyValueBackend)
        assertEquals(0, resets)
    }

    @Test
    fun undecryptableCredentialValueReadsAsMissing() {
        val brokenVault = object : KeyValueBackend {
            override fun getString(key: String): String? = throw SecurityException("decrypt failed")
            override fun putString(key: String, value: String) = Unit
            override fun remove(key: String) = Unit
            override fun keys(): Set<String> = emptySet()
            override fun removeAll(keys: Collection<String>) = Unit
        }
        val store = SecureAccountStore(brokenVault, InMemoryKeyValueBackend())
        assertNull(store.getCredential(ProviderType.CLAUDE, "c-any"))
    }

    @Test
    fun alertMarkersOfFinishedCyclesArePrunedAndPerPollDuplicatesCollapse() {
        val now = java.time.Instant.parse("2026-12-14T12:00:00Z").toEpochMilli()
        val (_, metadata, store) = TestFixtures.createStore()
        val running = listOf(
            "c-1:seven_day:2026-12-14T15:00:00.147237+00:00:70",
            "c-1:seven_day:2026-12-14T14:59:59.943648+00:00:70",
            "reset_done:c-1:seven_day:2026-12-14T15:00:00.147237+00:00"
        )
        val finished = "c-1:five_hour:2026-12-10T10:00:00Z:85"
        val permanent = listOf("auth_expired:c-1", "c-1:extra_usage:static:70")
        (running + finished + permanent).forEach(store::markAlertFired)

        store.pruneAlertKeys(now)

        assertEquals(
            setOf(
                "alert:c-1:seven_day:2026-12-14T15:00:00Z:70",
                "alert:reset_done:c-1:seven_day:2026-12-14T15:00:00Z",
                "alert:auth_expired:c-1",
                "alert:c-1:extra_usage:static:70"
            ),
            metadata.keys().filter { it.startsWith("alert:") }.toSet()
        )
    }
}
