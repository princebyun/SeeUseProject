package com.usagepulse.android.auth

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.net.SocketTimeoutException
import java.net.URLDecoder
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64

/**
 * Google OAuth settings of the default Gemini CLI installed-app ("Desktop") client
 * (google-gemini/gemini-cli `packages/core/src/code_assist/oauth2.ts`), shared with Windows
 * (`apps/windows/src-tauri/src/auth.rs`). Desktop clients accept only loopback redirects and
 * require the client secret on every token request: see `shared/PROVIDER_SPECS.md` §2.1.
 */
object GoogleOAuthConfig {
    const val AUTH_ENDPOINT = "https://accounts.google.com/o/oauth2/v2/auth"
    const val TOKEN_ENDPOINT = "https://oauth2.googleapis.com/token"
    const val USERINFO_ENDPOINT = "https://www.googleapis.com/oauth2/v2/userinfo"
    const val DEFAULT_CLIENT_ID =
        "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com"

    /**
     * Public secret of [DEFAULT_CLIENT_ID]. Google rejects token requests without it
     * (`400 invalid_request: client_secret is missing.`); for installed apps it "is obviously
     * not treated as a secret" (https://developers.google.com/identity/protocols/oauth2#installed).
     */
    const val DEFAULT_CLIENT_SECRET = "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"

    const val CALLBACK_PATH = "/oauth2callback"
    val SCOPES = listOf("openid", "email", "https://www.googleapis.com/auth/cloud-platform")

    /**
     * Chooses the client secret to send with [clientId]: an explicit secret wins; otherwise only
     * the default client gets its public secret, so a custom client is never paired with
     * another client's secret.
     */
    fun resolveClientSecret(clientId: String, explicitSecret: String?): String? =
        explicitSecret?.trim()?.takeIf { it.isNotEmpty() }
            ?: DEFAULT_CLIENT_SECRET.takeIf { clientId == DEFAULT_CLIENT_ID }
}

/** PKCE (RFC 7636, `S256`) values plus the anti-CSRF `state` of one login attempt. */
class PkceChallenge(val verifier: String, val challenge: String, val state: String) {
    override fun toString(): String = "PkceChallenge(verifier=[REDACTED], challenge=$challenge)"

    companion object {
        private val random = SecureRandom()

        fun generate(): PkceChallenge {
            val verifier = randomUrlSafe(32)
            return PkceChallenge(verifier, challengeFor(verifier), randomUrlSafe(16))
        }

        fun challengeFor(verifier: String): String = base64Url(
            MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray(Charsets.US_ASCII))
        )

        private fun randomUrlSafe(byteCount: Int): String =
            base64Url(ByteArray(byteCount).also(random::nextBytes))

        private fun base64Url(bytes: ByteArray): String =
            Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
    }
}

/** Builds the Google authorization URL of a loopback PKCE login. */
fun buildGoogleAuthorizationUrl(
    clientId: String,
    redirectUri: String,
    pkce: PkceChallenge
): String {
    val params = listOf(
        "client_id" to clientId,
        "redirect_uri" to redirectUri,
        "response_type" to "code",
        "scope" to GoogleOAuthConfig.SCOPES.joinToString(" "),
        "code_challenge" to pkce.challenge,
        "code_challenge_method" to "S256",
        "access_type" to "offline",
        "prompt" to "select_account consent",
        "state" to pkce.state
    )
    return GoogleOAuthConfig.AUTH_ENDPOINT + "?" +
        params.joinToString("&") { (key, value) -> "${urlEncode(key)}=${urlEncode(value)}" }
}

/** Query parameters of Google's loopback redirect. */
data class OAuthCallback(val code: String?, val state: String?, val error: String?) {
    override fun toString(): String =
        "OAuthCallback(code=${if (code == null) "null" else "[REDACTED]"}, error=$error)"
}

/**
 * Parses an HTTP request line such as `GET /oauth2callback?code=…&state=… HTTP/1.1`.
 * Returns `null` for anything else, e.g. the browser's `/favicon.ico` request.
 */
fun parseOAuthCallbackRequestLine(requestLine: String): OAuthCallback? {
    val parts = requestLine.trim().split(' ')
    if (parts.size < 2 || parts[0] != "GET") return null
    val target = parts[1]
    if (target.substringBefore('?') != GoogleOAuthConfig.CALLBACK_PATH) return null
    val params = try {
        target.substringAfter('?', missingDelimiterValue = "")
            .split('&')
            .filter { it.isNotEmpty() }
            .associate { pair ->
                urlDecode(pair.substringBefore('=')) to
                    urlDecode(pair.substringAfter('=', missingDelimiterValue = ""))
            }
    } catch (_: IllegalArgumentException) {
        return null // malformed %-escape: not a redirect from Google
    }
    return OAuthCallback(code = params["code"], state = params["state"], error = params["error"])
}

/** The browser did not finish the Google login in time. */
class OAuthRedirectTimeoutException(timeoutMs: Long) :
    IOException("Google 로그인 시간이 초과되었습니다 (${timeoutMs / 1000}초). 다시 시도해 주세요.")

/**
 * One-shot HTTP listener on `127.0.0.1:<ephemeral port>` that receives Google's loopback
 * redirect and answers the browser with a short Korean status page.
 */
class LoopbackRedirectReceiver private constructor(
    private val serverSocket: ServerSocket
) : Closeable {
    val redirectUri: String =
        "http://127.0.0.1:${serverSocket.localPort}${GoogleOAuthConfig.CALLBACK_PATH}"

    /**
     * Suspends until the redirect arrives, [timeoutMs] elapses ([OAuthRedirectTimeoutException])
     * or the calling coroutine is cancelled.
     */
    suspend fun awaitCallback(timeoutMs: Long): OAuthCallback = withContext(Dispatchers.IO) {
        acceptUntil(System.currentTimeMillis() + timeoutMs, timeoutMs)
    }

    private suspend fun acceptUntil(deadlineMs: Long, timeoutMs: Long): OAuthCallback {
        while (true) {
            currentCoroutineContext().ensureActive()
            val remainingMs = deadlineMs - System.currentTimeMillis()
            if (remainingMs <= 0) throw OAuthRedirectTimeoutException(timeoutMs)
            val socket = try {
                serverSocket.soTimeout = remainingMs.coerceAtMost(ACCEPT_POLL_MS).toInt()
                serverSocket.accept()
            } catch (_: SocketTimeoutException) {
                continue
            } catch (e: SocketException) {
                currentCoroutineContext().ensureActive() // closed because the login was cancelled
                throw e
            }
            val callback = try {
                socket.use { answer(it) }
            } catch (_: IOException) {
                null // e.g. a speculative browser connection that never sent a request
            }
            if (callback != null) return callback
        }
    }

    private fun answer(socket: Socket): OAuthCallback? {
        socket.soTimeout = REQUEST_READ_TIMEOUT_MS
        val requestLine =
            readRequestLine(BoundedInputStream(socket.getInputStream(), MAX_REQUEST_HEAD_BYTES))
                ?: return null
        val callback = parseOAuthCallbackRequestLine(requestLine)
        val response = when {
            callback == null -> NOT_FOUND_RESPONSE
            callback.error != null -> htmlPage(
                title = "Google 로그인이 완료되지 않았습니다",
                accent = "#ef4444",
                message = "이 창을 닫고 UsagePulse 앱에서 다시 시도해 주세요."
            )
            else -> htmlPage(
                title = "UsagePulse 인증 완료",
                accent = "#10b981",
                message = "Google 계정 연결을 마무리하고 있습니다. 이 창을 닫으면 앱으로 돌아갑니다."
            )
        }
        // The browser may already be gone; the received callback still counts.
        runCatching {
            socket.getOutputStream().apply {
                write(response)
                flush()
            }
        }
        return callback
    }

    override fun close() {
        runCatching { serverSocket.close() }
    }

    companion object {
        private const val ACCEPT_POLL_MS = 500L
        private const val REQUEST_READ_TIMEOUT_MS = 5_000
        private const val MAX_HEADER_LINES = 100
        private const val MAX_REQUEST_HEAD_BYTES = 16 * 1024

        private val NOT_FOUND_RESPONSE =
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .toByteArray(Charsets.US_ASCII)

        /** Binds an ephemeral loopback port. Blocking: call off the main thread. */
        fun open(): LoopbackRedirectReceiver =
            LoopbackRedirectReceiver(ServerSocket(0, 50, InetAddress.getByName("127.0.0.1")))

        private fun readRequestLine(input: InputStream): String? {
            val reader = input.bufferedReader(Charsets.UTF_8)
            val requestLine = reader.readLine() ?: return null
            runCatching {
                // Drain the header block so closing the socket does not reset the connection.
                repeat(MAX_HEADER_LINES) {
                    if (reader.readLine().isNullOrEmpty()) return requestLine
                }
            }
            return requestLine
        }

        private fun htmlPage(title: String, accent: String, message: String): ByteArray {
            val body = (
                "<!doctype html><html lang=\"ko\"><head><meta charset=\"utf-8\">" +
                    "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">" +
                    "<title>UsagePulse</title></head>" +
                    "<body style=\"margin:0;min-height:100vh;display:flex;align-items:center;" +
                    "justify-content:center;background:#0f172a;color:#f8fafc;font-family:sans-serif\">" +
                    "<div style=\"margin:16px;padding:28px;text-align:center;border:1px solid #334155;" +
                    "border-radius:16px;background:#1e293b\">" +
                    "<h2 style=\"margin-top:0;color:$accent\">$title</h2><p>$message</p></div>" +
                    "</body></html>"
                ).toByteArray(Charsets.UTF_8)
            val head = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n" +
                "Content-Length: ${body.size}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
            return head.toByteArray(Charsets.US_ASCII) + body
        }
    }
}

/** Ends the stream after [remaining] bytes so a request head cannot grow without bound. */
private class BoundedInputStream(
    private val source: InputStream,
    private var remaining: Int
) : InputStream() {
    override fun read(): Int {
        if (remaining <= 0) return -1
        return source.read().also { if (it >= 0) remaining-- }
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (remaining <= 0) return -1
        return source.read(buffer, offset, minOf(length, remaining)).also { if (it > 0) remaining -= it }
    }
}

private fun urlEncode(value: String): String = URLEncoder.encode(value, "UTF-8")

private fun urlDecode(value: String): String = URLDecoder.decode(value, "UTF-8")
