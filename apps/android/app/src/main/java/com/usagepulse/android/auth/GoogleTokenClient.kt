package com.usagepulse.android.auth

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.FormBody
import okhttp3.OkHttpClient
import okhttp3.Request

/** Successful response of Google's token endpoint. */
@Serializable
data class GoogleTokenResponse(
    @SerialName("access_token") val accessToken: String,
    @SerialName("refresh_token") val refreshToken: String? = null,
    @SerialName("expires_in") val expiresInSeconds: Long? = null
) {
    override fun toString(): String =
        "GoogleTokenResponse(accessToken=[REDACTED], refreshToken=[REDACTED], " +
            "expiresInSeconds=$expiresInSeconds)"
}

/** Google's token endpoint answered with an error, e.g. `HTTP 400: invalid_grant (Bad Request)`. */
class GoogleOAuthException(
    val httpStatus: Int,
    val error: String?,
    val errorDescription: String?
) : Exception(describeGoogleOAuthError(httpStatus, error, errorDescription))

private fun describeGoogleOAuthError(status: Int, error: String?, description: String?): String {
    val detail = when {
        !error.isNullOrBlank() && !description.isNullOrBlank() -> "$error ($description)"
        !error.isNullOrBlank() -> error
        !description.isNullOrBlank() -> description
        else -> null
    }
    return if (detail == null) "HTTP $status" else "HTTP $status: $detail"
}

/**
 * Calls Google's token endpoint. Each request carries the client secret the caller resolved
 * with [GoogleOAuthConfig.resolveClientSecret]. Blocking (OkHttp `execute`): call it from
 * `Dispatchers.IO`.
 */
class GoogleTokenClient(
    private val httpClient: OkHttpClient,
    private val tokenEndpoint: String = GoogleOAuthConfig.TOKEN_ENDPOINT
) {
    private val json = Json { ignoreUnknownKeys = true }

    fun exchangeAuthorizationCode(
        clientId: String,
        clientSecret: String?,
        code: String,
        codeVerifier: String,
        redirectUri: String
    ): GoogleTokenResponse = post(
        fields = listOf(
            "client_id" to clientId,
            "code" to code,
            "code_verifier" to codeVerifier,
            "grant_type" to "authorization_code",
            "redirect_uri" to redirectUri
        ),
        clientSecret = clientSecret
    )

    fun refreshAccessToken(
        clientId: String,
        clientSecret: String?,
        refreshToken: String
    ): GoogleTokenResponse = post(
        fields = listOf(
            "client_id" to clientId,
            "refresh_token" to refreshToken,
            "grant_type" to "refresh_token"
        ),
        clientSecret = clientSecret
    )

    private fun post(fields: List<Pair<String, String>>, clientSecret: String?): GoogleTokenResponse {
        val form = FormBody.Builder().apply {
            fields.forEach { (name, value) -> add(name, value) }
            if (clientSecret != null) add("client_secret", clientSecret)
        }.build()
        val request = Request.Builder().url(tokenEndpoint).post(form).build()

        httpClient.newCall(request).execute().use { response ->
            val body = response.body?.string().orEmpty()
            if (!response.isSuccessful) {
                val parsed = runCatching { json.decodeFromString<GoogleErrorDto>(body) }.getOrNull()
                throw GoogleOAuthException(response.code, parsed?.error, parsed?.errorDescription)
            }
            return json.decodeFromString<GoogleTokenResponse>(body)
        }
    }

    @Serializable
    private data class GoogleErrorDto(
        val error: String? = null,
        @SerialName("error_description") val errorDescription: String? = null
    )
}
