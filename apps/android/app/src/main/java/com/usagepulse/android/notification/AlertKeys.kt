package com.usagepulse.android.notification

import com.usagepulse.android.core.ResetTimeFormatter

/** Reads the reset time inside `[reset_done:]<account>:<window>:<resetsAt>[:<percent>]` keys. */
object AlertKeys {
    /** How long a finished cycle is remembered. An older reset is no longer announced either. */
    const val RETENTION_MS = 24 * 60 * 60_000L

    private val CYCLE_KEY =
        Regex("""^((?:reset_done:)?[^:]+:[^:]+:)(\d{4}-\d{2}-\d{2}T.+?)(:(?:70|85))?$""")

    fun resetTimeOf(key: String): String? = CYCLE_KEY.find(key)?.groupValues?.get(2)

    /** Rewrites a key saved before T22.9 (raw sub-second reset time) to the current format. */
    fun normalize(key: String): String {
        val (prefix, resetsAt, threshold) = CYCLE_KEY.find(key)?.destructured ?: return key
        return prefix + ResetTimeFormatter.normalizeResetIso(resetsAt) + threshold
    }
}
