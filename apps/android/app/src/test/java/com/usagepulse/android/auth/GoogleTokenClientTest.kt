package com.usagepulse.android.auth

import com.usagepulse.android.testutil.FakeHttp
import com.usagepulse.android.testutil.FakeResponse
import com.usagepulse.android.testutil.formFields
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class GoogleTokenClientTest {

    private val tokenEndpoint = GoogleOAuthConfig.TOKEN_ENDPOINT

    @Test
    fun codeExchangeSendsVerifierRedirectAndTheDefaultClientSecret() {
        val http = FakeHttp(
            mapOf(
                tokenEndpoint to FakeResponse(
                    200,
                    """{"access_token":"ya29.test-access","refresh_token":"1//test-refresh",""" +
                        """"expires_in":3599,"scope":"email","token_type":"Bearer"}"""
                )
            )
        )
        val clientId = GoogleOAuthConfig.DEFAULT_CLIENT_ID

        val tokens = GoogleTokenClient(http.client).exchangeAuthorizationCode(
            clientId = clientId,
            clientSecret = GoogleOAuthConfig.resolveClientSecret(clientId, null),
            code = "4/0Ab-code",
            codeVerifier = "verifier-123",
            redirectUri = "http://127.0.0.1:53682/oauth2callback"
        )

        assertEquals("ya29.test-access", tokens.accessToken)
        assertEquals("1//test-refresh", tokens.refreshToken)
        assertEquals(3599L, tokens.expiresInSeconds)
        assertFalse(tokens.toString().contains("ya29."))

        val request = http.requests.single()
        assertEquals("POST", request.method)
        assertEquals(tokenEndpoint, request.url.toString())
        assertEquals(
            mapOf(
                "client_id" to clientId,
                "code" to "4/0Ab-code",
                "code_verifier" to "verifier-123",
                "grant_type" to "authorization_code",
                "redirect_uri" to "http://127.0.0.1:53682/oauth2callback",
                "client_secret" to GoogleOAuthConfig.DEFAULT_CLIENT_SECRET
            ),
            request.formFields()
        )
    }

    @Test
    fun refreshSendsTheClientSecretAndSurfacesGoogleErrors() {
        val http = FakeHttp(
            mapOf(
                tokenEndpoint to FakeResponse(
                    400,
                    """{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"""
                )
            )
        )

        val error = assertThrows(GoogleOAuthException::class.java) {
            GoogleTokenClient(http.client).refreshAccessToken(
                clientId = GoogleOAuthConfig.DEFAULT_CLIENT_ID,
                clientSecret = GoogleOAuthConfig.DEFAULT_CLIENT_SECRET,
                refreshToken = "1//expired"
            )
        }

        assertEquals(400, error.httpStatus)
        assertEquals("invalid_grant", error.error)
        assertEquals("HTTP 400: invalid_grant (Token has been expired or revoked.)", error.message)
        assertEquals(
            mapOf(
                "client_id" to GoogleOAuthConfig.DEFAULT_CLIENT_ID,
                "refresh_token" to "1//expired",
                "grant_type" to "refresh_token",
                "client_secret" to GoogleOAuthConfig.DEFAULT_CLIENT_SECRET
            ),
            http.requests.single().formFields()
        )
    }

    @Test
    fun customClientWithoutSecretSendsNoClientSecret() {
        val http = FakeHttp(mapOf(tokenEndpoint to FakeResponse(200, """{"access_token":"ya29.x"}""")))
        val customId = "123-custom.apps.googleusercontent.com"

        val tokens = GoogleTokenClient(http.client).refreshAccessToken(
            clientId = customId,
            clientSecret = GoogleOAuthConfig.resolveClientSecret(customId, null),
            refreshToken = "1//custom"
        )

        assertNull(tokens.refreshToken)
        assertFalse(http.requests.single().formFields().containsKey("client_secret"))
    }

    @Test
    fun nonJsonErrorBodyStillReportsTheHttpStatus() {
        val http = FakeHttp(mapOf(tokenEndpoint to FakeResponse(502, "<html>Bad Gateway</html>")))

        val error = assertThrows(GoogleOAuthException::class.java) {
            GoogleTokenClient(http.client).refreshAccessToken(
                GoogleOAuthConfig.DEFAULT_CLIENT_ID,
                GoogleOAuthConfig.DEFAULT_CLIENT_SECRET,
                "1//any"
            )
        }

        assertEquals(502, error.httpStatus)
        assertEquals("HTTP 502", error.message)
    }
}
