package com.usagepulse.android.notification

import android.content.Intent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ReloginIntentTest {
    private val tapFlags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP

    @Test
    fun onlyATappedReloginNotificationNamesAnAccount() {
        assertEquals("c-1", PendingIntents.resolveReloginAccountId("c-1", tapFlags))
        assertNull(PendingIntents.resolveReloginAccountId(null, tapFlags))
        assertNull(PendingIntents.resolveReloginAccountId(" ", tapFlags))
    }

    @Test
    fun reopeningFromRecentAppsDoesNotRepeatTheRequest() {
        val replayFlags = tapFlags or Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY
        assertNull(PendingIntents.resolveReloginAccountId("c-1", replayFlags))
    }
}
