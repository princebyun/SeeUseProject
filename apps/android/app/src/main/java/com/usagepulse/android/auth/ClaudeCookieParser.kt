package com.usagepulse.android.auth

object ClaudeCookieParser {
    /**
     * Extracts `sessionKey` from a standard `Cookie` header string (`a=1; sessionKey=sk-ant-...; b=2`).
     */
    fun extractSessionKey(cookieHeader: String?): String? {
        if (cookieHeader.isNullOrBlank()) return null
        for (segment in cookieHeader.split(';')) {
            val trimmed = segment.trim()
            val eqIdx = trimmed.indexOf('=')
            if (eqIdx <= 0) continue
            val name = trimmed.substring(0, eqIdx).trim()
            val value = trimmed.substring(eqIdx + 1).trim()
            if (name == ClaudeWeb.SESSION_COOKIE_NAME && value.isNotEmpty()) {
                return value
            }
        }
        return null
    }

    /**
     * Reads a `sessionKey` typed or pasted by the user: the value itself or a whole `Cookie`
     * header (`PROVIDER_SPECS.md` §1.1). `null` when it could not be sent as this cookie.
     */
    fun parseTypedSessionKey(raw: String): String? {
        val value = (extractSessionKey(raw) ?: raw).trim()
        val isCookieValue = value.all { it in '!'..'~' && it !in "\",;\\" }
        return value.takeIf {
            it.startsWith("sk-ant-") && it.length >= MIN_SESSION_KEY_CHARS && isCookieValue
        }
    }

    private const val MIN_SESSION_KEY_CHARS = 20
}
