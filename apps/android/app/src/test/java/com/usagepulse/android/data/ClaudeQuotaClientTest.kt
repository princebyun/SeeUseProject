package com.usagepulse.android.data

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AuthStatus
import kotlinx.coroutines.test.runTest
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ClaudeQuotaClientTest {
    private val requestedPaths = mutableListOf<String>()

    /** Client whose requests are answered in order with [responses], without any network access. */
    private fun clientAnswering(vararg responses: Pair<Int, String>): ClaudeQuotaClient {
        val remaining = ArrayDeque(responses.toList())
        requestedPaths.clear()
        val http = OkHttpClient.Builder().addInterceptor { chain ->
            requestedPaths += chain.request().url.encodedPath
            val (code, body) = remaining.removeFirst()
            Response.Builder()
                .request(chain.request())
                .protocol(Protocol.HTTP_1_1)
                .code(code)
                .message("test")
                .body(body.toResponseBody("application/json".toMediaType()))
                .build()
        }.build()
        return ClaudeQuotaClient(http)
    }

    private suspend fun ClaudeQuotaClient.poll(savedOrgId: String?) = fetchQuota(
        TestFixtures.sampleAccount(organizationId = savedOrgId),
        StoredCredential.ClaudeWebCredential(sessionKey = "key")
    )

    @Test
    fun refusedSavedOrganizationIsLookedUpAgainOnce() = runTest {
        for (refusal in listOf(403, 404)) {
            val result = clientAnswering(refusal to "{}", 200 to ORGS, 200 to USAGE).poll("old-org")
            assertEquals("new-org", result.discoveredOrgId)
            assertEquals("Claude Max (20x)", result.discoveredPlanLabel)
            assertEquals(
                listOf(
                    "/api/organizations/old-org/usage",
                    "/api/organizations",
                    "/api/organizations/new-org/usage"
                ),
                requestedPaths
            )
        }

        // The same organization again: the refusal stands and is not requested a second time.
        val sameOrg = clientAnswering(403 to "{}", 200 to ORGS)
        assertTrue(runCatching { sameOrg.poll("new-org") }.exceptionOrNull() is QuotaFetchException.AuthExpired)
        assertEquals(2, requestedPaths.size)

        // Expired session: the lookup is refused as well.
        val expired = clientAnswering(403 to "{}", 401 to "{}")
        assertTrue(runCatching { expired.poll("old-org") }.exceptionOrNull() is QuotaFetchException.AuthExpired)

        // A working organization is never looked up.
        assertNull(clientAnswering(200 to USAGE).poll("old-org").discoveredOrgId)
        assertEquals(1, requestedPaths.size)
    }

    @Test
    fun renewedSessionForgetsTheOrganizationAndKeepsTheAccount() {
        val expired = TestFixtures.sampleAccount(
            alias = "Work",
            organizationId = "old-org",
            authStatus = AuthStatus.AUTH_EXPIRED
        )
        val renewed = expired.withRenewedSession(" ")
        assertEquals(expired.accountId, renewed.accountId)
        assertEquals("Work", renewed.alias)
        assertNull(renewed.organizationId)
        assertEquals(AuthStatus.ACTIVE, renewed.authStatus)
        assertEquals(expired.planLabel, renewed.planLabel)
    }

    private companion object {
        const val ORGS =
            """[{"uuid":"new-org","rate_limit_tier":"default_claude_max_20x","capabilities":["chat","claude_max"]}]"""
        const val USAGE =
            """{"five_hour":{"utilization":22.0,"resets_at":"2026-12-09T12:00:00+00:00"}}"""
    }
}
