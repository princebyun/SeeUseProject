package com.usagepulse.android.auth

import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.data.StoredCredential
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.IOException
import java.time.Instant
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException

/**
 * Google OAuth 2.0 Authorization Code + PKCE (`S256`) login for Gemini accounts, the same flow
 * as Windows (`apps/windows/src-tauri/src/auth.rs`).
 *
 * The consent page opens in Chrome Custom Tabs (Google blocks embedded WebViews with
 * `403 disallowed_useragent`; `prompt=select_account consent` lets every login pick another
 * account) and Google redirects to an in-app loopback receiver
 * (`http://127.0.0.1:<port>/oauth2callback`). The default Gemini CLI client is a Desktop client,
 * which accepts only loopback redirects (`Custom scheme URI not allowed.`) and requires its
 * client secret on every token request.
 */
class GeminiAppAuthManager(
    private val store: SecureAccountStore,
    private val httpClient: OkHttpClient = OkHttpClient(),
    private val tokenClient: GoogleTokenClient = GoogleTokenClient(httpClient),
    private val userInfoEndpoint: String = GoogleOAuthConfig.USERINFO_ENDPOINT
) {
    private val json = Json { ignoreUnknownKeys = true }

    /**
     * Starts listening on a loopback port and returns the login whose
     * [PendingGeminiLogin.authorizationUrl] the caller opens in Chrome Custom Tabs.
     */
    suspend fun startLogin(
        customClientId: String? = null,
        customClientSecret: String? = null
    ): PendingGeminiLogin = withContext(Dispatchers.IO) {
        val clientId = customClientId?.trim()?.takeIf { it.isNotEmpty() }
            ?: GoogleOAuthConfig.DEFAULT_CLIENT_ID
        val pkce = PkceChallenge.generate()
        val receiver = LoopbackRedirectReceiver.open()
        PendingGeminiLogin(
            authorizationUrl = buildGoogleAuthorizationUrl(clientId, receiver.redirectUri, pkce),
            clientId = clientId,
            explicitClientSecret = customClientSecret?.trim()?.takeIf { it.isNotEmpty() },
            pkce = pkce,
            receiver = receiver
        )
    }

    /**
     * Waits for Google's redirect, exchanges the code for tokens and stores the new account.
     * [onAuthorizationCodeReceived] runs once the browser part is done. The loopback receiver is
     * always closed; cancellation of the calling coroutine propagates.
     */
    suspend fun completeLogin(
        pending: PendingGeminiLogin,
        alias: String,
        timeoutMs: Long = LOGIN_TIMEOUT_MS,
        onAuthorizationCodeReceived: () -> Unit = {}
    ): Result<ProviderAccount> {
        return try {
            val callback = pending.receiver.use { it.awaitCallback(timeoutMs) }
            callback.error?.let { throw IllegalStateException(describeAuthorizationError(it)) }
            if (callback.state != pending.pkce.state) {
                throw IllegalStateException(
                    "OAuth state가 일치하지 않아 로그인을 중단했습니다. 다시 시도해 주세요."
                )
            }
            val code = callback.code?.takeIf { it.isNotBlank() }
                ?: throw IllegalStateException("Google 응답에 인가 코드가 없습니다.")
            onAuthorizationCodeReceived()
            Result.success(withContext(Dispatchers.IO) { exchangeAndStore(pending, code, alias) })
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Result.failure(e)
        }
    }

    private fun exchangeAndStore(
        pending: PendingGeminiLogin,
        code: String,
        alias: String
    ): ProviderAccount {
        val tokens = try {
            tokenClient.exchangeAuthorizationCode(
                clientId = pending.clientId,
                clientSecret = GoogleOAuthConfig.resolveClientSecret(
                    pending.clientId,
                    pending.explicitClientSecret
                ),
                code = code,
                codeVerifier = pending.pkce.verifier,
                redirectUri = pending.receiver.redirectUri
            )
        } catch (e: GoogleOAuthException) {
            throw IllegalStateException("Google 토큰 교환 실패: ${e.message}", e)
        } catch (e: IOException) {
            throw IllegalStateException(
                "Google 토큰 교환 네트워크 오류: ${e.message ?: e.javaClass.simpleName}",
                e
            )
        } catch (e: SerializationException) {
            // The parser message may quote the response body, so it is not shown.
            throw IllegalStateException("Google 토큰 응답을 해석할 수 없습니다.", e)
        }

        val email = fetchGoogleEmail(tokens.accessToken)
        val credential = StoredCredential.GeminiPkceCredential(
            accessToken = tokens.accessToken,
            refreshToken = tokens.refreshToken,
            expiryEpochMs = tokens.expiresInSeconds?.let { System.currentTimeMillis() + it * 1000L },
            clientId = pending.clientId,
            // Only an explicit secret is stored; the default client's public secret is
            // resolved per request (GoogleOAuthConfig.resolveClientSecret).
            clientSecret = pending.explicitClientSecret
        )
        val account = ProviderAccount(
            accountId = UUID.randomUUID().toString(),
            provider = ProviderType.GEMINI,
            alias = alias.trim().ifEmpty { email ?: "Gemini" },
            emailOrIdentifier = email,
            authMethod = AuthMethod.OAUTH_PKCE,
            planLabel = "Google AI Pro",
            enabled = true,
            authStatus = AuthStatus.ACTIVE,
            createdAt = Instant.now().toString()
        )
        return store.upsertAccountWithCredential(account, credential)
    }

    private fun fetchGoogleEmail(accessToken: String): String? {
        return try {
            val request = Request.Builder()
                .url(userInfoEndpoint)
                .header("Authorization", "Bearer $accessToken")
                .build()
            httpClient.newCall(request).execute().use { response ->
                if (!response.isSuccessful) return null
                val body = response.body?.string() ?: return null
                json.decodeFromString<GoogleUserInfoDto>(body).email
            }
        } catch (_: Exception) {
            null
        }
    }

    @Serializable
    private data class GoogleUserInfoDto(
        val email: String? = null
    )

    companion object {
        /** Time allowed for account selection and consent in the browser (Windows: 180 s). */
        const val LOGIN_TIMEOUT_MS = 180_000L

        private fun describeAuthorizationError(error: String): String = when (error) {
            "access_denied" -> "Google 로그인이 취소되었습니다."
            else -> "Google이 인증 요청을 거부했습니다 ($error)."
        }
    }
}

/** A Gemini login waiting for Google's loopback redirect. */
class PendingGeminiLogin internal constructor(
    /** Google authorization URL to open in Chrome Custom Tabs. */
    val authorizationUrl: String,
    internal val clientId: String,
    internal val explicitClientSecret: String?,
    internal val pkce: PkceChallenge,
    internal val receiver: LoopbackRedirectReceiver
) {
    /** Stops listening for the redirect. */
    fun cancel() = receiver.close()

    override fun toString(): String = "PendingGeminiLogin(redirectUri=${receiver.redirectUri})"
}
