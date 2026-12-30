package com.usagepulse.android.auth

import com.usagepulse.android.auth.LoginNavigation.ALLOW
import com.usagepulse.android.auth.LoginNavigation.BLOCK
import com.usagepulse.android.auth.LoginNavigation.OPEN_IN_BROWSER
import org.junit.Assert.assertEquals
import org.junit.Test

class LoginNavigationTest {
    private fun fromClaude(url: String, isRedirect: Boolean = false) =
        LoginNavigation.of(url, ClaudeWeb.LOGIN_URL, isRedirect)

    @Test
    fun signInServicesStayInTheLoginScreen() {
        for (url in listOf(
            "https://claude.ai/new",
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=x",
            "https://appleid.apple.com/auth/authorize",
            "https://api.workos.com/sso/authorize"
        )) {
            assertEquals(url, ALLOW, fromClaude(url))
        }
    }

    @Test
    fun companyLoginIsReachedByRedirectAndLeadsBack() {
        val company = "https://login.company.example/start"
        assertEquals(ALLOW, fromClaude(company, isRedirect = true))
        assertEquals(ALLOW, LoginNavigation.of("https://mfa.example/", company, false))
        assertEquals(ALLOW, LoginNavigation.of("https://claude.ai/sso", company, false))
    }

    @Test
    fun otherLinksOpenInTheBrowserAndOtherSchemesAreBlocked() {
        for (url in listOf(
            "https://www.anthropic.com/legal/privacy",
            "https://claude.ai.evil.example/login",
            "https://notclaude.ai/login"
        )) {
            assertEquals(url, OPEN_IN_BROWSER, fromClaude(url))
        }
        for (url in listOf(
            "http://claude.ai/login",
            "intent://scan/#Intent;scheme=zxing;end",
            "file:///data/data/com.usagepulse.android/shared_prefs/x.xml",
            "javascript:alert(1)",
            ""
        )) {
            assertEquals(url, BLOCK, fromClaude(url))
            assertEquals(url, BLOCK, fromClaude(url, isRedirect = true))
        }
    }
}
