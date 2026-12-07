package com.usagepulse.android.core

import java.time.Instant

data class PaceInfo(
    val showPaceMarker: Boolean,
    val elapsedPercent: Double,
    val markerPositionPercent: Double,
    val paceDelta: Double,
    val verdict: PaceVerdict
)

object PaceCalculator {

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

        val resetMs = try {
            Instant.parse(resetsAtIso).toEpochMilli()
        } catch (_: Exception) {
            return emptyPace()
        }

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

    private fun emptyPace() = PaceInfo(
        showPaceMarker = false,
        elapsedPercent = 0.0,
        markerPositionPercent = 0.0,
        paceDelta = 0.0,
        verdict = PaceVerdict.ON_PACE
    )
}
