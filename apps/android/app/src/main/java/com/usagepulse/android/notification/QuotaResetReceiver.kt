package com.usagepulse.android.notification

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.data.SecureAccountStore

class QuotaResetReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent?) {
        if (intent?.action != ACTION_QUOTA_RESET_COMPLETED) return

        val store = SecureAccountStore.getInstance(context)
        val dedupKey = intent.getStringExtra(EXTRA_DEDUP_KEY) ?: return
        val accountId = resolveAccountId(
            explicitAccountId = intent.getStringExtra(EXTRA_ACCOUNT_ID),
            dedupKey = dedupKey
        )
        if (!shouldDeliverResetAlert(
                accountId = accountId,
                accounts = store.accountsFlow.value,
                settings = store.settingsFlow.value
            )
        ) {
            return
        }

        if (!store.markAlertFiredIfNew(dedupKey)) return

        val alias = intent.getStringExtra(EXTRA_ACCOUNT_ALIAS) ?: "계정"
        val provider = intent.getStringExtra(EXTRA_PROVIDER_TITLE) ?: "AI"
        val windowLabel = intent.getStringExtra(EXTRA_WINDOW_LABEL) ?: "사용 한도"

        QuotaAlertManager.postPushNotification(
            context = context,
            notificationId = dedupKey.hashCode(),
            title = "[한도 리셋 완료] $alias ($provider)",
            body = "$windowLabel 주기가 초기화되었습니다. 지금 다시 사용할 수 있습니다."
        )

        // Immediately trigger a fresh poll bypassing the interval gate so status bar & Glance
        // widgets reflect the reset quota right away (XC-2).
        QuotaSyncWorker.enqueueImmediateSync(context, targetAccountId = accountId)
    }

    companion object {
        const val ACTION_QUOTA_RESET_COMPLETED =
            "com.usagepulse.android.action.QUOTA_RESET_COMPLETED"
        const val EXTRA_DEDUP_KEY = "extra_dedup_key"
        const val EXTRA_ACCOUNT_ID = "extra_account_id"
        const val EXTRA_ACCOUNT_ALIAS = "extra_account_alias"
        const val EXTRA_PROVIDER_TITLE = "extra_provider_title"
        const val EXTRA_WINDOW_LABEL = "extra_window_label"

        /**
         * Resolves the owning account id from [explicitAccountId], falling back to the legacy
         * `reset_done:<accountId>:<windowId>:<resetsAt>` dedup key format (AD-11).
         */
        fun resolveAccountId(explicitAccountId: String?, dedupKey: String): String? {
            if (!explicitAccountId.isNullOrBlank()) return explicitAccountId
            val parts = dedupKey.split(':', limit = 4)
            return if (parts.size >= 4 && parts[0] == "reset_done" && parts[1].isNotBlank()) {
                parts[1]
            } else {
                null
            }
        }

        /**
         * Returns `true` only when reset alerts are enabled AND the owning account still exists
         * and is enabled (prevents stale alarms from firing for deleted/disabled accounts, AD-11).
         */
        fun shouldDeliverResetAlert(
            accountId: String?,
            accounts: List<ProviderAccount>,
            settings: AndroidAppSettings
        ): Boolean {
            if (!settings.resetCompletedAlertsEnabled) return false
            if (accountId.isNullOrBlank()) return false
            val account = accounts.find { it.accountId == accountId } ?: return false
            return account.enabled
        }
    }
}
