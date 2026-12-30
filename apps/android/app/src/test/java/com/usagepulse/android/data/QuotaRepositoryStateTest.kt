package com.usagepulse.android.data

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ResetTimeFormatter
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
import org.junit.Before
import org.junit.Test
import java.io.IOException
import java.security.ProviderException
import java.time.Instant

/** Transitions between the account states of `PROVIDER_SPECS.md` §3, driven by a fake clock. */
class QuotaRepositoryStateTest {
    private var nowMs = Instant.parse("2026-12-10T01:00:00Z").toEpochMilli()
    private var requests = 0

    /** Answer of the next requests: a status code, or `null` for a broken connection. */
    private var answer: Int? = 200
    private var retryAfter: String? = null

    private var contentType = "application/json"
    private val handle = TestFixtures.createStore()
    private val store = handle.store
    private val repository = QuotaRepository(
        store = store,
        claudeClient = ClaudeQuotaClient(
            OkHttpClient.Builder().addInterceptor { chain ->
                requests += 1
                val code = answer ?: throw IOException("connection reset")
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(code)
                    .message("test")
                    .apply { retryAfter?.let { header("Retry-After", it) } }
                    .header("Content-Type", contentType)
                    .body(USAGE.toResponseBody("application/json".toMediaType()))
                    .build()
            }.build()
        ),
        clock = { nowMs }
    )

    private val account: ProviderAccount get() = store.accountsFlow.value.single()
    private val snapshot get() = store.snapshotsFlow.value.getValue(account.accountId)

    @Before
    fun connectAccount() {
        store.upsertAccountWithCredential(
            TestFixtures.sampleAccount(organizationId = "org-1"),
            StoredCredential.ClaudeWebCredential("key")
        )
    }

    /** Returns whether a request was sent. The polling interval is left out: only the state decides. */
    private suspend fun poll(isManual: Boolean, afterSeconds: Long = 60): Boolean {
        nowMs += afterSeconds * 1000
        val before = requests
        repository.refreshAll(isManual, bypassIntervalGate = true)
        return requests > before
    }

    private fun backoffSeconds(): Long =
        (ResetTimeFormatter.parseIsoInstant(account.backoffUntil)!!.toEpochMilli() - nowMs) / 1000

    @Test
    fun serverErrorKeepsTheLastValuesAndRetriesAfterAFixedDelay() = runTest {
        assertTrue(poll(isManual = false))
        assertEquals(AuthStatus.ACTIVE, account.authStatus)

        val causes = mapOf(
            500 to "서버 오류 (HTTP 500)",
            404 to "예상하지 못한 응답 (HTTP 404)",
            null to "네트워크 연결 실패"
        )
        for ((failure, cause) in causes) {
            answer = failure
            retryAfter = "3600" // Only honored for 429.
            assertTrue("$failure", poll(isManual = false, afterSeconds = 120))
            assertEquals(AuthStatus.ERROR, account.authStatus)
            assertTrue("$failure", backoffSeconds() in 60..75)
            assertTrue(snapshot.isStale)
            assertEquals(cause, snapshot.errorMessage)
            assertEquals(20.0, snapshot.windows.single().usedPercent, 0.01)

            // The automatic poll waits for the backoff.
            assertFalse(poll(isManual = false, afterSeconds = 30))
        }

        // A manual refresh does not wait, and success clears every trace of the failure.
        answer = 200
        assertTrue(poll(isManual = true, afterSeconds = 1))
        assertEquals(AuthStatus.ACTIVE, account.authStatus)
        assertNull(account.backoffUntil)
        assertFalse(snapshot.isStale)
        assertNull(snapshot.errorMessage)
    }

    @Test
    fun firewallPageIsATemporaryFailureAndNotAnExpiredLogin() = runTest {
        answer = 403
        contentType = "text/html; charset=UTF-8"
        assertTrue(poll(isManual = false))
        assertEquals(AuthStatus.ERROR, account.authStatus)
        assertTrue(backoffSeconds() in 60..75)
        assertEquals("접속이 일시적으로 차단됨 (HTTP 403)", snapshot.errorMessage)
        assertEquals("the organization is not looked up again", 1, requests)

        contentType = "application/json"
        assertTrue(poll(isManual = false, afterSeconds = 120))
        assertEquals(AuthStatus.AUTH_EXPIRED, account.authStatus)
    }

    @Test
    fun unavailableKeystoreIsATemporaryFailureAndAMissingLoginIsNot() = runTest {
        handle.vaultKeys.failure = ProviderException("Keystore busy")
        assertFalse(poll(isManual = false))
        assertEquals(AuthStatus.ERROR, account.authStatus)
        assertTrue(backoffSeconds() in 60..75)
        assertEquals("보안 저장소를 일시적으로 사용할 수 없음", snapshot.errorMessage)

        handle.vaultKeys.failure = null
        assertTrue(poll(isManual = false, afterSeconds = 120))
        assertEquals(AuthStatus.ACTIVE, account.authStatus)

        handle.vaultKeys.key = null
        assertFalse(poll(isManual = false))
        assertEquals(AuthStatus.AUTH_EXPIRED, account.authStatus)
        assertEquals("암호화 저장소에 인증 정보가 없습니다.", snapshot.errorMessage)
    }

    @Test
    fun rateLimitHoldsBackManualRefreshesToo() = runTest {
        answer = 429
        retryAfter = "300"
        assertTrue(poll(isManual = false))
        assertEquals(AuthStatus.RATE_LIMITED, account.authStatus)
        assertTrue(backoffSeconds() in 300..315)

        answer = 200
        assertFalse(poll(isManual = true, afterSeconds = 200))
        assertFalse(poll(isManual = false, afterSeconds = 60))
        assertEquals(AuthStatus.RATE_LIMITED, account.authStatus)
        assertTrue(poll(isManual = false, afterSeconds = 60))
        assertEquals(AuthStatus.ACTIVE, account.authStatus)
    }

    @Test
    fun clockPutBackNeitherStopsPollingNorExtendsAWait() = runTest {
        val threeHoursBack = -3 * 3600L
        assertTrue(poll(isManual = true))
        nowMs += threeHoursBack * 1000
        val before = requests
        repository.refreshAll(isManual = false)
        assertEquals("the interval counts again", before + 1, requests)

        assertTrue(poll(isManual = true, afterSeconds = 60))
        assertTrue("the cooldown is over", poll(isManual = true, afterSeconds = threeHoursBack))

        answer = 429
        assertTrue(poll(isManual = false))
        assertTrue("the backoff is over", poll(isManual = false, afterSeconds = threeHoursBack))
        assertFalse(poll(isManual = false, afterSeconds = 1))

        // After a restart the last attempt is unknown: only a wait that is too long to be real tells.
        repository.removeAccountRuntime(account.accountId)
        assertFalse(poll(isManual = false, afterSeconds = 1))
        assertTrue(poll(isManual = false, afterSeconds = -25 * 3600L))
    }

    @Test
    fun expiredLoginStopsAutomaticPollsUntilAManualRefreshSucceeds() = runTest {
        answer = 401
        assertTrue(poll(isManual = false))
        assertEquals(AuthStatus.AUTH_EXPIRED, account.authStatus)
        assertNull(account.backoffUntil)

        answer = 200
        assertFalse(poll(isManual = false, afterSeconds = 3600))
        assertTrue(poll(isManual = true))
        assertEquals(AuthStatus.ACTIVE, account.authStatus)
    }

    @Test
    fun manualRefreshHasACooldownAndPausedAccountsAreNeverPolled() = runTest {
        assertTrue(poll(isManual = true))
        assertFalse(poll(isManual = true, afterSeconds = 14))
        assertTrue(poll(isManual = true, afterSeconds = 1))

        store.updateAccountIfPresent(account.accountId) { it.copy(enabled = false) }
        assertFalse(poll(isManual = true))
        assertFalse(poll(isManual = false))
    }

    private companion object {
        const val USAGE =
            """{"five_hour":{"utilization":20.0,"resets_at":"2026-12-10T10:00:00Z"}}"""
    }
}
