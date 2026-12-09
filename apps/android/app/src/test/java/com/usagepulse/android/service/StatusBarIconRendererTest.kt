package com.usagepulse.android.service

import com.usagepulse.android.core.QuotaDisplayMode
import org.junit.Assert.assertEquals
import org.junit.Test

class StatusBarIconRendererTest {

    @Test
    fun formatsStatusBarNumberAccordingToUsedOrRemainingMode() {
        assertEquals("--", StatusBarIconRenderer.computeDisplayNumberText(null, QuotaDisplayMode.USED))
        assertEquals("--", StatusBarIconRenderer.computeDisplayNumberText(Double.NaN, QuotaDisplayMode.USED))
        assertEquals("--", StatusBarIconRenderer.computeDisplayNumberText(Double.POSITIVE_INFINITY, QuotaDisplayMode.REMAINING))
        assertEquals("74", StatusBarIconRenderer.computeDisplayNumberText(73.6, QuotaDisplayMode.USED))
        assertEquals("26", StatusBarIconRenderer.computeDisplayNumberText(73.6, QuotaDisplayMode.REMAINING))
        assertEquals("100", StatusBarIconRenderer.computeDisplayNumberText(100.0, QuotaDisplayMode.USED))
    }
}
