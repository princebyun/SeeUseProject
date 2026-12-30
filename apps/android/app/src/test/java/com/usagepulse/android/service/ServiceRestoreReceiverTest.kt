package com.usagepulse.android.service

import android.content.Intent
import com.usagepulse.android.core.AndroidAppSettings
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ServiceRestoreReceiverTest {

    @Test
    fun restoresOnBootAndAppUpdateOnlyWhenStatusBarIsEnabled() {
        val enabled = AndroidAppSettings(statusBarEnabled = true)
        val disabled = AndroidAppSettings(statusBarEnabled = false)

        for (action in listOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)) {
            assertTrue(ServiceRestoreReceiver.shouldRestore(action, enabled))
            assertFalse(ServiceRestoreReceiver.shouldRestore(action, disabled))
        }
        assertFalse(ServiceRestoreReceiver.shouldRestore(Intent.ACTION_TIME_CHANGED, enabled))
        assertFalse(ServiceRestoreReceiver.shouldRestore(null, enabled))
    }
}
