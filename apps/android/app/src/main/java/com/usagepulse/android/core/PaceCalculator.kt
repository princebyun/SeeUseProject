package com.usagepulse.android.core

import java.time.Instant
import java.time.ZoneId
import kotlin.math.roundToLong

data class PaceInfo(
    val showPaceMarker: Boolean,
    val elapsedPercent: Double,
    val markerPositionPercent: Double,
    val paceDelta: Double,
    val verdict: PaceVerdict
)

data class ExhaustionForecast(
    val exhaustAtEpochMs: Long,
    val leadBeforeResetMs: Long,
    val labelKo: String,
    val compactLabelKo: String
)

object PaceCalculator {

    const val MIN_FORECAST_ELAPSED_PERCENT = 15.0
    const val MIN_FORECAST_ELAPSED_MS = 30L * 60L * 1000L

    /**
     * Computes Usage.day-style Pace Marker position and burn-rate verdict
     * per shared/UI_DATA_SPEC.md Section 4.
     */
    fun calculate(
        windowKind: WindowKind,
        cycleDurationSeconds: Long?,
        usedPercent: Double,
        resetsAtIso: String?,
        nowEpochMs: Long = System.currentTimeMillis(),
        displayMode: QuotaDisplayMode = QuotaDisplayMode.USED
    ): PaceInfo {
        if (
            resetsAtIso.isNullOrBlank() ||
            windowKind == WindowKind.MONTHLY_EXTRA ||
            windowKind == WindowKind.UNKNOWN
        ) {
            return emptyPace()
        }

        val resetMs = ResetTimeFormatter.parseIsoInstant(resetsAtIso)?.toEpochMilli()
            ?: return emptyPace()

        val cycleSec = cycleDurationSeconds?.takeIf { it > 0L }
            ?: windowKind.defaultCycleSeconds
            ?: return emptyPace()
        val cycleMs = cycleSec * 1000L
        val rawRemainingMs = resetMs - nowEpochMs

        if (rawRemainingMs <= 0L && usedPercent <= 0.0) {
            return emptyPace()
        }

        val remainingMs = rawRemainingMs.coerceIn(0L, cycleMs)
        val elapsedMs = cycleMs - remainingMs
        val elapsedPercent = ThresholdEvaluator.clampPercent(
            (elapsedMs.toDouble() / cycleMs.toDouble()) * 100.0
        )
        val clampedUsed = ThresholdEvaluator.clampPercent(usedPercent)

        val markerPositionPercent = if (displayMode == QuotaDisplayMode.USED) {
            elapsedPercent
        } else {
            ThresholdEvaluator.clampPercent(100.0 - elapsedPercent)
        }

        val paceDelta = clampedUsed - elapsedPercent
        val verdict = when {
            paceDelta <= -5.0 -> PaceVerdict.UNDER_PACE
            paceDelta <= 10.0 -> PaceVerdict.ON_PACE
            else -> PaceVerdict.OVER_PACE
        }

        return PaceInfo(
            showPaceMarker = true,
            elapsedPercent = elapsedPercent,
            markerPositionPercent = markerPositionPercent,
            paceDelta = paceDelta,
            verdict = verdict
        )
    }

    /**
     * Linear exhaustion forecast per shared/UI_DATA_SPEC.md Section 4.4 (100% parity with Windows TS).
     */
    fun calculateExhaustionForecast(
        windowKind: WindowKind,
        cycleDurationSeconds: Long?,
        usedPercent: Double,
        resetsAtIso: String?,
        nowEpochMs: Long = System.currentTimeMillis(),
        zoneId: ZoneId = ZoneId.systemDefault()
    ): ExhaustionForecast? {
        val pace = calculate(
            windowKind = windowKind,
            cycleDurationSeconds = cycleDurationSeconds,
            usedPercent = usedPercent,
            resetsAtIso = resetsAtIso,
            nowEpochMs = nowEpochMs,
            displayMode = QuotaDisplayMode.USED
        )
        if (!pace.showPaceMarker || pace.verdict != PaceVerdict.OVER_PACE) return null
        if (pace.elapsedPercent < MIN_FORECAST_ELAPSED_PERCENT) return null

        val resetMs = ResetTimeFormatter.parseIsoInstant(resetsAtIso)?.toEpochMilli() ?: return null
        val rawRemainingMs = resetMs - nowEpochMs
        if (rawRemainingMs <= 0L) return null

        val cycleSec = cycleDurationSeconds?.takeIf { it > 0L }
            ?: windowKind.defaultCycleSeconds
            ?: return null
        val cycleMs = cycleSec * 1000L
        val remainingMs = rawRemainingMs.coerceIn(0L, cycleMs)
        val elapsedMs = cycleMs - remainingMs
        if (elapsedMs < MIN_FORECAST_ELAPSED_MS) return null

        val clampedUsed = ThresholdEvaluator.clampPercent(usedPercent)
        if (clampedUsed <= 0.0 || clampedUsed >= 100.0) return null

        val msToExhaust = (((100.0 - clampedUsed) / clampedUsed) * elapsedMs.toDouble()).roundToLong()
        val exhaustAtMs = nowEpochMs + msToExhaust
        val leadBeforeResetMs = resetMs - exhaustAtMs
        if (leadBeforeResetMs <= 0L) return null

        val exhaustTime = ResetTimeFormatter.formatShortLocalTime(
            iso = Instant.ofEpochMilli(exhaustAtMs).toString(),
            nowEpochMs = nowEpochMs,
            zoneId = zoneId
        ) ?: return null
        val leadCompact = ResetTimeFormatter.formatCountdown(leadBeforeResetMs).compact
        return ExhaustionForecast(
            exhaustAtEpochMs = exhaustAtMs,
            leadBeforeResetMs = leadBeforeResetMs,
            labelKo = "이 속도면 $exhaustTime 소진 (리셋 $leadCompact 전)",
            compactLabelKo = "이 속도면 $exhaustTime 소진"
        )
    }

    private fun emptyPace() = PaceInfo(
        showPaceMarker = false,
        elapsedPercent = 0.0,
        markerPositionPercent = 0.0,
        paceDelta = 0.0,
        verdict = PaceVerdict.ON_PACE
    )
}
