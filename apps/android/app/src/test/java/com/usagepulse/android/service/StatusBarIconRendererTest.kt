package com.usagepulse.android.service

import com.usagepulse.android.core.QuotaDisplayMode
import org.junit.Assert.assertEquals
import org.junit.Test

class StatusBarIconRendererTest {

    @Test
    fun formatsStatusBarNumberAccordingToUsedOrRemainingMode() {
        assertEquals("--", StatusBarIconRenderer.computeDisplayNumberText(null, QuotaDisplayMode.USED))
        assertEquals("74", StatusBarIconRenderer.computeDisplayNumberText(73.6, QuotaDisplayMode.USED))
        assertEquals("26", StatusBarIconRenderer.computeDisplayNumberText(73.6, QuotaDisplayMode.REMAINING))
        assertEquals("100", StatusBarIconRenderer.computeDisplayNumberText(100.0, QuotaDisplayMode.USED))
    }
}
