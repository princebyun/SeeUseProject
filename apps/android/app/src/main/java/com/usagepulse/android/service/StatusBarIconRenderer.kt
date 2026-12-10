package com.usagepulse.android.service

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import androidx.core.graphics.drawable.IconCompat
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.ThresholdEvaluator

object StatusBarIconRenderer {

    private const val BITMAP_SIZE = 72

    fun computeDisplayNumberText(
        usedPercent: Double?,
        displayMode: QuotaDisplayMode
    ): String {
        if (usedPercent == null || !usedPercent.isFinite()) return "--"
        return ThresholdEvaluator.resolveDisplay(usedPercent, displayMode).roundedPercent.toString()
    }

    /**
     * Renders a crisp monochrome-alpha status bar icon via `IconCompat.createWithBitmap`
     * so Android's status bar header displays the live `%` number right next to system icons.
     */
    fun createPercentageIcon(
        usedPercent: Double?,
        displayMode: QuotaDisplayMode
    ): IconCompat {
        val bitmap = Bitmap.createBitmap(BITMAP_SIZE, BITMAP_SIZE, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(Color.TRANSPARENT)

        val resolved = if (usedPercent != null && usedPercent.isFinite()) {
            ThresholdEvaluator.resolveDisplay(usedPercent, displayMode)
        } else {
            null
        }
        val numberText = computeDisplayNumberText(usedPercent, displayMode)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.WHITE
            textAlign = Paint.Align.CENTER
            typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
            textSize = if (numberText.length >= 3) 34f else 44f
        }
        canvas.drawText(numberText, BITMAP_SIZE / 2f, 48f, paint)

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

        if (resolved != null) {
            val fillRight = barLeft + (barRight - barLeft) * resolved.barFillFraction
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
