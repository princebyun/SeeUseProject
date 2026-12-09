package com.usagepulse.android.ui.dashboard

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.usagepulse.android.core.PaceCalculator
import com.usagepulse.android.core.PaceVerdict
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.StaleContext
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.WindowKind
import com.usagepulse.android.ui.toComposeColor
import java.util.Locale
import kotlin.math.roundToInt

@Composable
fun QuotaGaugeRow(
    window: QuotaWindow,
    displayMode: QuotaDisplayMode,
    nowEpochMs: Long,
    modifier: Modifier = Modifier,
    /** User setting (UI_DATA_SPEC.md §4.3); `false` hides tick, verdict badge & elapsed %. */
    showPaceMarker: Boolean = true,
    staleContext: StaleContext? = null
) {
    val pct = ThresholdEvaluator.resolveDisplay(window.usedPercent, displayMode, decimals = 1)
    val isStalePastReset = staleContext?.isStale == true &&
        ResetTimeFormatter.isResetPast(window.resetsAt, nowEpochMs)
    val pace = PaceCalculator.calculate(
        windowKind = window.windowKind,
        cycleDurationSeconds = window.cycleDurationSeconds,
        usedPercent = window.usedPercent,
        resetsAtIso = window.resetsAt,
        nowEpochMs = nowEpochMs,
        displayMode = displayMode
    )
    val renderPace = !isStalePastReset && showPaceMarker && pace.showPaceMarker
    val barColor = if (isStalePastReset) Color(0xFF475569) else pct.threshold.toComposeColor()
    val trackColor = Color(0xFF1E293B)

    val extraBadge = if (
        window.windowKind == WindowKind.MONTHLY_EXTRA &&
        window.extraCreditsUsedUsd != null &&
        window.extraCreditsLimitUsd != null
    ) {
        String.format(
            Locale.US,
            "$%.2f / $%.2f",
            window.extraCreditsUsedUsd,
            window.extraCreditsLimitUsd
        )
    } else {
        null
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(5.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(
                    text = window.label,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = if (isStalePastReset) {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    } else {
                        MaterialTheme.colorScheme.onSurface
                    }
                )

                if (renderPace) {
                    val paceBg = when (pace.verdict) {
                        PaceVerdict.OVER_PACE -> Color(0x33F59E0B)
                        PaceVerdict.UNDER_PACE -> Color(0x3310B981)
                        PaceVerdict.ON_PACE -> Color(0xFF1E293B)
                    }
                    val paceFg = when (pace.verdict) {
                        PaceVerdict.OVER_PACE -> Color(0xFFFCD34D)
                        PaceVerdict.UNDER_PACE -> Color(0xFF6EE7B7)
                        PaceVerdict.ON_PACE -> Color(0xFF94A3B8)
                    }
                    Text(
                        text = pace.verdict.labelKo,
                        style = MaterialTheme.typography.labelSmall,
                        color = paceFg,
                        modifier = Modifier
                            .background(paceBg, RoundedCornerShape(4.dp))
                            .padding(horizontal = 6.dp, vertical = 2.dp)
                    )
                }

                if (extraBadge != null) {
                    Text(
                        text = "($extraBadge)",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }

            Text(
                text = if (isStalePastReset) {
                    "마지막 값 ${pct.formattedWithVerb}"
                } else {
                    pct.formattedWithVerb
                },
                style = if (isStalePastReset) {
                    MaterialTheme.typography.labelMedium
                } else {
                    MaterialTheme.typography.bodyMedium
                },
                fontWeight = if (isStalePastReset) FontWeight.Normal else FontWeight.Bold,
                color = if (isStalePastReset) {
                    MaterialTheme.colorScheme.onSurfaceVariant
                } else {
                    barColor
                }
            )
        }

        // Progress Bar + Usage.day Pace Marker Tick
        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(10.dp)
        ) {
            val barH = 8.dp.toPx()
            val yTop = (size.height - barH) / 2f
            val radius = CornerRadius(barH / 2f, barH / 2f)

            drawRoundRect(
                color = trackColor,
                topLeft = Offset(0f, yTop),
                size = Size(size.width, barH),
                cornerRadius = radius
            )

            val fillWidth = (size.width * pct.barFillFraction).coerceIn(0f, size.width)
            if (fillWidth > 0f) {
                drawRoundRect(
                    color = barColor,
                    topLeft = Offset(0f, yTop),
                    size = Size(fillWidth, barH),
                    cornerRadius = radius
                )
            }

            if (renderPace) {
                val markerX =
                    (size.width * (pace.markerPositionPercent.toFloat() / 100f)).coerceIn(0f, size.width)
                val tickColor = if (pace.verdict == PaceVerdict.OVER_PACE) {
                    Color(0xFFFDE68A)
                } else {
                    Color.White
                }
                drawLine(
                    color = tickColor,
                    start = Offset(markerX, 0f),
                    end = Offset(markerX, size.height),
                    strokeWidth = 2.5.dp.toPx()
                )
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            val resetText = if (isStalePastReset) {
                ResetTimeFormatter.formatStalePastResetLabel(
                    ctx = requireNotNull(staleContext),
                    nowEpochMs = nowEpochMs
                )
            } else {
                ResetTimeFormatter.formatResetFull(
                    resetIso = window.resetsAt,
                    windowKind = window.windowKind,
                    nowEpochMs = nowEpochMs
                )
            }
            Text(
                text = resetText,
                style = MaterialTheme.typography.labelMedium,
                color = if (isStalePastReset) {
                    Color(0xFFFCD34D)
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                }
            )

            if (renderPace) {
                Text(
                    text = "경과 ${pace.elapsedPercent.roundToInt()}%",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        }
    }
}
