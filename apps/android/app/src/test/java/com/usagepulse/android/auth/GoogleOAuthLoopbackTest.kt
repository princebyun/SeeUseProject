package com.usagepulse.android.auth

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
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GoogleOAuthLoopbackTest {

    @Test
    fun pkceChallengeMatchesRfc7636VectorAndStaysRedacted() {
        // RFC 7636 Appendix B
        assertEquals(
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            PkceChallenge.challengeFor("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")
        )

        val pkce = PkceChallenge.generate()
        assertEquals(43, pkce.verifier.length) // 32 random bytes, base64url without padding
        assertEquals(PkceChallenge.challengeFor(pkce.verifier), pkce.challenge)
        assertFalse(pkce.toString().contains(pkce.verifier))
        assertNotEquals(pkce.state, PkceChallenge.generate().state)
    }

    @Test
    fun authorizationUrlUsesLoopbackRedirectAndS256() {
        val pkce = PkceChallenge("secret-verifier-value", "challenge-value", "state-123")
        val url = buildGoogleAuthorizationUrl(
            GoogleOAuthConfig.DEFAULT_CLIENT_ID,
            "http://127.0.0.1:54321/oauth2callback",
            pkce
        )

        assertTrue(url.startsWith("https://accounts.google.com/o/oauth2/v2/auth?"))
        assertEquals(
            mapOf(
                "client_id" to GoogleOAuthConfig.DEFAULT_CLIENT_ID,
                "redirect_uri" to "http://127.0.0.1:54321/oauth2callback",
                "response_type" to "code",
                "scope" to "openid email https://www.googleapis.com/auth/cloud-platform",
                "code_challenge" to "challenge-value",
                "code_challenge_method" to "S256",
                "access_type" to "offline",
                "prompt" to "select_account consent",
                "state" to "state-123"
            ),
            queryParams(url)
        )
        assertFalse(url.contains("secret-verifier-value"))
        assertFalse(url.contains("com.usagepulse.android")) // custom schemes are rejected by Google
    }

    @Test
    fun parsesOnlyGoogleRedirectRequestLines() {
        assertEquals(
            OAuthCallback(code = "4/0Ab-c d", state = "s1", error = null),
            parseOAuthCallbackRequestLine(
                "GET /oauth2callback?state=s1&code=4%2F0Ab-c+d&scope=email HTTP/1.1"
            )
        )
        assertEquals(
            OAuthCallback(code = null, state = "s1", error = "access_denied"),
            parseOAuthCallbackRequestLine("GET /oauth2callback?error=access_denied&state=s1 HTTP/1.1")
        )
        assertNull(parseOAuthCallbackRequestLine("GET /favicon.ico HTTP/1.1"))
        assertNull(parseOAuthCallbackRequestLine("POST /oauth2callback?code=x&state=s1 HTTP/1.1"))
        assertNull(parseOAuthCallbackRequestLine("GET /oauth2callback?code=%zz HTTP/1.1"))
        assertNull(parseOAuthCallbackRequestLine(""))
        assertFalse(
            OAuthCallback(code = "4/secret-code", state = "s1", error = null)
                .toString().contains("secret-code")
        )
    }

    @Test
    fun pairsTheDefaultClientWithItsPublicSecretOnly() {
        val defaultId = GoogleOAuthConfig.DEFAULT_CLIENT_ID
        val customId = "123-custom.apps.googleusercontent.com"
        assertEquals(
            GoogleOAuthConfig.DEFAULT_CLIENT_SECRET,
            GoogleOAuthConfig.resolveClientSecret(defaultId, null)
        )
        assertEquals(
            GoogleOAuthConfig.DEFAULT_CLIENT_SECRET,
            GoogleOAuthConfig.resolveClientSecret(defaultId, "   ")
        )
        assertEquals("custom-secret", GoogleOAuthConfig.resolveClientSecret(defaultId, " custom-secret "))
        assertEquals("custom-secret", GoogleOAuthConfig.resolveClientSecret(customId, "custom-secret"))
        assertNull(GoogleOAuthConfig.resolveClientSecret(customId, null))
    }

    @Test
    fun receiverAnswersTheBrowserAndReturnsTheRedirect() = runBlocking<Unit> {
        LoopbackRedirectReceiver.open().use { receiver ->
            assertTrue(
                receiver.redirectUri.matches(Regex("""http://127\.0\.0\.1:\d+/oauth2callback"""))
            )
            val callback = async { receiver.awaitCallback(timeoutMs = 10_000) }
            val base = receiver.redirectUri.removeSuffix(GoogleOAuthConfig.CALLBACK_PATH)

            val favicon = withContext(Dispatchers.IO) { loopbackGet("$base/favicon.ico") }
            assertTrue(favicon, favicon.startsWith("HTTP/1.1 404"))

            val page = withContext(Dispatchers.IO) {
                loopbackGet("${receiver.redirectUri}?state=xyz&code=4%2Fabc&scope=email")
            }
            assertTrue(page, page.startsWith("HTTP/1.1 200"))
            assertTrue(page, page.contains("UsagePulse 인증 완료"))

            assertEquals(OAuthCallback(code = "4/abc", state = "xyz", error = null), callback.await())
        }
    }

    @Test
    fun receiverShowsTheErrorPageWhenConsentIsDenied() = runBlocking<Unit> {
        LoopbackRedirectReceiver.open().use { receiver ->
            val callback = async { receiver.awaitCallback(timeoutMs = 10_000) }
            val page = withContext(Dispatchers.IO) {
                loopbackGet("${receiver.redirectUri}?error=access_denied&state=xyz")
            }
            assertTrue(page, page.contains("Google 로그인이 완료되지 않았습니다"))
            assertEquals("access_denied", callback.await().error)
        }
    }

    @Test
    fun receiverTimesOutWithoutARedirect() = runBlocking<Unit> {
        LoopbackRedirectReceiver.open().use { receiver ->
            val error = runCatching { receiver.awaitCallback(timeoutMs = 300) }.exceptionOrNull()
            assertTrue(error.toString(), error is OAuthRedirectTimeoutException)
        }
    }

    @Test
    fun cancellingTheWaitingCoroutineStopsPromptly() = runBlocking<Unit> {
        LoopbackRedirectReceiver.open().use { receiver ->
            val waiting = async { receiver.awaitCallback(timeoutMs = 60_000) }
            delay(200)
            waiting.cancel()
            withTimeout(5_000) { waiting.join() }
            assertTrue(waiting.isCancelled)
        }
    }
}
