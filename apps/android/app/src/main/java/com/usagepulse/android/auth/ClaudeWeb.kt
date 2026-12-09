package com.usagepulse.android.auth

object ClaudeWeb {
    const val BASE_URL = "https://claude.ai"
    const val LOGIN_URL = "$BASE_URL/login"
    const val ORGANIZATIONS_URL = "$BASE_URL/api/organizations"
    const val SESSION_COOKIE_NAME = "sessionKey"
    const val BROWSER_USER_AGENT =
        "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Mobile Safari/537.36"

    fun usageUrl(orgId: String): String = "$ORGANIZATIONS_URL/$orgId/usage"

    fun cookieHeader(sessionKey: String): String = "$SESSION_COOKIE_NAME=${sessionKey.trim()}"
}
