package com.usagepulse.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant
import java.time.ZoneId

class SharedCoreParityTest {

    private val kst: ZoneId = ZoneId.of("Asia/Seoul")

    @Test
    fun vector1_sameDay5hResetFormatsIdenticallyToWindows() {
        val nowMs = Instant.parse("2026-12-07T05:48:00Z").toEpochMilli() // 14:48 KST Mon
        val reset = "2026-12-07T07:30:00Z" // 16:30 KST Mon

        assertEquals(
            "오늘 오후 4:30 (1h 42m 후)",
            ResetTimeFormatter.formatResetFull(reset, WindowKind.ROLLING_5H, nowMs, kst)
        )
        assertEquals(
            "오늘 16:30",
            ResetTimeFormatter.formatResetCompact(
                reset,
                WindowKind.ROLLING_5H,
                CompactResetMode.DATETIME,
                nowMs,
                kst
            )
        )
        assertEquals(
            "1h 42m",
            ResetTimeFormatter.formatResetCompact(
                reset,
                WindowKind.ROLLING_5H,
                CompactResetMode.COUNTDOWN,
                nowMs,
                kst
            )
        )
    }

    @Test
    fun vector2_midnightCrossing5hResetFormatsTomorrowWithDateAndDay() {
        val nowMs = Instant.parse("2026-12-07T13:05:00Z").toEpochMilli() // 22:05 KST Mon 12/07
        val reset = "2026-12-07T17:15:00Z" // 02:15 KST Tue 12/08

        assertEquals(
            "내일 12/08(화) 오전 2:15 (4h 10m 후)",
            ResetTimeFormatter.formatResetFull(reset, WindowKind.ROLLING_5H, nowMs, kst)
        )
        assertEquals(
            "12/08(화) 02:15",
            ResetTimeFormatter.formatResetCompact(
                reset,
                WindowKind.ROLLING_5H,
                CompactResetMode.DATETIME,
                nowMs,
                kst
            )
        )
        assertEquals(
            "4h 10m",
            ResetTimeFormatter.formatResetCompact(
                reset,
                WindowKind.ROLLING_5H,
                CompactResetMode.COUNTDOWN,
                nowMs,
                kst
            )
        )
    }

    @Test
    fun vector3_weekly7dResetAlwaysIncludesDateWeekdayAndMeridiem() {
        val nowMs = Instant.parse("2026-12-07T03:00:00Z").toEpochMilli() // 12:00 KST Mon 12/07
        val reset = "2026-12-11T01:00:00Z" // 10:00 KST Fri 12/11

        assertEquals(
            "12/11(금) 오전 10:00 (3d 22h 후)",
            ResetTimeFormatter.formatResetFull(reset, WindowKind.WEEKLY_7D, nowMs, kst)
        )
        assertEquals(
            "12/11(금) 10:00",
            ResetTimeFormatter.formatResetCompact(
                reset,
                WindowKind.WEEKLY_7D,
                CompactResetMode.DATETIME,
                nowMs,
                kst
            )
        )
        assertEquals(
            "3d 22h",
            ResetTimeFormatter.formatResetCompact(
                reset,
                WindowKind.WEEKLY_7D,
                CompactResetMode.COUNTDOWN,
                nowMs,
                kst
            )
        )
    }

    @Test
    fun vector4_thresholdsAndRemainingModeAnchorToUsedPercent() {
        assertEquals(ThresholdLevel.NORMAL, ThresholdEvaluator.evaluate(69.9))
        assertEquals(ThresholdLevel.WARNING, ThresholdEvaluator.evaluate(70.0))
        assertEquals(ThresholdLevel.WARNING, ThresholdEvaluator.evaluate(84.9))
        assertEquals(ThresholdLevel.CRITICAL, ThresholdEvaluator.evaluate(85.0))

        val rem = ThresholdEvaluator.resolveDisplay(88.0, QuotaDisplayMode.REMAINING)
        assertEquals("12% 남음", rem.formattedWithVerb)
        assertEquals(ThresholdLevel.CRITICAL, rem.threshold)
    }

    @Test
    fun paceMarkerMatchesWindowsCalculation() {
        val nowMs = Instant.parse("2026-12-07T05:00:00Z").toEpochMilli()
        val resetIso = Instant.ofEpochMilli(nowMs + 9_000_000L).toString() // 2.5h left of 5h -> 50%

        val over = PaceCalculator.calculate(
            windowKind = WindowKind.ROLLING_5H,
            cycleDurationSeconds = 18_000L,
            usedPercent = 72.0,
            resetsAtIso = resetIso,
            nowEpochMs = nowMs,
            displayMode = QuotaDisplayMode.USED
        )
        assertTrue(over.showPaceMarker)
        assertEquals(50.0, over.elapsedPercent, 0.01)
        assertEquals(PaceVerdict.OVER_PACE, over.verdict)
    }

    @Test
    fun unknownCycleOmitsPaceMarkerAndFormatsResetWithShortTermRules() {
        val nowMs = Instant.parse("2026-12-07T05:48:00Z").toEpochMilli() // 14:48 KST Mon
        val reset = "2026-12-07T07:30:00Z" // 16:30 KST Mon

        val pace = PaceCalculator.calculate(
            windowKind = WindowKind.UNKNOWN,
            cycleDurationSeconds = null,
            usedPercent = 67.5,
            resetsAtIso = reset,
            nowEpochMs = nowMs,
            displayMode = QuotaDisplayMode.USED
        )
        assertFalse(pace.showPaceMarker)
        assertEquals(
            "오늘 오후 4:30 (1h 42m 후)",
            ResetTimeFormatter.formatResetFull(reset, WindowKind.UNKNOWN, nowMs, kst)
        )
        assertEquals(
            "오늘 16:30",
            ResetTimeFormatter.formatResetCompact(
                reset,
                WindowKind.UNKNOWN,
                CompactResetMode.DATETIME,
                nowMs,
                kst
            )
        )
    }

    @Test
    fun paceCalculatorParsesClaudeOffsetTimestampsOnAllApiLevels() {
        // B11 regression vector: Claude sends `+00:00` offset timestamps, not `Z`.
        val nowMs = ResetTimeFormatter.parseIsoInstant("2026-12-07T05:00:00+00:00")!!.toEpochMilli()
        val resetWithOffset = "2026-12-07T07:30:00.000000+00:00" // 2.5h left of 5h -> 50% elapsed

        val pace = PaceCalculator.calculate(
            windowKind = WindowKind.ROLLING_5H,
            cycleDurationSeconds = 18_000L,
            usedPercent = 72.0,
            resetsAtIso = resetWithOffset,
            nowEpochMs = nowMs,
            displayMode = QuotaDisplayMode.USED
        )
        assertTrue(pace.showPaceMarker)
        assertEquals(50.0, pace.elapsedPercent, 0.01)
        assertEquals(PaceVerdict.OVER_PACE, pace.verdict)
    }

    @Test
    fun stalePastResetLabelsMatchWindowsAndUiDataSpecSection3_4() {
        val nowMs = ResetTimeFormatter.parseIsoInstant("2026-12-09T08:07:00+09:00")!!.toEpochMilli()
        assertTrue(ResetTimeFormatter.isResetPast("2026-12-08T18:29:00+09:00", nowMs))
        assertFalse(ResetTimeFormatter.isResetPast("2026-12-09T12:00:00+09:00", nowMs))

        assertEquals(
            "12/08 14:00",
            ResetTimeFormatter.formatShortLocalTime("2026-12-08T14:00:37+09:00", nowMs, kst)
        )
        assertEquals(
            "08:58",
            ResetTimeFormatter.formatShortLocalTime("2026-12-09T08:58:18+09:00", nowMs, kst)
        )

        assertEquals(
            "리셋 지남 · 08:58 자동 재시도",
            ResetTimeFormatter.formatStalePastResetLabel(
                StaleContext(
                    isStale = true,
                    authStatus = AuthStatus.RATE_LIMITED,
                    authMethod = AuthMethod.WEB_SESSION,
                    provider = ProviderType.CLAUDE,
                    backoffUntil = "2026-12-09T08:58:18+09:00"
                ),
                nowMs,
                kst
            )
        )
        assertEquals(
            "리셋 지남 · 다시 로그인 필요",
            ResetTimeFormatter.formatStalePastResetLabel(
                StaleContext(
                    isStale = true,
                    authStatus = AuthStatus.AUTH_EXPIRED,
                    authMethod = AuthMethod.WEB_SESSION,
                    provider = ProviderType.CLAUDE
                ),
                nowMs,
                kst
            )
        )
        assertEquals(
            "리셋 지남 · 연결 확인 후 자동 재시도",
            ResetTimeFormatter.formatStalePastResetLabel(
                StaleContext(
                    isStale = true,
                    authStatus = AuthStatus.ERROR,
                    authMethod = AuthMethod.WEB_SESSION,
                    provider = ProviderType.CLAUDE
                ),
                nowMs,
                kst
            )
        )
    }
}
