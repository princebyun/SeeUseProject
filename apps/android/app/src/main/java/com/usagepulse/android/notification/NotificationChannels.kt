package com.usagepulse.android.notification

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import com.usagepulse.android.MainActivity
import com.usagepulse.android.core.ThresholdEvaluator

object NotificationChannels {
    /** Existing channel IDs — NEVER rename (renaming resets user OS channel preferences). */
    const val STATUS_HEADER = "usagepulse_status_header_silent"
    const val ALERTS = "usagepulse_quota_alerts"

    fun ensureAll(context: Context) {
        ensureStatusHeaderChannel(context)
        ensureAlertChannel(context)
    }

    fun ensureStatusHeaderChannel(context: Context) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            STATUS_HEADER,
            "상단 상태 표시줄 실시간 % 헤더",
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = "상단 상태 표시줄에 실시간 AI 사용량 % 아이콘을 무음으로 상시 표시합니다."
            setSound(null, null)
            enableVibration(false)
            setShowBadge(false)
        }
        nm.createNotificationChannel(channel)
    }

    fun ensureAlertChannel(context: Context) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            ALERTS,
            "한도 임계치(${ThresholdEvaluator.WARNING_ALERT_PERCENT}%·${ThresholdEvaluator.CRITICAL_ALERT_PERCENT}%) 및 리셋 완료 알림",
            NotificationManager.IMPORTANCE_HIGH
        ).apply {
            description =
                "사용량 ${ThresholdEvaluator.WARNING_ALERT_PERCENT}% 주의, ${ThresholdEvaluator.CRITICAL_ALERT_PERCENT}% 경고 도달 및 한도 리셋 완료 시각에 푸시 알림을 보냅니다."
        }
        nm.createNotificationChannel(channel)
    }
}

object PendingIntents {
    const val EXTRA_RELOGIN_ACCOUNT_ID = "extra_relogin_account_id"

    fun openApp(context: Context, requestCode: Int = 0): PendingIntent =
        PendingIntent.getActivity(
            context,
            requestCode,
            Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

    /**
     * Removes and returns the account id of a tapped re-login notification. Returns `null` for other
     * intents and when the task is reopened from the recent apps list, which replays the old intent.
     */
    fun takeReloginAccountId(intent: Intent): String? {
        val accountId = intent.getStringExtra(EXTRA_RELOGIN_ACCOUNT_ID)
        intent.removeExtra(EXTRA_RELOGIN_ACCOUNT_ID)
        return resolveReloginAccountId(accountId, intent.flags)
    }

    internal fun resolveReloginAccountId(extra: String?, intentFlags: Int): String? {
        val isReplay = intentFlags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        return extra?.takeIf { it.isNotBlank() && !isReplay }
    }

    fun openAppForRelogin(
        context: Context,
        accountId: String,
        requestCode: Int
    ): PendingIntent =
        PendingIntent.getActivity(
            context,
            requestCode,
            Intent(context, MainActivity::class.java).apply {
                action = "com.usagepulse.android.action.RELOGIN.$accountId"
                putExtra(EXTRA_RELOGIN_ACCOUNT_ID, accountId)
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
}
