package com.usagepulse.android.data

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import com.usagepulse.android.core.DiagnosticLog
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.security.KeyStore
import java.util.Base64
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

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

/** The Android Keystore does not answer right now. The stored logins are still there. */
class VaultUnavailableException(cause: Throwable) :
    Exception("Keystore unavailable: ${cause.javaClass.simpleName}", cause)

/** Where the encryption key comes from. */
interface VaultKeySource {
    /** `null` when there is no key (any more). */
    fun find(): SecretKey?

    /** Replaces an existing key. */
    fun create(): SecretKey
}

/** An AES-256 key that never leaves the Android Keystore. */
object AndroidKeystoreKey : VaultKeySource {
    private const val KEYSTORE = "AndroidKeyStore"
    private const val ALIAS = "usagepulse_credentials"

    override fun find(): SecretKey? =
        KeyStore.getInstance(KEYSTORE).apply { load(null) }.getKey(ALIAS, null) as SecretKey?

    override fun create(): SecretKey {
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(ALIAS, purposes)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return generator.generateKey()
    }
}

/**
 * Stores one login per name, encrypted with AES-GCM as Base64 of the random IV and the ciphertext.
 * The name is authenticated too, so a value copied to another name can not be read.
 */
class CredentialVault(
    private val entries: KeyValueBackend,
    private val keys: VaultKeySource
) {
    private val json = Json { ignoreUnknownKeys = true }

    /** Throws [VaultUnavailableException] without changing the stored value. */
    fun put(name: String, credential: StoredCredential) {
        val plain = json.encodeToString(credential)
        val encrypted = try {
            try {
                encrypt(name, plain, keys.find() ?: keys.create())
            } catch (_: KeyPermanentlyInvalidatedException) {
                encrypt(name, plain, keys.create())
            }
        } catch (e: Exception) {
            throw VaultUnavailableException(e)
        }
        entries.putString(name, encrypted)
    }

    /**
     * Returns `null` when there is no login or when it can never be read again, for example because
     * its key is gone: only a new login helps. Throws [VaultUnavailableException] when a later
     * attempt may work.
     */
    fun get(name: String): StoredCredential? {
        val stored = entries.getString(name) ?: return null
        return try {
            json.decodeFromString<StoredCredential>(decrypt(name, stored))
        } catch (e: Exception) {
            if (!isLost(e)) throw VaultUnavailableException(e)
            DiagnosticLog.log("a stored login can not be read any more: ${e.javaClass.simpleName}")
            null
        }
    }

    fun remove(name: String) = entries.remove(name)

    private fun encrypt(name: String, plain: String, key: SecretKey): String {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(name.toByteArray())
        val sealed = cipher.iv + cipher.doFinal(plain.toByteArray())
        return Base64.getEncoder().encodeToString(sealed)
    }

    private fun decrypt(name: String, stored: String): String {
        val sealed = Base64.getDecoder().decode(stored)
        if (sealed.size < IV_BYTES) throw AEADBadTagException("too short")
        val key = keys.find() ?: throw AEADBadTagException("the key is gone")
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
        cipher.updateAAD(name.toByteArray())
        return String(cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES))
    }

    private companion object {
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BITS = 128
        const val MAX_CAUSE_DEPTH = 10

        /** [IllegalArgumentException]: damaged Base64 or JSON. */
        fun isLost(error: Throwable): Boolean =
            error is IllegalArgumentException ||
                generateSequence(error) { it.cause }.take(MAX_CAUSE_DEPTH).any {
                    it is AEADBadTagException || it is KeyPermanentlyInvalidatedException
                }
    }
}
