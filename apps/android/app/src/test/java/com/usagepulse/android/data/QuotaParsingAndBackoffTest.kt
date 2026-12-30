package com.usagepulse.android.data

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.runIsolated
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import okhttp3.MediaType
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody
import okhttp3.ResponseBody.Companion.toResponseBody
import okio.Buffer
import okio.BufferedSource
import okio.Source
import okio.Timeout
import okio.buffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class QuotaParsingAndBackoffTest {

    @Test
    fun parsesClaudeUsageResponseMatchingWindowsParity() {
        val raw = """
            {
              "five_hour": { "utilization": 48.5, "resets_at": "2026-12-07T07:30:00Z" },
              "seven_day": { "utilization": 76.0, "resets_at": "2026-12-11T01:00:00Z" },
              "seven_day_opus": { "utilization": 15.0, "resets_at": "2026-12-11T01:00:00Z" },
              "seven_day_sonnet": null,
              "extra_usage": {
                "is_enabled": true,
                "monthly_limit": 10000,
                "used_credits": 2500,
                "utilization": 25.0
              }
            }
        """.trimIndent()

        val snap = ClaudeQuotaClient.parseUsageResponse("c1", raw, "2026-12-07T03:00:00Z")
        assertEquals(4, snap.windows.size)
        assertEquals(76.0, snap.peakUsedPercent, 0.01)
        assertEquals(25.0, snap.windows[3].extraCreditsUsedUsd ?: 0.0, 0.01)
        assertEquals(100.0, snap.windows[3].extraCreditsLimitUsd ?: 0.0, 0.01)
    }

    @Test
    fun retryAfterAcceptsSecondsAndHttpDate() {
        val now = java.time.Instant.parse("2026-12-07T05:00:00Z")
        fun parse(raw: String?) = ClaudeQuotaClient.parseRetryAfterSeconds(raw, now)

        assertEquals(120L, parse(" 120 "))
        assertEquals(0L, parse("0"))
        assertEquals(300L, parse("Mon, 07 Dec 2026 05:05:00 GMT"))
        assertEquals(0L, parse("Mon, 07 Dec 2026 04:59:00 GMT"))
        for (invalid in listOf(null, "", "soon", "2026-12-07T05:05:00Z")) {
            assertEquals(null, parse(invalid))
        }
    }

    @Test
    fun backoffRespectsRetryAfter() {
        val dRetry = QuotaRepository.computeBackoffSeconds(150L)
        assertTrue(dRetry in 150L..165L)
    }

    @Test
    fun backoffDelayIsFixedForRateLimitAndErrors() {
        // `delay` within `lo..lo + 15s jitter` (PROVIDER_SPECS.md §3, T15.2 / T16.2).
        fun within(delay: Long, lo: Long) = delay in lo..(lo + 15L)

        // `429` with `retry-after: 0` / a short value, and `5xx` / network errors (no
        // `Retry-After`): fixed 60s on every repeat — no growth.
        repeat(5) { assertTrue(within(QuotaRepository.computeBackoffSeconds(0L), 60L)) }
        assertTrue(within(QuotaRepository.computeBackoffSeconds(5L), 60L))
        repeat(5) { assertTrue(within(QuotaRepository.computeBackoffSeconds(null), 60L)) }
        // A long server `Retry-After` is honored as-is.
        assertTrue(within(QuotaRepository.computeBackoffSeconds(3600L), 3600L))
        // An absurd one neither overflows nor stops polling for good.
        for (extreme in listOf(QuotaRepository.MAX_BACKOFF_SECONDS + 1, Long.MAX_VALUE)) {
            assertEquals(
                QuotaRepository.MAX_BACKOFF_SECONDS,
                QuotaRepository.computeBackoffSeconds(extreme)
            )
        }
    }

    @Test
    fun bodyReadIoExceptionMapsToNetworkErrorInsteadOfCrashing() = runBlocking {
        val throwingBody = object : ResponseBody() {
            override fun contentType(): MediaType = "application/json".toMediaType()
            override fun contentLength(): Long = -1L
            override fun source(): BufferedSource = object : Source {
                override fun read(sink: Buffer, byteCount: Long): Long {
                    throw IOException("truncated stream")
                }
                override fun timeout(): Timeout = Timeout.NONE
                override fun close() = Unit
            }.buffer()
        }
        val http = OkHttpClient.Builder()
            .addInterceptor { chain ->
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(200)
                    .message("OK")
                    .body(throwingBody)
                    .build()
            }
            .build()

        val client = ClaudeQuotaClient(http)
        val account = TestFixtures.sampleAccount(accountId = "c-io", organizationId = "org-1")
        val cred = StoredCredential.ClaudeWebCredential("sk-ant-sid-test")

        val caught = try {
            client.fetchQuota(account, cred)
            null
        } catch (e: QuotaFetchException) {
            e
        }
        assertTrue(caught is QuotaFetchException.NetworkError)
        assertTrue(caught?.message.orEmpty().contains("truncated stream"))
    }

    @Test
    fun repositoryDoesNotResurrectAccountDeletedMidPollAndCatchesUnexpectedErrors() = runBlocking {
        val (_, _, store) = TestFixtures.createStore()
        val acct = TestFixtures.sampleAccount(accountId = "c-del", organizationId = "org-1")
        store.upsertAccountWithCredential(acct, StoredCredential.ClaudeWebCredential("sk-ant-sid"))

        // Delete the account mid-flight inside the HTTP call (simulates concurrent user deletion).
        val deleteMidFlightHttp = OkHttpClient.Builder()
            .addInterceptor { chain ->
                store.deleteAccount("c-del")
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(200)
                    .message("OK")
                    .body("""{"five_hour":{"utilization":20.0,"resets_at":"2026-12-10T10:00:00Z"}}""".toResponseBody("application/json".toMediaType()))
                    .build()
            }
            .build()

        val repo = QuotaRepository(store, ClaudeQuotaClient(deleteMidFlightHttp))
        val updated = repo.refreshAll(isManual = true)
        assertTrue(updated.isEmpty())
        assertTrue(store.accountsFlow.value.isEmpty())
        assertTrue(store.snapshotsFlow.value.isEmpty())

        // Unexpected runtime exception during fetch must not escape refreshAccount.
        val acct2 = TestFixtures.sampleAccount(accountId = "c-boom", organizationId = "org-2")
        store.upsertAccountWithCredential(acct2, StoredCredential.ClaudeWebCredential("sk-ant-sid-2"))
        val boomHttp = OkHttpClient.Builder()
            .addInterceptor { throw IllegalStateException("unexpected runtime failure") }
            .build()
        val repo2 = QuotaRepository(store, ClaudeQuotaClient(boomHttp))
        val snap = repo2.refreshAccountById("c-boom", isManual = true)
        assertNotNull(snap)
        assertTrue(snap!!.isStale)
        assertEquals("", snap.fetchedAt)
        assertEquals(AuthStatus.ERROR, store.accountsFlow.value.first { it.accountId == "c-boom" }.authStatus)
        assertNull(repo2.refreshAccountById("missing-id", isManual = true))
    }

    @Test
    fun postResetImmediateSyncBypassesPollingIntervalGate() = runBlocking {
        val (_, _, store) = TestFixtures.createStore()
        val acct = TestFixtures.sampleAccount(accountId = "c-reset", organizationId = "org-1")
        store.upsertAccountWithCredential(acct, StoredCredential.ClaudeWebCredential("sk-ant-sid"))

        var calls = 0
        val http = OkHttpClient.Builder()
            .addInterceptor { chain ->
                calls += 1
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(200)
                    .message("OK")
                    .body("""{"five_hour":{"utilization":0.0,"resets_at":"2026-12-10T15:00:00Z"}}""".toResponseBody("application/json".toMediaType()))
                    .build()
            }
            .build()
        val repo = QuotaRepository(store, ClaudeQuotaClient(http))

        // First periodic poll hits network.
        assertEquals(1, repo.refreshAll(isManual = false).size)
        assertEquals(1, calls)

        // Immediate second periodic poll without bypass is skipped by interval gate.
        assertEquals(0, repo.refreshAll(isManual = false, bypassIntervalGate = false).size)
        assertEquals(1, calls)

        // Post-reset immediate sync with bypassIntervalGate=true refreshes immediately (XC-2).
        assertEquals(1, repo.refreshAll(isManual = false, bypassIntervalGate = true).size)
        assertEquals(2, calls)
    }

    private fun httpReturning(body: String) = OkHttpClient.Builder()
        .addInterceptor { chain ->
            Response.Builder()
                .request(chain.request())
                .protocol(Protocol.HTTP_1_1)
                .code(200)
                .message("OK")
                .body(body.toResponseBody("application/json".toMediaType()))
                .build()
        }
        .build()

    @Test
    fun failingPostRefreshHookDoesNotLoseTheRefreshedQuota() = runBlocking {
        val (_, _, store) = TestFixtures.createStore()
        store.upsertAccountWithCredential(
            TestFixtures.sampleAccount(accountId = "c-hook", organizationId = "org-1"),
            StoredCredential.ClaudeWebCredential("sk-ant-sid")
        )
        val http = httpReturning(
            """{"five_hour":{"utilization":20.0,"resets_at":"2026-12-10T10:00:00Z"}}"""
        )
        val repo = QuotaRepository(store, ClaudeQuotaClient(http))
        repo.onPostRefreshHook = { throw SecurityException("alarm refused") }

        assertEquals(1, repo.refreshAll(isManual = false).size)
        assertEquals(20.0, store.snapshotsFlow.value.getValue("c-hook").peakUsedPercent, 0.01)
        // The manual path used by the account card is isolated as well.
        assertNotNull(repo.refreshAccountById("c-hook", isManual = true))
    }

    @Test
    fun runIsolatedSwallowsFailuresButNeverCancellation() {
        assertEquals(1, runIsolated("test", "ok") { 1 })
        assertNull(runIsolated("test", "boom") { error("boom") })
        val cancelled = try {
            runIsolated("test", "cancel") { throw CancellationException("stop") }
            false
        } catch (_: CancellationException) {
            true
        }
        assertTrue(cancelled)
    }
}
