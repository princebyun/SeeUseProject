package com.usagepulse.android.notification

import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.core.app.NotificationManagerCompat

/** Whether Android currently lets the app show quota alerts. */
enum class NotificationAccess(val messageKo: String?) {
    ALLOWED(null),
    APP_BLOCKED("알림이 꺼져 있어 한도 알림과 상태바 %가 표시되지 않습니다."),
    ALERTS_BLOCKED("'한도 임계치 및 리셋 완료 알림'이 꺼져 있어 한도 도달과 리셋 알림이 오지 않습니다.");

    companion object {
        /** [alertImportance] is `null` when the alert channel does not exist yet. */
        fun resolve(appNotificationsEnabled: Boolean, alertImportance: Int?): NotificationAccess =
            when {
                !appNotificationsEnabled -> APP_BLOCKED
                alertImportance == NotificationManager.IMPORTANCE_NONE -> ALERTS_BLOCKED
                else -> ALLOWED
            }

        /** `areNotificationsEnabled` also covers the Android 13+ runtime permission. */
        fun current(context: Context): NotificationAccess {
            val manager = NotificationManagerCompat.from(context)
            return resolve(
                appNotificationsEnabled = manager.areNotificationsEnabled(),
                alertImportance = manager.getNotificationChannel(NotificationChannels.ALERTS)?.importance
            )
        }

        /** System settings screen that turns notifications back on for [access]. */
        fun settingsIntent(context: Context, access: NotificationAccess): Intent {
            val intent = if (access == ALERTS_BLOCKED) {
                Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_CHANNEL_ID, NotificationChannels.ALERTS)
            } else {
                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
            }
            return intent.putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
        }
    }
}
