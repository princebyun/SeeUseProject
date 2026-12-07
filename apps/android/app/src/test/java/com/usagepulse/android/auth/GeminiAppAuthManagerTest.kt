package com.usagepulse.android.auth

import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.data.InMemoryKeyValueBackend
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.data.StoredCredential
import com.usagepulse.android.testutil.FakeHttp
import com.usagepulse.android.testutil.FakeResponse
import com.usagepulse.android.testutil.formFields
import com.usagepulse.android.testutil.loopbackGet
import com.usagepulse.android.testutil.queryParams
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.net.Socket

class GeminiAppAuthManagerTest {

    private val store = SecureAccountStore(InMemoryKeyValueBackend(), InMemoryKeyValueBackend())
    private val http = FakeHttp(
        mapOf(
            GoogleOAuthConfig.TOKEN_ENDPOINT to FakeResponse(
                200,
                """{"access_token":"ya29.login-access","refresh_token":"1//login-refresh","expires_in":3599}"""
            ),
            GoogleOAuthConfig.USERINFO_ENDPOINT to FakeResponse(200, """{"email":"work@example.com"}""")
        )
    )
    private val manager = GeminiAppAuthManager(store, http.client)

    @Test
    fun loopbackLoginExchangesTheCodeWithTheClientSecretAndStoresTheAccount() = runBlocking<Unit> {
        val pending = manager.startLogin()
        val authParams = queryParams(pending.authorizationUrl)
        val redirectUri = authParams.getValue("redirect_uri")
        assertTrue(redirectUri, redirectUri.matches(Regex("""http://127\.0\.0\.1:\d+/oauth2callback""")))

        var codeReceived = false
        val result = async {
            manager.completeLogin(pending, alias = " Work ", onAuthorizationCodeReceived = { codeReceived = true })
        }
        // The browser follows Google's redirect to the in-app receiver.
        val page = withContext(Dispatchers.IO) {
            loopbackGet("$redirectUri?state=${authParams["state"]}&code=4%2Ftest-code&scope=email")
        }
        assertTrue(page, page.contains("UsagePulse 인증 완료"))

        val account = result.await().getOrThrow()
        assertTrue(codeReceived)
        assertEquals("Work", account.alias)
        assertEquals("work@example.com", account.emailOrIdentifier)
        assertEquals(listOf(account), store.accountsFlow.value)

        val tokenForm = http.requestsTo(GoogleOAuthConfig.TOKEN_ENDPOINT).single().formFields()
        assertEquals("4/test-code", tokenForm["code"])
        assertEquals("authorization_code", tokenForm["grant_type"])
        assertEquals(redirectUri, tokenForm["redirect_uri"])
        assertEquals(GoogleOAuthConfig.DEFAULT_CLIENT_ID, tokenForm["client_id"])
        assertEquals(GoogleOAuthConfig.DEFAULT_CLIENT_SECRET, tokenForm["client_secret"])
        assertEquals(
            authParams["code_challenge"],
            PkceChallenge.challengeFor(tokenForm.getValue("code_verifier"))
        )

        val credential = store.getCredential(ProviderType.GEMINI, account.accountId)
            as StoredCredential.GeminiPkceCredential
        assertEquals("ya29.login-access", credential.accessToken)
        assertEquals("1//login-refresh", credential.refreshToken)
        assertEquals(GoogleOAuthConfig.DEFAULT_CLIENT_ID, credential.clientId)
        assertNull(credential.clientSecret) // the default public secret is resolved, never stored
    }

    @Test
    fun customClientSecretIsSentAndPersisted() = runBlocking<Unit> {
        val customId = "123-custom.apps.googleusercontent.com"
        val pending = manager.startLogin(customClientId = customId, customClientSecret = " custom-secret ")
        val authParams = queryParams(pending.authorizationUrl)
        assertEquals(customId, authParams["client_id"])

        val result = async { manager.completeLogin(pending, alias = "Personal") }
        withContext(Dispatchers.IO) {
            loopbackGet("${authParams["redirect_uri"]}?state=${authParams["state"]}&code=4%2Fcode")
        }
        val account = result.await().getOrThrow()

        val tokenForm = http.requestsTo(GoogleOAuthConfig.TOKEN_ENDPOINT).single().formFields()
        assertEquals("custom-secret", tokenForm["client_secret"])
        val credential = store.getCredential(ProviderType.GEMINI, account.accountId)
            as StoredCredential.GeminiPkceCredential
        assertEquals(customId, credential.clientId)
        assertEquals("custom-secret", credential.clientSecret)
        assertFalse(credential.toString().contains("custom-secret"))
    }

    @Test
    fun redirectWithAForeignStateIsRejectedBeforeCallingGoogle() = runBlocking<Unit> {
        val pending = manager.startLogin()
        val redirectUri = queryParams(pending.authorizationUrl).getValue("redirect_uri")

        val result = async { manager.completeLogin(pending, alias = "Work") }
        withContext(Dispatchers.IO) { loopbackGet("$redirectUri?state=forged&code=4%2Fstolen") }

        val error = result.await().exceptionOrNull()
        assertTrue(error.toString(), error?.message.orEmpty().contains("OAuth state"))
        assertTrue(http.requests.isEmpty())
        assertTrue(store.accountsFlow.value.isEmpty())
    }

    @Test
    fun deniedConsentReportsCancellation() = runBlocking<Unit> {
        val pending = manager.startLogin()
        val authParams = queryParams(pending.authorizationUrl)

        val result = async { manager.completeLogin(pending, alias = "Work") }
        withContext(Dispatchers.IO) {
            loopbackGet("${authParams["redirect_uri"]}?error=access_denied&state=${authParams["state"]}")
        }

        assertEquals("Google 로그인이 취소되었습니다.", result.await().exceptionOrNull()?.message)
        assertTrue(http.requests.isEmpty())
    }

    @Test
    fun tokenEndpointErrorsAreSurfaced() = runBlocking<Unit> {
        val failingHttp = FakeHttp(
            mapOf(
                GoogleOAuthConfig.TOKEN_ENDPOINT to FakeResponse(
                    400,
                    """{"error":"invalid_grant","error_description":"Malformed auth code."}"""
                )
            )
        )
        val failingManager = GeminiAppAuthManager(store, failingHttp.client)
        val pending = failingManager.startLogin()
        val authParams = queryParams(pending.authorizationUrl)

        val result = async { failingManager.completeLogin(pending, alias = "Work") }
        withContext(Dispatchers.IO) {
            loopbackGet("${authParams["redirect_uri"]}?state=${authParams["state"]}&code=bad")
        }

        assertEquals(
            "Google 토큰 교환 실패: HTTP 400: invalid_grant (Malformed auth code.)",
            result.await().exceptionOrNull()?.message
        )
        assertTrue(store.accountsFlow.value.isEmpty())
    }

    @Test
    fun cancellingAPendingLoginReleasesTheLoopbackPort() = runBlocking<Unit> {
        val pending = manager.startLogin()
        val port = java.net.URI(queryParams(pending.authorizationUrl).getValue("redirect_uri")).port

        val waiting = async { manager.completeLogin(pending, alias = "Work") }
        delay(200)
        waiting.cancel()
        pending.cancel()
        withTimeout(5_000) { waiting.join() }
        assertTrue(waiting.isCancelled)

        val connectError = withContext(Dispatchers.IO) {
            runCatching { Socket("127.0.0.1", port).close() }.exceptionOrNull()
        }
        assertTrue(connectError.toString(), connectError is IOException)
    }
}
