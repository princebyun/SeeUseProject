package com.usagepulse.android.auth

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** Where a page change inside the login screen leads (`PROVIDER_SPECS.md` §1.1). */
enum class LoginNavigation {
    ALLOW,
    OPEN_IN_BROWSER,
    BLOCK;

    companion object {
        /** claude.ai and the services it offers for signing in. */
        private val SIGN_IN_HOSTS = listOf(
            "claude.ai",
            "accounts.google.com",
            "appleid.apple.com",
            "login.microsoftonline.com",
            "workos.com"
        )

        /**
         * Pages that claude.ai links to, such as its terms, open in the browser. Company logins can
         * be on any host: they are reached by a redirect of the server and then lead on from there.
         */
        fun of(url: String, currentUrl: String?, isRedirect: Boolean): LoginNavigation {
            val target = url.toHttpUrlOrNull()?.takeIf { it.isHttps } ?: return BLOCK
            val isOnClaude = currentUrl?.toHttpUrlOrNull()?.isOn("claude.ai") ?: true
            return when {
                SIGN_IN_HOSTS.any { target.isOn(it) } -> ALLOW
                isRedirect || !isOnClaude -> ALLOW
                else -> OPEN_IN_BROWSER
            }
        }

        private fun HttpUrl.isOn(domain: String): Boolean =
            host == domain || host.endsWith(".$domain")
    }
}
