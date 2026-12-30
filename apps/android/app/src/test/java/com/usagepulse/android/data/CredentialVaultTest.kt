package com.usagepulse.android.data

import com.usagepulse.android.InMemoryKeyValueBackend
import com.usagepulse.android.TestVaultKeys
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import java.security.ProviderException

class CredentialVaultTest {
    private val entries = InMemoryKeyValueBackend()
    private val keys = TestVaultKeys()
    private val vault = CredentialVault(entries, keys)
    private val login = StoredCredential.ClaudeWebCredential("sk-ant-sid01-secret")

    @Test
    fun loginIsStoredEncryptedAndReadBack() {
        vault.put("a", login)
        val stored = entries.getString("a").orEmpty()
        val decoded = String(java.util.Base64.getDecoder().decode(stored), Charsets.ISO_8859_1)
        assertFalse(decoded.contains("sk-ant"))
        assertEquals(login, vault.get("a"))

        vault.put("a", login)
        assertNotEquals("every encryption uses a new IV", stored, entries.getString("a"))

        vault.remove("a")
        assertNull(vault.get("a"))
    }

    @Test
    fun loginThatCanNeverBeReadAgainCountsAsMissing() {
        vault.put("a", login)
        val stored = entries.getString("a")!!

        // Copied to another account, cut off, or not written by the app at all.
        for (damaged in listOf(stored, stored.take(8), stored.take(40), "", "not base64!")) {
            entries.putString("b", damaged)
            assertNull(damaged, vault.get("b"))
        }

        val original = keys.key
        keys.key = null
        assertNull("the key is gone", vault.get("a"))
        keys.create()
        assertNull("another key", vault.get("a"))
        keys.key = original
        assertEquals(login, vault.get("a"))
    }

    @Test
    fun unavailableKeystoreIsReportedAndChangesNothing() {
        vault.put("a", login)
        val stored = entries.getString("a")

        keys.failure = ProviderException("Keystore busy")
        assertThrows(VaultUnavailableException::class.java) { vault.get("a") }
        assertThrows(VaultUnavailableException::class.java) { vault.put("a", login) }
        assertEquals(stored, entries.getString("a"))

        keys.failure = null
        assertEquals(login, vault.get("a"))
    }
}
