package com.usagepulse.android.testutil

import okhttp3.FormBody
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import java.net.Socket
import java.net.URI
import java.net.URLDecoder
import java.util.concurrent.CopyOnWriteArrayList

/** Canned answer of [FakeHttp] for one URL. */
data class FakeResponse(val status: Int, val body: String)

/**
 * OkHttp client whose requests never leave the JVM: each request is recorded and answered from
 * [routes] (keyed by URL without query string; unknown URLs get 404), so tests need no network.
 */
class FakeHttp(private val routes: Map<String, FakeResponse>) {
    val requests = CopyOnWriteArrayList<Request>()

    val client: OkHttpClient = OkHttpClient.Builder()
        .addInterceptor { chain ->
            val request = chain.request()
            requests += request
            val canned = routes[request.url.newBuilder().query(null).build().toString()]
                ?: FakeResponse(404, "")
            Response.Builder()
                .request(request)
                .protocol(Protocol.HTTP_1_1)
                .code(canned.status)
                .message("Fake")
                .body(canned.body.toResponseBody("application/json; charset=utf-8".toMediaType()))
                .build()
        }
        .build()

    fun requestsTo(url: String): List<Request> = requests.filter { it.url.toString() == url }
}

/** Decoded fields of a form-encoded request body. */
fun Request.formFields(): Map<String, String> {
    val form = body as FormBody
    return (0 until form.size).associate { form.name(it) to form.value(it) }
}

/** Decoded query parameters of [url]. */
fun queryParams(url: String): Map<String, String> =
    URI(url).rawQuery.split('&').associate { pair ->
        URLDecoder.decode(pair.substringBefore('='), "UTF-8") to
            URLDecoder.decode(pair.substringAfter('=', missingDelimiterValue = ""), "UTF-8")
    }

/** Sends a browser-like `GET` to a loopback [url] and returns the raw HTTP response. */
fun loopbackGet(url: String): String {
    val uri = URI(url)
    val target = uri.rawPath + (uri.rawQuery?.let { "?$it" } ?: "")
    return Socket(uri.host, uri.port).use { socket ->
        socket.soTimeout = 10_000
        socket.getOutputStream().apply {
            write(
                "GET $target HTTP/1.1\r\nHost: ${uri.host}:${uri.port}\r\nAccept: text/html\r\n\r\n"
                    .toByteArray(Charsets.US_ASCII)
            )
            flush()
        }
        socket.getInputStream().readBytes().toString(Charsets.UTF_8)
    }
}
