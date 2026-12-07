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
}
