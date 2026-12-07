package com.usagepulse.android.data

import com.usagepulse.android.auth.GoogleOAuthConfig
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.testutil.FakeHttp
import com.usagepulse.android.testutil.FakeResponse
import com.usagepulse.android.testutil.formFields
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GeminiTokenRefreshTest {

    private val account = ProviderAccount(
        accountId = "g-work",
        provider = ProviderType.GEMINI,
        alias = "Work",
        authMethod = AuthMethod.OAUTH_PKCE,
        createdAt = "2026-12-07T00:00:00Z"
    )
    private val expiredCredential = StoredCredential.GeminiPkceCredential(
        accessToken = "ya29.expired",
        refreshToken = "1//refresh",
        expiryEpochMs = 0L,
        clientId = GoogleOAuthConfig.DEFAULT_CLIENT_ID
    )
    private val store = SecureAccountStore(InMemoryKeyValueBackend(), InMemoryKeyValueBackend())

    @Test
    fun expiredTokenIsRefreshedWithTheDefaultClientSecretAndPersisted() = runBlocking<Unit> {
        val http = FakeHttp(
            mapOf(
                GoogleOAuthConfig.TOKEN_ENDPOINT to
                    FakeResponse(200, """{"access_token":"ya29.fresh","expires_in":3599}"""),
                LOAD_CODE_ASSIST to FakeResponse(
                    200,
                    """{"cloudaicompanionProject":"proj-1","currentTier":{"name":"standard-tier"}}"""
                ),
                RETRIEVE_USER_QUOTA to FakeResponse(
                    200,
                    """{"buckets":[{"modelId":"gemini-2.5-pro","remainingFraction":0.75,""" +
                        """"resetTime":"2026-12-08T00:00:00Z"}]}"""
                )
            )
        )

        val result = GeminiQuotaClient(http.client).fetchQuota(account, expiredCredential, store)

        assertEquals(
            mapOf(
                "client_id" to GoogleOAuthConfig.DEFAULT_CLIENT_ID,
                "refresh_token" to "1//refresh",
                "grant_type" to "refresh_token",
                "client_secret" to GoogleOAuthConfig.DEFAULT_CLIENT_SECRET
            ),
            http.requestsTo(GoogleOAuthConfig.TOKEN_ENDPOINT).single().formFields()
        )
        assertEquals(
            "Bearer ya29.fresh",
            http.requestsTo(RETRIEVE_USER_QUOTA).single().header("Authorization")
        )
        assertEquals(25.0, result.snapshot.windows.single().usedPercent, 0.001)

        val saved = store.getCredential(ProviderType.GEMINI, account.accountId)
            as StoredCredential.GeminiPkceCredential
        assertEquals("ya29.fresh", saved.accessToken)
        assertEquals("1//refresh", saved.refreshToken)
        assertEquals("proj-1", saved.companionProject)
        assertNull(saved.clientSecret)
        assertTrue(saved.expiryEpochMs!! > System.currentTimeMillis())
    }

    @Test
    fun revokedRefreshTokenMarksAuthExpiredWithGoogleDescription() = runBlocking<Unit> {
        val http = FakeHttp(
            mapOf(
                GoogleOAuthConfig.TOKEN_ENDPOINT to FakeResponse(
                    400,
                    """{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"""
                )
            )
        )

        val error = runCatching {
            GeminiQuotaClient(http.client).fetchQuota(account, expiredCredential, store)
        }.exceptionOrNull()

        assertTrue(error.toString(), error is QuotaFetchException.AuthExpired)
        assertEquals(
            "Google 토큰 갱신 실패: HTTP 400: invalid_grant (Token has been expired or revoked.)",
            error?.message
        )
    }

    @Test
    fun tokenEndpointOutageIsAServerErrorNotAnExpiredLogin() = runBlocking<Unit> {
        val http = FakeHttp(mapOf(GoogleOAuthConfig.TOKEN_ENDPOINT to FakeResponse(503, "")))

        val error = runCatching {
            GeminiQuotaClient(http.client).fetchQuota(account, expiredCredential, store)
        }.exceptionOrNull()

        assertTrue(error.toString(), error is QuotaFetchException.ServerError)
        assertEquals(503, (error as QuotaFetchException.ServerError).code)
    }

    @Test
    fun credentialsSavedBeforeClientSecretFieldStillDecodeAndUseTheDefaultSecret() {
        val vault = InMemoryKeyValueBackend()
        vault.putString(
            "usagepulse:gemini:g-legacy",
            """{"type":"gemini_pkce","accessToken":"ya29.old","refreshToken":"1//old",""" +
                """"expiryEpochMs":1,"clientId":"${GoogleOAuthConfig.DEFAULT_CLIENT_ID}","companionProject":null}"""
        )
        val legacyStore = SecureAccountStore(vault, InMemoryKeyValueBackend())

        val credential = legacyStore.getCredential(ProviderType.GEMINI, "g-legacy")
            as StoredCredential.GeminiPkceCredential

        assertEquals("ya29.old", credential.accessToken)
        assertNull(credential.clientSecret)
        assertEquals(
            GoogleOAuthConfig.DEFAULT_CLIENT_SECRET,
            GoogleOAuthConfig.resolveClientSecret(credential.clientId!!, credential.clientSecret)
        )
    }

    private companion object {
        const val LOAD_CODE_ASSIST = "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist"
        const val RETRIEVE_USER_QUOTA = "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota"
    }
}
