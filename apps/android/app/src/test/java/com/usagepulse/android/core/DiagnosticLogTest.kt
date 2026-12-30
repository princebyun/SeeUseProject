package com.usagepulse.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.time.LocalDateTime

class DiagnosticLogTest {

    @get:Rule
    val folder = TemporaryFolder()

    @Test
    fun hidesSecretsAndIdsButKeepsTheCause() {
        listOf(
            "sk-ant-sid01-abc",
            "ya29.a0AfB_byC1234567890abcdefgh",
            "1//0gAbCdEfGh1234567890-abcdef",
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0",
            "3f2b8c1e-5a77-4c3e-9d10-8a6b1c2d3e4f",
            "someone@example.com"
        ).forEach { secret ->
            val line = DiagnosticLog.redact("request \"$secret\" failed")
            assertTrue(line, line.startsWith("request \"") && line.endsWith("\" failed"))
            assertTrue(line, "[hidden]" in line || "[email]" in line)
            assertFalse(line, secret.split('.', '/', '@').maxBy { it.length } in line)
        }
        assertEquals(
            "QuotaRepository: Post-refresh hook failed: java.io.IOException: HTTP 503 at 10:30",
            DiagnosticLog.redact(
                "QuotaRepository: Post-refresh hook failed: java.io.IOException: HTTP 503\nat 10:30"
            )
        )
        assertEquals(1_000, DiagnosticLog.redact("가".repeat(3_000)).length)
    }

    @Test
    fun showsNewestLinesFirstAndKeepsOnePreviousFile() {
        val log = DiagnosticLogFile(folder.root) { LocalDateTime.of(2026, 12, 30, 9, 5) }
        log.append("first")
        File(folder.root, "diagnostics.log")
            .appendText("x".repeat(DiagnosticLogFile.MAX_BYTES.toInt()) + "\n")
        log.append("second")
        log.append("third")

        assertEquals(2, File(folder.root, "diagnostics.log").readLines().size)
        val recent = log.recentLines()
        assertEquals("2026-12-30 09:05:00 third", recent.first())
        assertEquals("2026-12-30 09:05:00 first", recent.last())
        assertEquals(4, recent.size)
    }
}
