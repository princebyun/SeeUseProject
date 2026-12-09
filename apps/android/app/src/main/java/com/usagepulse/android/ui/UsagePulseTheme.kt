package com.usagepulse.android.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import com.usagepulse.android.core.PaceVerdict
import com.usagepulse.android.core.ThresholdLevel

object UsagePulseColors {
    val Track = Color(0xFF1E293B)
    val BorderSubtle = Color(0xFF1E293B)
    val MutedText = Color(0xFF94A3B8)
    val StaleBar = Color(0xFF475569)
    val WarningAmber = Color(0xFFFCD34D)
    val ErrorIcon = Color(0xFFF87171)
    val ErrorText = Color(0xFFFCA5A5)
    val SuccessBannerBg = Color(0xFF064E3B)
    val SuccessBannerFg = Color(0xFFA7F3D0)
    val ClaudeBadgeBg = Color(0x33F97316)
    val ClaudeBadgeFg = Color(0xFFFDBA74)
    val PaceOverBg = Color(0x33F59E0B)
    val PaceOverFg = Color(0xFFFCD34D)
    val PaceUnderBg = Color(0x3310B981)
    val PaceUnderFg = Color(0xFF6EE7B7)
    val PaceTickOver = Color(0xFFFDE68A)
}

data class PaceVerdictColors(
    val badgeBg: Color,
    val badgeFg: Color,
    val tickColor: Color
)

fun PaceVerdict.toColors(): PaceVerdictColors = when (this) {
    PaceVerdict.OVER_PACE -> PaceVerdictColors(
        badgeBg = UsagePulseColors.PaceOverBg,
        badgeFg = UsagePulseColors.PaceOverFg,
        tickColor = UsagePulseColors.PaceTickOver
    )
    PaceVerdict.UNDER_PACE -> PaceVerdictColors(
        badgeBg = UsagePulseColors.PaceUnderBg,
        badgeFg = UsagePulseColors.PaceUnderFg,
        tickColor = Color.White
    )
    PaceVerdict.ON_PACE -> PaceVerdictColors(
        badgeBg = UsagePulseColors.Track,
        badgeFg = UsagePulseColors.MutedText,
        tickColor = Color.White
    )
}

private val UsagePulseDarkColors = darkColorScheme(
    primary = Color(0xFF10B981),
    onPrimary = Color(0xFF022C22),
    secondary = Color(0xFF38BDF8),
    background = Color(0xFF020617),
    surface = Color(0xFF0F172A),
    surfaceVariant = UsagePulseColors.Track,
    onBackground = Color(0xFFF8FAFC),
    onSurface = Color(0xFFF1F5F9),
    onSurfaceVariant = UsagePulseColors.MutedText
)

fun ThresholdLevel.toComposeColor(): Color = Color(argbHex)

@Composable
fun UsagePulseTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = UsagePulseDarkColors,
        content = content
    )
}
