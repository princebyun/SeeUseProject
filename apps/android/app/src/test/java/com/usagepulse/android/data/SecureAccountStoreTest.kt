package com.usagepulse.android.data

import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.StatusBarHeaderMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SecureAccountStoreTest {

    @Test
    fun isolatesMultiAccountClaudeCredentialsAndRedactsSecretsInToString() {
        val secretBackend = InMemoryKeyValueBackend()
        val metadataBackend = InMemoryKeyValueBackend()
        val store = SecureAccountStore(secretBackend, metadataBackend)

        val claudePersonal = ProviderAccount(
            accountId = "c-personal",
            provider = ProviderType.CLAUDE,
            alias = "Personal",
            authMethod = AuthMethod.WEB_SESSION,
            planLabel = "Claude Max (5x)",
            createdAt = "2026-12-07T03:00:00Z"
        )
        val claudeWork = ProviderAccount(
            accountId = "c-work",
            provider = ProviderType.CLAUDE,
            alias = "Work",
            emailOrIdentifier = "work@company.com",
            authMethod = AuthMethod.WEB_SESSION,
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
        val secretBackend = InMemoryKeyValueBackend()
        val metadataBackend = InMemoryKeyValueBackend()
        metadataBackend.putString(
            "settings_v1",
            """
            {
              "quotaDisplayMode": "remaining",
              "compactResetMode": "countdown",
              "pollingIntervalSeconds": 120,
              "statusBarEnabled": true,
              "statusBarMode": "dual_claude_gemini",
              "thresholdAlertsEnabled": false,
              "resetCompletedAlertsEnabled": true
            }
            """.trimIndent()
        )

        val store = SecureAccountStore(secretBackend, metadataBackend)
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
        val secretBackend = InMemoryKeyValueBackend()
        val metadataBackend = InMemoryKeyValueBackend()
        // v0.2.0 settings_v1 written before the showPaceMarker key existed.
        metadataBackend.putString(
            "settings_v1",
            """
            {
              "quotaDisplayMode": "remaining",
              "compactResetMode": "countdown",
              "pollingIntervalSeconds": 240,
              "statusBarEnabled": true,
              "statusBarMode": "single_peak",
              "thresholdAlertsEnabled": false,
              "resetCompletedAlertsEnabled": true
            }
            """.trimIndent()
        )

        val store = SecureAccountStore(secretBackend, metadataBackend)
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
        val secretBackend = InMemoryKeyValueBackend()
        val metadataBackend = InMemoryKeyValueBackend()

        metadataBackend.putString(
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
        metadataBackend.putString(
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
        secretBackend.putString(
            "usagepulse:claude:c-personal",
            """{"type":"claude_web","sessionKey":"sk-ant-sid-keep-me"}"""
        )
        // Stored legacy gemini_pkce payload is removed directly by vault key without decoding.
        secretBackend.putString(
            "usagepulse:gemini:g-legacy",
            """{"type":"gemini_pkce","accessToken":"legacy-access","refreshToken":"legacy-refresh"}"""
        )

        val store = SecureAccountStore(secretBackend, metadataBackend)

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
}
