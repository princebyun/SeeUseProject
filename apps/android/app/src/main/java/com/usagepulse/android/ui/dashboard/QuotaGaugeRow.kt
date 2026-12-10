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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.usagepulse.android.core.PaceCalculator
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.StaleContext
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.WindowKind
import com.usagepulse.android.ui.UsagePulseColors
import com.usagepulse.android.ui.toColors
import com.usagepulse.android.ui.toComposeColor
import java.util.Locale
import kotlin.math.roundToInt

@Composable
internal fun Pill(
    text: String,
    backgroundColor: Color,
    textColor: Color,
    cornerRadius: Dp = 4.dp,
    horizontalPadding: Dp = 6.dp,
    verticalPadding: Dp = 2.dp,
    fontWeight: FontWeight? = null
) {
    Text(
        text = text,
        style = MaterialTheme.typography.labelSmall,
        fontWeight = fontWeight,
        color = textColor,
        modifier = Modifier
            .background(backgroundColor, RoundedCornerShape(cornerRadius))
            .padding(horizontal = horizontalPadding, vertical = verticalPadding)
    )
}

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
    val isStalePastReset = staleContext?.isPastReset(window.resetsAt, nowEpochMs) == true
    val pace = PaceCalculator.calculate(
        windowKind = window.windowKind,
        cycleDurationSeconds = window.cycleDurationSeconds,
        usedPercent = window.usedPercent,
        resetsAtIso = window.resetsAt,
        nowEpochMs = nowEpochMs,
        displayMode = displayMode
    )
    val renderPace = !isStalePastReset && showPaceMarker && pace.showPaceMarker
    val forecast = if (renderPace) {
        PaceCalculator.calculateExhaustionForecast(
            windowKind = window.windowKind,
            cycleDurationSeconds = window.cycleDurationSeconds,
            usedPercent = window.usedPercent,
            resetsAtIso = window.resetsAt,
            nowEpochMs = nowEpochMs
        )
    } else {
        null
    }
    val barColor = if (isStalePastReset) UsagePulseColors.StaleBar else pct.threshold.toComposeColor()
    val paceColors = pace.verdict.toColors()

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
                    Pill(
                        text = pace.verdict.labelKo,
                        backgroundColor = paceColors.badgeBg,
                        textColor = paceColors.badgeFg,
                        cornerRadius = 4.dp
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
                color = UsagePulseColors.Track,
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
                drawLine(
                    color = paceColors.tickColor,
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
                    UsagePulseColors.WarningAmber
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

        if (forecast != null) {
            Text(
                text = forecast.labelKo,
                style = MaterialTheme.typography.labelSmall,
                color = UsagePulseColors.WarningAmber
            )
        }
    }
}
