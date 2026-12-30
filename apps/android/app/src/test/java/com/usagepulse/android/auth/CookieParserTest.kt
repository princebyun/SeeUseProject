package com.usagepulse.android.auth

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CookieParserTest {

    @Test
    fun extractsSessionKeyCleanlyFromMultiCookieHeader() {
        val raw = "__cf_bm=xyz123; lastActiveOrg=org-1; sessionKey=sk-ant-sid01-testVALUE_99; theme=dark"
        assertEquals(
            "sk-ant-sid01-testVALUE_99",
            ClaudeCookieParser.extractSessionKey(raw)
        )
        assertNull(ClaudeCookieParser.extractSessionKey("theme=dark; foo=bar"))
        assertNull(ClaudeCookieParser.extractSessionKey(null))
    }

    /** Same cases as `typed_session_key_must_look_like_the_cookie` on Windows. */
    @Test
    fun typedSessionKeyMustLookLikeTheCookie() {
        val key = "sk-ant-sid01-testVALUE_99"
        for (raw in listOf(key, "  $key\n", "sessionKey=$key", "a=1; sessionKey=$key; b=2")) {
            assertEquals(raw, key, ClaudeCookieParser.parseTypedSessionKey(raw))
        }
        for (raw in listOf("", "sk-ant-", "user@example.com and more", "\"$key\"", "$key x", "${key}가")) {
            assertNull(raw, ClaudeCookieParser.parseTypedSessionKey(raw))
        }
    }
}
