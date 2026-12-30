package com.usagepulse.android.core

import kotlinx.coroutines.CancellationException

/**
 * Runs [block] so that its failure cannot stop the caller's loop or the steps after it (AN-1):
 * the exception is logged and `null` is returned. Coroutine cancellation is always rethrown.
 */
inline fun <T> runIsolated(tag: String, step: String, block: () -> T): T? =
    try {
        block()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        DiagnosticLog.failure(tag, step, e)
        null
    }
