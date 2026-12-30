package com.usagepulse.android.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.data.SecureAccountStore

/**
 * Restores the status bar service after a device boot or an app update (AD-8). Both broadcasts
 * are exempt from the background start restrictions for `specialUse` foreground services.
 */
class ServiceRestoreReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent?) {
        val settings = SecureAccountStore.getInstance(context).settingsFlow.value
        if (!shouldRestore(intent?.action, settings)) return
        QuotaForegroundService.syncWithSettings(context, settings)
    }

    companion object {
        fun shouldRestore(action: String?, settings: AndroidAppSettings): Boolean =
            settings.statusBarEnabled &&
                (action == Intent.ACTION_BOOT_COMPLETED || action == Intent.ACTION_MY_PACKAGE_REPLACED)
    }
}
