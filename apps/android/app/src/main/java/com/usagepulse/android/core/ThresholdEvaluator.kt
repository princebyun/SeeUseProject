package com.usagepulse.android.core

import java.util.Locale
import kotlin.math.roundToInt

data class DisplayPercentageResult(
    val numericPercent: Double,
    val roundedPercent: Int,
    val formattedPercent: String,
    val formattedWithVerb: String,
    val barFillFraction: Float,
    val threshold: ThresholdLevel
)

object ThresholdEvaluator {

    const val WARNING_PERCENT: Double = 70.0
    const val CRITICAL_PERCENT: Double = 85.0
    const val WARNING_ALERT_PERCENT: Int = 70
    const val CRITICAL_ALERT_PERCENT: Int = 85

    fun clampPercent(value: Double): Double {
        if (!value.isFinite()) return 0.0
        return value.coerceIn(0.0, 100.0)
    }

    /**
     * Strictly evaluates against `usedPercent` per shared/UI_DATA_SPEC.md Section 5:
     * - < 70% -> NORMAL (안정)
     * - 70% .. < 85% -> WARNING (주의)
     * - >= 85% -> CRITICAL (경고)
     */
    fun evaluate(usedPercent: Double): ThresholdLevel {
        val clamped = clampPercent(usedPercent)
        return when {
            clamped >= CRITICAL_PERCENT -> ThresholdLevel.CRITICAL
            clamped >= WARNING_PERCENT -> ThresholdLevel.WARNING
            else -> ThresholdLevel.NORMAL
        }
    }

    /**
     * Resolves display text and bar fill according to global USED <-> REMAINING toggle,
     * while keeping threshold color strictly anchored to `usedPercent`.
     */
    fun resolveDisplay(
        usedPercent: Double,
        mode: QuotaDisplayMode,
        decimals: Int = 0
    ): DisplayPercentageResult {
        val clampedUsed = clampPercent(usedPercent)
        val clampedRemaining = clampPercent(100.0 - clampedUsed)
        val target = if (mode == QuotaDisplayMode.USED) clampedUsed else clampedRemaining
        val rounded = target.roundToInt()

        val numStr = if (decimals > 0) {
            val formatted = String.format(Locale.US, "%.${decimals}f", target)
            formatted.removeSuffix(".0")
        } else {
            rounded.toString()
        }

        val verb = if (mode == QuotaDisplayMode.USED) "사용" else "남음"

        return DisplayPercentageResult(
            numericPercent = target,
            roundedPercent = rounded,
            formattedPercent = "$numStr%",
            formattedWithVerb = "$numStr% $verb",
            barFillFraction = (target / 100.0).toFloat().coerceIn(0f, 1f),
            threshold = evaluate(clampedUsed)
        )
    }
}
