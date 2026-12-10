package com.usagepulse.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant
import java.time.ZoneId

class SharedCoreParityTest {

    private val kst: ZoneId = ZoneId.of("Asia/Seoul")

    private data class ResetVector(
        val name: String,
        val nowIso: String,
        val resetIso: String,
        val kind: WindowKind,
        val expectedFull: String,
        val expectedCompactDateTime: String,
        val expectedCompactCountdown: String
    )

    @Test
    fun canonicalResetVectors1To3AndUnknownMatchWindowsParity() {
        val vectors = listOf(
            ResetVector(
                name = "Vector 1: Same-day 5h reset (14:48 -> 16:30 KST Mon)",
                nowIso = "2026-12-07T05:48:00Z",
                resetIso = "2026-12-07T07:30:00Z",
                kind = WindowKind.ROLLING_5H,
                expectedFull = "오늘 오후 4:30 (1h 42m 후)",
                expectedCompactDateTime = "오늘 16:30",
                expectedCompactCountdown = "1h 42m"
            ),
            ResetVector(
                name = "Vector 2: Midnight-crossing 5h reset (22:05 Mon -> 02:15 Tue KST)",
                nowIso = "2026-12-07T13:05:00Z",
                resetIso = "2026-12-07T17:15:00Z",
                kind = WindowKind.ROLLING_5H,
                expectedFull = "내일 12/08(화) 오전 2:15 (4h 10m 후)",
                expectedCompactDateTime = "12/08(화) 02:15",
                expectedCompactCountdown = "4h 10m"
            ),
            ResetVector(
                name = "Vector 3: Weekly 7d reset (12:00 Mon -> 10:00 Fri KST)",
                nowIso = "2026-12-07T03:00:00Z",
                resetIso = "2026-12-11T01:00:00Z",
                kind = WindowKind.WEEKLY_7D,
                expectedFull = "12/11(금) 오전 10:00 (3d 22h 후)",
                expectedCompactDateTime = "12/11(금) 10:00",
                expectedCompactCountdown = "3d 22h"
            ),
            ResetVector(
                name = "Unknown cycle uses short-term reset rules",
                nowIso = "2026-12-07T05:48:00Z",
                resetIso = "2026-12-07T07:30:00Z",
                kind = WindowKind.UNKNOWN,
                expectedFull = "오늘 오후 4:30 (1h 42m 후)",
                expectedCompactDateTime = "오늘 16:30",
                expectedCompactCountdown = "1h 42m"
            )
        )

        for (v in vectors) {
            val nowMs = Instant.parse(v.nowIso).toEpochMilli()
            assertEquals(
                "${v.name} [full]",
                v.expectedFull,
                ResetTimeFormatter.formatResetFull(v.resetIso, v.kind, nowMs, kst)
            )
            assertEquals(
                "${v.name} [compact datetime]",
                v.expectedCompactDateTime,
                ResetTimeFormatter.formatResetCompact(v.resetIso, v.kind, CompactResetMode.DATETIME, nowMs, kst)
            )
            assertEquals(
                "${v.name} [compact countdown]",
                v.expectedCompactCountdown,
                ResetTimeFormatter.formatResetCompact(v.resetIso, v.kind, CompactResetMode.COUNTDOWN, nowMs, kst)
            )
        }
    }

    @Test
    fun vector4_thresholdsAndRemainingModeAnchorToUsedPercent() {
        val thresholdVectors = listOf(
            69.9 to ThresholdLevel.NORMAL,
            70.0 to ThresholdLevel.WARNING,
            84.9 to ThresholdLevel.WARNING,
            85.0 to ThresholdLevel.CRITICAL
        )
        for ((used, expected) in thresholdVectors) {
            assertEquals("used=$used", expected, ThresholdEvaluator.evaluate(used))
        }

        val rem = ThresholdEvaluator.resolveDisplay(88.0, QuotaDisplayMode.REMAINING)
        assertEquals("12% 남음", rem.formattedWithVerb)
        assertEquals(ThresholdLevel.CRITICAL, rem.threshold)
    }

    @Test
    fun paceMarkerMatchesWindowsCalculationAndHandlesUnknownAndOffsetTimestamps() {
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

        val unknown = PaceCalculator.calculate(
            windowKind = WindowKind.UNKNOWN,
            cycleDurationSeconds = null,
            usedPercent = 67.5,
            resetsAtIso = "2026-12-07T07:30:00Z",
            nowEpochMs = Instant.parse("2026-12-07T05:48:00Z").toEpochMilli(),
            displayMode = QuotaDisplayMode.USED
        )
        assertFalse(unknown.showPaceMarker)

        // B11 regression vector: Claude sends `+00:00` offset timestamps, not `Z`.
        val offsetNowMs = ResetTimeFormatter.parseIsoInstant("2026-12-07T05:00:00+00:00")!!.toEpochMilli()
        val offsetPace = PaceCalculator.calculate(
            windowKind = WindowKind.ROLLING_5H,
            cycleDurationSeconds = 18_000L,
            usedPercent = 72.0,
            resetsAtIso = "2026-12-07T07:30:00.000000+00:00",
            nowEpochMs = offsetNowMs,
            displayMode = QuotaDisplayMode.USED
        )
        assertTrue(offsetPace.showPaceMarker)
        assertEquals(50.0, offsetPace.elapsedPercent, 0.01)
        assertEquals(PaceVerdict.OVER_PACE, offsetPace.verdict)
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

        val staleVectors = listOf(
            StaleContext(
                isStale = true,
                authStatus = AuthStatus.RATE_LIMITED,
                authMethod = AuthMethod.WEB_SESSION,
                provider = ProviderType.CLAUDE,
                backoffUntil = "2026-12-09T08:58:18+09:00"
            ) to "리셋 지남 · 08:58 자동 재시도",
            StaleContext(
                isStale = true,
                authStatus = AuthStatus.AUTH_EXPIRED,
                authMethod = AuthMethod.WEB_SESSION,
                provider = ProviderType.CLAUDE
            ) to "리셋 지남 · 다시 로그인 필요",
            StaleContext(
                isStale = true,
                authStatus = AuthStatus.ERROR,
                authMethod = AuthMethod.WEB_SESSION,
                provider = ProviderType.CLAUDE
            ) to "리셋 지남 · 연결 확인 후 자동 재시도"
        )
        for ((ctx, expected) in staleVectors) {
            assertEquals(expected, ResetTimeFormatter.formatStalePastResetLabel(ctx, nowMs, kst))
        }
    }

    @Test
    fun vector5_exhaustionForecastMatchesWindowsAndUiDataSpecSection4_4() {
        // Same-day 5h over-pace: 14:00 KST, reset 16:30 KST (150m elapsed = 50%), used 75% -> 14:50 (1h 40m before reset)
        val sameDayNowMs = Instant.parse("2026-12-07T05:00:00Z").toEpochMilli()
        val sameDay = PaceCalculator.calculateExhaustionForecast(
            windowKind = WindowKind.ROLLING_5H,
            cycleDurationSeconds = 18_000L,
            usedPercent = 75.0,
            resetsAtIso = "2026-12-07T07:30:00Z",
            nowEpochMs = sameDayNowMs,
            zoneId = kst
        )
        assertEquals("이 속도면 14:50 소진 (리셋 1h 40m 전)", sameDay?.labelKo)
        assertEquals("이 속도면 14:50 소진", sameDay?.compactLabelKo)

        // Multi-day 7d over-pace crossing midnight: 12/07 12:00 KST, reset 12/11 12:00 KST (72h elapsed), used 75%
        val weeklyNowMs = Instant.parse("2026-12-07T03:00:00Z").toEpochMilli()
        val weekly = PaceCalculator.calculateExhaustionForecast(
            windowKind = WindowKind.WEEKLY_7D,
            cycleDurationSeconds = 604_800L,
            usedPercent = 75.0,
            resetsAtIso = "2026-12-11T03:00:00Z",
            nowEpochMs = weeklyNowMs,
            zoneId = kst
        )
        assertEquals("이 속도면 12/08 12:00 소진 (리셋 3d 0h 전)", weekly?.labelKo)
        assertEquals("이 속도면 12/08 12:00 소진", weekly?.compactLabelKo)

        // Suppressed: < 15% elapsed (30m of 5h = 10%)
        assertNull(
            PaceCalculator.calculateExhaustionForecast(
                windowKind = WindowKind.ROLLING_5H,
                cycleDurationSeconds = 18_000L,
                usedPercent = 40.0,
                resetsAtIso = Instant.ofEpochMilli(sameDayNowMs + 270L * 60_000L).toString(),
                nowEpochMs = sameDayNowMs,
                zoneId = kst
            )
        )

        // Suppressed: < 30m elapsed (25m of 2h = 20.8%)
        assertNull(
            PaceCalculator.calculateExhaustionForecast(
                windowKind = WindowKind.ROLLING_5H,
                cycleDurationSeconds = 7_200L,
                usedPercent = 60.0,
                resetsAtIso = Instant.ofEpochMilli(sameDayNowMs + 95L * 60_000L).toString(),
                nowEpochMs = sameDayNowMs,
                zoneId = kst
            )
        )

        // Suppressed: on_pace, 100% used, and unknown cycle
        assertNull(
            PaceCalculator.calculateExhaustionForecast(
                windowKind = WindowKind.ROLLING_5H,
                cycleDurationSeconds = 18_000L,
                usedPercent = 55.0,
                resetsAtIso = "2026-12-07T07:30:00Z",
                nowEpochMs = sameDayNowMs,
                zoneId = kst
            )
        )
        assertNull(
            PaceCalculator.calculateExhaustionForecast(
                windowKind = WindowKind.ROLLING_5H,
                cycleDurationSeconds = 18_000L,
                usedPercent = 100.0,
                resetsAtIso = "2026-12-07T07:30:00Z",
                nowEpochMs = sameDayNowMs,
                zoneId = kst
            )
        )
        assertNull(
            PaceCalculator.calculateExhaustionForecast(
                windowKind = WindowKind.UNKNOWN,
                cycleDurationSeconds = null,
                usedPercent = 75.0,
                resetsAtIso = "2026-12-07T07:30:00Z",
                nowEpochMs = sameDayNowMs,
                zoneId = kst
            )
        )
    }
}
