package com.usagepulse.android.auth

import android.content.Context
import android.content.Intent
import android.net.Uri
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.data.StoredCredential
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import net.openid.appauth.AuthorizationException
import net.openid.appauth.AuthorizationRequest
import net.openid.appauth.AuthorizationResponse
import net.openid.appauth.AuthorizationService
import net.openid.appauth.AuthorizationServiceConfiguration
import net.openid.appauth.ResponseTypeValues
import okhttp3.OkHttpClient
import okhttp3.Request
import java.time.Instant
import java.util.UUID
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * Performs Google OAuth 2.0 Authorization Code + PKCE via AppAuth (`net.openid:appauth`)
 * using Chrome Custom Tabs (`prompt=select_account consent`), avoiding Google's
 * `403 disallowed_useragent` embedded WebView block and allowing independent multi-account selection.
 */
class GeminiAppAuthManager(
    context: Context,
    private val store: SecureAccountStore,
    private val httpClient: OkHttpClient = OkHttpClient()
) {
    private val appContext = context.applicationContext
    private val json = Json { ignoreUnknownKeys = true }

    private val serviceConfig = AuthorizationServiceConfiguration(
        Uri.parse(GOOGLE_AUTH_ENDPOINT),
        Uri.parse(GOOGLE_TOKEN_ENDPOINT)
    )

    fun buildAuthIntent(
        customClientId: String? = null
    ): Intent {
        val effectiveClientId = customClientId?.takeIf { it.isNotBlank() } ?: DEFAULT_ANDROID_GOOGLE_CLIENT_ID
        val authRequest = AuthorizationRequest.Builder(
            serviceConfig,
            effectiveClientId,
            ResponseTypeValues.CODE,
            Uri.parse(REDIRECT_URI)
        )
            .setScopes(
                "openid",
                "email",
                "https://www.googleapis.com/auth/cloud-platform"
            )
            .setPrompt("select_account consent")
            .setAdditionalParameters(mapOf("access_type" to "offline"))
            .build()

        val authService = AuthorizationService(appContext)
        return try {
            authService.getAuthorizationRequestIntent(authRequest)
        } finally {
            authService.dispose()
        }
    }

    suspend fun handleAuthorizationCallback(
        resultIntent: Intent?,
        alias: String,
        customClientId: String? = null
    ): Result<ProviderAccount> = withContext(Dispatchers.IO) {
        if (resultIntent == null) {
            return@withContext Result.failure(IllegalStateException("인증 응답이 취소되었습니다."))
        }

        val authResp = AuthorizationResponse.fromIntent(resultIntent)
        val authEx = AuthorizationException.fromIntent(resultIntent)

        if (authEx != null) {
            return@withContext Result.failure(
                IllegalStateException(authEx.errorDescription ?: authEx.message ?: "Google OAuth 오류")
            )
        }
        if (authResp == null) {
            return@withContext Result.failure(IllegalStateException("유효한 OAuth 인가 코드가 없습니다."))
        }

        val authService = AuthorizationService(appContext)
        try {
            val tokenResponse = suspendCancellableCoroutine { cont ->
                authService.performTokenRequest(
                    authResp.createTokenExchangeRequest()
                ) { resp, ex ->
                    if (resp != null) {
                        cont.resume(resp)
                    } else {
                        cont.resumeWithException(
                            ex ?: IllegalStateException("Google 토큰 교환 실패")
                        )
                    }
                }
            }

            val accessToken = tokenResponse.accessToken
                ?: return@withContext Result.failure(IllegalStateException("액세스 토큰이 비어 있습니다."))

            val email = fetchGoogleEmail(accessToken)
            val accountId = UUID.randomUUID().toString()
            val normalizedAlias = alias.trim().ifEmpty { email ?: "Gemini" }

            val cred = StoredCredential.GeminiPkceCredential(
                accessToken = accessToken,
                refreshToken = tokenResponse.refreshToken,
                expiryEpochMs = tokenResponse.accessTokenExpirationTime,
                clientId = customClientId?.takeIf { it.isNotBlank() } ?: authResp.request.clientId,
                companionProject = null
            )

            val account = ProviderAccount(
                accountId = accountId,
                provider = ProviderType.GEMINI,
                alias = normalizedAlias,
                emailOrIdentifier = email,
                authMethod = AuthMethod.OAUTH_PKCE,
                planLabel = "Google AI Pro",
                enabled = true,
                authStatus = AuthStatus.ACTIVE,
                createdAt = Instant.now().toString()
            )

            Result.success(store.upsertAccountWithCredential(account, cred))
        } catch (e: Exception) {
            Result.failure(e)
        } finally {
            authService.dispose()
        }
    }

    private fun fetchGoogleEmail(accessToken: String): String? {
        return try {
            val req = Request.Builder()
                .url("https://www.googleapis.com/oauth2/v2/userinfo")
                .header("Authorization", "Bearer $accessToken")
                .build()
            httpClient.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return null
                val body = resp.body?.string() ?: return null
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
        const val GOOGLE_AUTH_ENDPOINT = "https://accounts.google.com/o/oauth2/v2/auth"
        const val GOOGLE_TOKEN_ENDPOINT = "https://oauth2.googleapis.com/token"
        const val REDIRECT_URI = "com.usagepulse.android:/oauth2redirect"
        const val DEFAULT_ANDROID_GOOGLE_CLIENT_ID =
            "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com"
    }
}
