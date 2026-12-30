package com.usagepulse.android.auth

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.net.http.SslError
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.SslErrorHandler
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.usagepulse.android.core.DiagnosticLog

/** The claude.ai page inside [ClaudeLoginScreen]: reports its state and the session once signed in. */
internal class ClaudeLoginPage {
    /** Host of the current page. There is no address bar, so the screen shows it. */
    var host by mutableStateOf<String?>(null)
        private set
    var progressPercent by mutableIntStateOf(0)
        private set
    var failed by mutableStateOf(false)
        private set

    /** Changes when the WebView must be created again because its process ended. */
    var generation by mutableIntStateOf(0)
        private set

    private var webView: WebView? = null

    @SuppressLint("SetJavaScriptEnabled")
    fun create(context: Context, onSession: (sessionKey: String) -> Unit): WebView {
        val created = WebView(context)
        webView = created
        created.layoutParams = ViewGroup.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT
        )
        created.settings.javaScriptEnabled = true
        created.settings.domStorageEnabled = true
        created.webViewClient = LoginClient(onSession)
        created.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(view: WebView, newProgress: Int) {
                progressPercent = newProgress
            }
        }
        // Loaded only after the cookies are gone, so that no earlier login is picked up.
        clearWebSession {
            if (webView === created) created.loadUrl(ClaudeWeb.LOGIN_URL)
        }
        return created
    }

    fun release(released: WebView) {
        // One whose process ended is no longer [webView] and may only be destroyed.
        if (released === webView) {
            released.clearCache(true)
            webView = null
        }
        released.destroy()
    }

    fun retry() {
        failed = false
        progressPercent = 0
        val current = webView
        if (current != null) current.reload() else generation += 1
    }

    private fun fail(cause: String) {
        DiagnosticLog.log("login page: $cause")
        failed = true
    }

    private inner class LoginClient(
        private val onSession: (sessionKey: String) -> Unit
    ) : WebViewClient() {
        private var captured = false

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            captureSession()
            if (!request.isForMainFrame) return false
            val target = LoginNavigation.of(request.url.toString(), view.url, request.isRedirect)
            if (target == LoginNavigation.OPEN_IN_BROWSER) {
                try {
                    view.context.startActivity(Intent(Intent.ACTION_VIEW, request.url))
                } catch (_: ActivityNotFoundException) {
                    // No browser is installed: the link does nothing.
                }
            }
            return target != LoginNavigation.ALLOW
        }

        override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
            host = hostOf(url)
        }

        override fun onPageFinished(view: WebView, url: String?) = captureSession()

        /** Also called when a page changes its address without loading, as claude.ai does. */
        override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
            host = hostOf(url)
            captureSession()
        }

        override fun onReceivedError(
            view: WebView,
            request: WebResourceRequest,
            error: WebResourceError
        ) {
            if (request.isForMainFrame) fail("${error.errorCode} ${error.description}")
        }

        override fun onReceivedSslError(view: WebView, handler: SslErrorHandler, error: SslError) {
            handler.cancel()
            if (hostOf(error.url) == host) fail("certificate error ${error.primaryError}")
        }

        /** Without this override the whole app would end together with the page. */
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            if (view === webView) {
                webView = null
                fail("web process ended")
            }
            return true
        }

        private fun hostOf(url: String?): String? = url?.let { Uri.parse(it).host }

        private fun captureSession() {
            if (captured) return
            val cookies = CookieManager.getInstance().getCookie(ClaudeWeb.BASE_URL)
            val sessionKey = ClaudeCookieParser.extractSessionKey(cookies) ?: return
            captured = true
            onSession(sessionKey)
        }
    }

    companion object {
        /** Removes the login from the WebView storage of the app; the accounts are kept elsewhere. */
        fun clearWebSession(onCleared: () -> Unit = {}) {
            WebStorage.getInstance().deleteAllData()
            CookieManager.getInstance().run {
                removeAllCookies { onCleared() }
                flush()
            }
        }
    }
}
