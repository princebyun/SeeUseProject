package com.usagepulse.android.data

import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SecureAccountStoreTest {

    @Test
    fun isolatesMultiAccountCredentialsAndRedactsSecretsInToString() {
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
        val geminiWork = ProviderAccount(
            accountId = "g-work",
            provider = ProviderType.GEMINI,
            alias = "Work",
            emailOrIdentifier = "work@company.com",
            authMethod = AuthMethod.OAUTH_PKCE,
            planLabel = "Google AI Pro",
            createdAt = "2026-12-07T03:05:00Z"
        )

        val claudeCred = StoredCredential.ClaudeWebCredential("sk-ant-sid-super-secret")
        val geminiCred = StoredCredential.GeminiPkceCredential(
            accessToken = "ya29.secret-work-token",
            refreshToken = "1//secret-refresh"
        )

        assertFalse(claudeCred.toString().contains("sk-ant-sid"))
        assertFalse(geminiCred.toString().contains("ya29."))
        assertTrue(claudeCred.toString().contains("[REDACTED]"))

        store.upsertAccountWithCredential(claudePersonal, claudeCred)
        store.upsertAccountWithCredential(geminiWork, geminiCred)

        // Ensure metadata JSON never contains raw secrets
        val rawAccountsJson = metadataBackend.getString("accounts_v1").orEmpty()
        assertFalse(rawAccountsJson.contains("sk-ant-sid"))
        assertFalse(rawAccountsJson.contains("ya29."))

        assertEquals(2, store.accountsFlow.value.size)
        assertEquals(claudeCred, store.getCredential(ProviderType.CLAUDE, "c-personal"))
        assertEquals(geminiCred, store.getCredential(ProviderType.GEMINI, "g-work"))

        // Polling floor >= 60s enforcement
        val savedSettings = store.updateSettings(AndroidAppSettings(pollingIntervalSeconds = 15L))
        assertEquals(60L, savedSettings.pollingIntervalSeconds)

        // Delete removes both metadata and encrypted vault entry
        assertTrue(store.deleteAccount("c-personal"))
        assertNull(store.getCredential(ProviderType.CLAUDE, "c-personal"))
        assertEquals(1, store.accountsFlow.value.size)
    }
}
