package com.usagepulse.android.core

import android.util.Log
import java.io.File
import java.io.IOException
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale

/**
 * Diagnostic log for finding the cause of a problem afterwards (T25.9). It stays in the private
 * storage of the app and is never sent anywhere. Every line passes [redact].
 */
object DiagnosticLog {

    @Volatile
    private var file: DiagnosticLogFile? = null

    /** Starts the log in [dir] and also records crashes. */
    fun init(dir: File) {
        if (file != null) return
        file = DiagnosticLogFile(dir)
        val previousHandler = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            log("crash: $error at ${error.stackTrace.firstOrNull()}")
            previousHandler?.uncaughtException(thread, error)
        }
    }

    fun log(message: String) {
        file?.append(message)
    }

    fun failure(tag: String, step: String, error: Throwable) {
        Log.w(tag, "$step failed", error)
        log("$tag: $step failed: $error")
    }

    /** The latest lines, newest first. */
    fun recentLines(): List<String> = file?.recentLines().orEmpty()

    /** Makes one short line without tokens, ids and e-mail addresses (Windows `diagnostics.rs`). */
    fun redact(message: String): String =
        WORD.replace(message.take(MAX_MESSAGE_CHARS)) { word ->
            if ('@' in word.value) {
                "[email]"
            } else {
                word.value.split('.').joinToString(".") { if (isSecret(it)) "[hidden]" else it }
            }
        }.replace(CONTROL, " ")

    private fun isSecret(part: String): Boolean =
        "sk-ant-" in part || (part.length >= MIN_SECRET_CHARS && part.any { it in '0'..'9' })

    private const val MAX_MESSAGE_CHARS = 1_000

    /** Account and organization ids are longer, HTTP codes and dates are shorter. */
    private const val MIN_SECRET_CHARS = 20
    private val WORD = Regex("[A-Za-z0-9\\-_+=%.@]+")
    private val CONTROL = Regex("\\p{Cntrl}")
}

internal class DiagnosticLogFile(
    dir: File,
    private val now: () -> LocalDateTime = LocalDateTime::now
) {
    private val current = File(dir, "diagnostics.log")
    private val previous = File(dir, "diagnostics.old.log")

    /** A log that cannot be written must not disturb the app. */
    @Synchronized
    fun append(message: String) {
        try {
            if (current.length() > MAX_BYTES) {
                previous.delete()
                current.renameTo(previous)
            }
            current.appendText("${TIME_FORMAT.format(now())} ${DiagnosticLog.redact(message)}\n")
        } catch (e: IOException) {
            Log.w("DiagnosticLog", "Log write failed: ${e.javaClass.simpleName}")
        }
    }

    @Synchronized
    fun recentLines(): List<String> = try {
        listOf(previous, current)
            .filter { it.exists() }
            .flatMap { it.readLines() }
            .takeLast(MAX_RECENT_LINES)
            .reversed()
    } catch (e: IOException) {
        emptyList()
    }

    companion object {
        const val MAX_BYTES = 256 * 1024L
        const val MAX_RECENT_LINES = 200
        private val TIME_FORMAT =
            DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss", Locale.ROOT)
    }
}
