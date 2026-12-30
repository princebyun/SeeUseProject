package com.usagepulse.android.data

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ClaudeOrganizationOption
import kotlinx.coroutines.test.runTest
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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
    fun sessionCookieIsNeverSentToTheTargetOfARedirect() {
        val http = ClaudeQuotaClient.defaultHttpClient()
        assertFalse(http.followRedirects)
        assertFalse(http.followSslRedirects)
    }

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

        // Still a member of the saved organization: the refusal stands, even when another
        // organization of the login looks better.
        val sameOrg = clientAnswering(403 to "{}", 200 to TWO_ORGS)
        assertTrue(runCatching { sameOrg.poll("old-org") }.exceptionOrNull() is QuotaFetchException.AuthExpired)
        assertEquals(2, requestedPaths.size)

        // Expired session: the lookup is refused as well.
        val expired = clientAnswering(403 to "{}", 401 to "{}")
        assertTrue(runCatching { expired.poll("old-org") }.exceptionOrNull() is QuotaFetchException.AuthExpired)

        // A working organization is never looked up.
        assertNull(clientAnswering(200 to USAGE).poll("old-org").discoveredOrgId)
        assertEquals(1, requestedPaths.size)
    }

    @Test
    fun listsOrganizationsAndMovesTheAccountToTheChosenOne() = runTest {
        val options = clientAnswering(200 to TWO_ORGS)
            .listOrganizations(StoredCredential.ClaudeWebCredential(sessionKey = "key"))
        assertEquals(
            listOf(
                ClaudeOrganizationOption("new-org", "Work", "Claude Max (20x)"),
                ClaudeOrganizationOption("old-org", null, null)
            ),
            options
        )

        val account = TestFixtures.sampleAccount(planLabel = "Claude Pro")
        assertEquals("new-org", account.withOrganization(options[0]).organizationId)
        assertEquals("Claude Max (20x)", account.withOrganization(options[0]).planLabel)
        assertEquals("Claude Pro", account.withOrganization(options[1]).planLabel)
    }

    @Test
    fun answerOfThePreviousOrganizationIsDiscarded() = runTest {
        val (_, _, store) = TestFixtures.createStore()
        store.upsertAccountWithCredential(
            TestFixtures.sampleAccount(organizationId = "old-org"),
            StoredCredential.ClaudeWebCredential(sessionKey = "key")
        )
        lateinit var repository: QuotaRepository
        val http = OkHttpClient.Builder().addInterceptor { chain ->
            // The user chooses another organization while the request is running.
            repository.selectOrganization("c-1", ClaudeOrganizationOption("new-org", null, null))
            Response.Builder()
                .request(chain.request())
                .protocol(Protocol.HTTP_1_1)
                .code(200)
                .message("test")
                .body(USAGE.toResponseBody("application/json".toMediaType()))
                .build()
        }.build()
        repository = QuotaRepository(store, ClaudeQuotaClient(http))

        assertNull(repository.refreshAccountById("c-1", isManual = true))
        assertTrue(store.snapshotsFlow.value.getValue("c-1").windows.isEmpty())
        assertEquals("new-org", store.accountsFlow.value.single().organizationId)
    }

    @Test
    fun renewedSessionForgetsTheOrganizationAndKeepsTheAccount() {
        val expired = TestFixtures.sampleAccount(
            alias = "Work",
            organizationId = "old-org",
            enabled = false,
            authStatus = AuthStatus.AUTH_EXPIRED
        )
        val renewed = expired.withRenewedSession(" ")
        assertEquals(expired.accountId, renewed.accountId)
        assertEquals("Work", renewed.alias)
        assertNull(renewed.organizationId)
        assertTrue(renewed.enabled)
        assertEquals(AuthStatus.ACTIVE, renewed.authStatus)
        assertEquals(expired.planLabel, renewed.planLabel)
    }

    private companion object {
        const val ORGS =
            """[{"uuid":"new-org","rate_limit_tier":"default_claude_max_20x","capabilities":["chat","claude_max"]}]"""
        const val TWO_ORGS =
            """[{"uuid":"new-org","name":"Work","rate_limit_tier":"default_claude_max_20x","capabilities":["chat","claude_max"]},{"uuid":"old-org","capabilities":["chat"]}]"""
        const val USAGE =
            """{"five_hour":{"utilization":22.0,"resets_at":"2026-12-09T12:00:00+00:00"}}"""
    }
}
