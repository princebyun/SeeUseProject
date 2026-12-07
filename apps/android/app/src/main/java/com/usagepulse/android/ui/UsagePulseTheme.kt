package com.usagepulse.android.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import com.usagepulse.android.core.ThresholdLevel

private val UsagePulseDarkColors = darkColorScheme(
    primary = Color(0xFF10B981),
    onPrimary = Color(0xFF022C22),
    secondary = Color(0xFF38BDF8),
    background = Color(0xFF020617),
    surface = Color(0xFF0F172A),
    surfaceVariant = Color(0xFF1E293B),
    onBackground = Color(0xFFF8FAFC),
    onSurface = Color(0xFFF1F5F9),
    onSurfaceVariant = Color(0xFF94A3B8)
)

fun ThresholdLevel.toComposeColor(): Color = when (this) {
    ThresholdLevel.NORMAL -> Color(0xFF10B981)
    ThresholdLevel.WARNING -> Color(0xFFF59E0B)
    ThresholdLevel.CRITICAL -> Color(0xFFEF4444)
}

@Composable
fun UsagePulseTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = UsagePulseDarkColors,
        content = content
    )
}
