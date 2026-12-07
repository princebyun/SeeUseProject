package com.usagepulse.android.service

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import androidx.core.graphics.drawable.IconCompat
import com.usagepulse.android.core.QuotaDisplayMode
import kotlin.math.roundToInt

object StatusBarIconRenderer {

    private const val BITMAP_SIZE = 72

    fun computeDisplayNumberText(
        usedPercent: Double?,
        displayMode: QuotaDisplayMode
    ): String {
        if (usedPercent == null || !usedPercent.isFinite()) return "--"
        val clampedUsed = usedPercent.coerceIn(0.0, 100.0)
        val value = if (displayMode == QuotaDisplayMode.USED) {
            clampedUsed.roundToInt()
        } else {
            (100.0 - clampedUsed).coerceIn(0.0, 100.0).roundToInt()
        }
        return value.toString()
    }

    /**
     * Renders a crisp monochrome-alpha status bar icon via `IconCompat.createWithBitmap`
     * so Android's status bar header displays the live `%` number (plus optional `C` / `G` badge in Dual Mode)
     * right next to system Wi-Fi / Battery icons.
     */
    fun createPercentageIcon(
        usedPercent: Double?,
        displayMode: QuotaDisplayMode,
        providerBadge: String? = null
    ): IconCompat {
        val bitmap = Bitmap.createBitmap(BITMAP_SIZE, BITMAP_SIZE, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(Color.TRANSPARENT)

        val numberText = computeDisplayNumberText(usedPercent, displayMode)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.WHITE
            textAlign = Paint.Align.CENTER
            typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
        }

        if (!providerBadge.isNullOrBlank()) {
            // Dual-icon mode: draw compact provider tag ("C" or "G") at top + bold % number below
            paint.textSize = 20f
            canvas.drawText(providerBadge, BITMAP_SIZE / 2f, 20f, paint)

            paint.textSize = if (numberText.length >= 3) 28f else 36f
            canvas.drawText(numberText, BITMAP_SIZE / 2f, 54f, paint)
        } else {
            // Single-icon mode: large centered % number
            paint.textSize = if (numberText.length >= 3) 34f else 44f
            canvas.drawText(numberText, BITMAP_SIZE / 2f, 48f, paint)
        }

        // Subtle bottom progress bar inside the status bar glyph
        val trackPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.argb(95, 255, 255, 255)
            style = Paint.Style.FILL
        }
        val barTop = 60f
        val barBottom = 67f
        val barLeft = 6f
        val barRight = BITMAP_SIZE - 6f
        canvas.drawRoundRect(RectF(barLeft, barTop, barRight, barBottom), 4f, 4f, trackPaint)

        if (usedPercent != null && usedPercent.isFinite()) {
            val fillFraction = if (displayMode == QuotaDisplayMode.USED) {
                (usedPercent / 100.0).toFloat()
            } else {
                ((100.0 - usedPercent) / 100.0).toFloat()
            }.coerceIn(0f, 1f)

            val fillRight = barLeft + (barRight - barLeft) * fillFraction
            if (fillRight > barLeft) {
                val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    color = Color.WHITE
                    style = Paint.Style.FILL
                }
                canvas.drawRoundRect(RectF(barLeft, barTop, fillRight, barBottom), 4f, 4f, fillPaint)
            }
        }

        return IconCompat.createWithBitmap(bitmap)
    }
}
