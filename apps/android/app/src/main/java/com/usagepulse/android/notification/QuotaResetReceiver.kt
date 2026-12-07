package com.usagepulse.android.notification

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.usagepulse.android.data.SecureAccountStore

class QuotaResetReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent?) {
        if (intent?.action != ACTION_QUOTA_RESET_COMPLETED) return

        val store = SecureAccountStore.getInstance(context)
        if (!store.settingsFlow.value.resetCompletedAlertsEnabled) return

        val dedupKey = intent.getStringExtra(EXTRA_DEDUP_KEY) ?: return
        if (store.hasAlertFired(dedupKey)) return
        store.markAlertFired(dedupKey)

        val alias = intent.getStringExtra(EXTRA_ACCOUNT_ALIAS) ?: "계정"
        val provider = intent.getStringExtra(EXTRA_PROVIDER_TITLE) ?: "AI"
        val windowLabel = intent.getStringExtra(EXTRA_WINDOW_LABEL) ?: "사용 한도"

        QuotaAlertManager.postPushNotification(
            context = context,
            notificationId = dedupKey.hashCode(),
            title = "[한도 리셋 완료] $alias ($provider)",
            body = "$windowLabel 주기가 초기화되었습니다. 지금 다시 사용할 수 있습니다."
        )

        // Immediately trigger a fresh poll so status bar & Glance widgets reflect the reset quota!
        QuotaSyncWorker.enqueueImmediateSync(context)
    }

    companion object {
        const val ACTION_QUOTA_RESET_COMPLETED =
            "com.usagepulse.android.action.QUOTA_RESET_COMPLETED"
        const val EXTRA_DEDUP_KEY = "extra_dedup_key"
        const val EXTRA_ACCOUNT_ALIAS = "extra_account_alias"
        const val EXTRA_PROVIDER_TITLE = "extra_provider_title"
        const val EXTRA_WINDOW_LABEL = "extra_window_label"
    }
}
