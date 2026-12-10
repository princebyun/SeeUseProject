package com.usagepulse.android.notification

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.ThresholdLevel
import com.usagepulse.android.data.SecureAccountStore
import kotlin.math.roundToInt

data class PendingThresholdAlert(
    val dedupKey: String,
    val alsoSuppressKey: String?,
    val thresholdPercent: Int,
    val title: String,
    val body: String
)

object QuotaAlertEvaluator {

    /**
     * Pure threshold alert evaluator (70% Warning & 85% Critical) deduplicated per `(accountId, windowId, resetsAt)`.
     */
    fun evaluateAccountAlerts(
        account: ProviderAccount,
        snapshot: AccountQuotaSnapshot,
        nowEpochMs: Long,
        hasAlertFired: (String) -> Boolean
    ): List<PendingThresholdAlert> {
        val alerts = mutableListOf<PendingThresholdAlert>()
        for (win in snapshot.windows) {
            val level = ThresholdEvaluator.evaluate(win.usedPercent)
            val alertPercent = level.alertPercent ?: continue
            val cycleKey = win.resetsAt ?: "static"
            val dedupKey = "${account.accountId}:${win.windowId}:$cycleKey:$alertPercent"
            if (hasAlertFired(dedupKey)) continue

            val alsoSuppressKey = if (level == ThresholdLevel.CRITICAL) {
                "${account.accountId}:${win.windowId}:$cycleKey:${ThresholdEvaluator.WARNING_ALERT_PERCENT}"
            } else {
                null
            }
            val roundedUsed = win.usedPercent.roundToInt()
            val resetText = ResetTimeFormatter.formatResetFull(
                resetIso = win.resetsAt,
                windowKind = win.windowKind,
                nowEpochMs = nowEpochMs
            )

            alerts += PendingThresholdAlert(
                dedupKey = dedupKey,
                alsoSuppressKey = alsoSuppressKey,
                thresholdPercent = alertPercent,
                title = "[${level.labelKo} ${alertPercent}% 도달] ${account.aliasWithProvider} · ${win.shortLabel}",
                body = "${win.label} ${roundedUsed}% 사용 중 · 리셋: $resetText"
            )
        }
        return alerts
    }
}

object QuotaAlertManager {

    const val CHANNEL_ID_ALERTS = NotificationChannels.ALERTS

    fun processUpdatedSnapshots(
        context: Context,
        snapshots: Map<String, AccountQuotaSnapshot>
    ) {
        val store = SecureAccountStore.getInstance(context)
        val settings = store.settingsFlow.value
        val accounts = store.accountsFlow.value.filter { it.enabled }
        val nowMs = System.currentTimeMillis()

        NotificationChannels.ensureAlertChannel(context)

        for (acct in accounts) {
            val snap = snapshots[acct.accountId] ?: continue

            if (settings.thresholdAlertsEnabled) {
                val alerts = QuotaAlertEvaluator.evaluateAccountAlerts(
                    account = acct,
                    snapshot = snap,
                    nowEpochMs = nowMs,
                    hasAlertFired = store::hasAlertFired
                )
                for (alert in alerts) {
                    if (!store.markAlertFiredIfNew(alert.dedupKey)) continue
                    alert.alsoSuppressKey?.let { store.markAlertFired(it) }
                    postPushNotification(
                        context = context,
                        notificationId = alert.dedupKey.hashCode(),
                        title = alert.title,
                        body = alert.body
                    )
                }
            }

            if (settings.resetCompletedAlertsEnabled) {
                scheduleResetCompletionAlarms(context, acct, snap, nowMs)
            }
        }
    }

    private fun scheduleResetCompletionAlarms(
        context: Context,
        account: ProviderAccount,
        snapshot: AccountQuotaSnapshot,
        nowMs: Long
    ) {
        val alarmManager = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        for (win in snapshot.windows) {
            if (win.usedPercent <= 0.0) continue
            val resetInstant = ResetTimeFormatter.parseIsoInstant(win.resetsAt) ?: continue
            val triggerAtMs = resetInstant.toEpochMilli()
            if (triggerAtMs <= nowMs + 5_000L) continue

            val resetDedupKey = buildResetDedupKey(account.accountId, win.windowId, win.resetsAt)
            val intent = Intent(context, QuotaResetReceiver::class.java).apply {
                action = QuotaResetReceiver.ACTION_QUOTA_RESET_COMPLETED
                putExtra(QuotaResetReceiver.EXTRA_DEDUP_KEY, resetDedupKey)
                putExtra(QuotaResetReceiver.EXTRA_ACCOUNT_ID, account.accountId)
                putExtra(QuotaResetReceiver.EXTRA_ACCOUNT_ALIAS, account.alias)
                putExtra(QuotaResetReceiver.EXTRA_PROVIDER_TITLE, account.provider.displayTitle)
                putExtra(QuotaResetReceiver.EXTRA_WINDOW_LABEL, win.label)
            }
            val pendingIntent = PendingIntent.getBroadcast(
                context,
                resetDedupKey.hashCode(),
                intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            alarmManager.setAndAllowWhileIdle(
                AlarmManager.RTC_WAKEUP,
                triggerAtMs,
                pendingIntent
            )
        }
    }

    /**
     * Cancels any scheduled reset-completion alarms associated with [snapshot] when an account is
     * deleted or disabled (AD-11).
     */
    fun cancelResetAlarmsForAccount(
        context: Context,
        accountId: String,
        snapshot: AccountQuotaSnapshot?
    ) {
        val windows = snapshot?.windows ?: return
        val alarmManager = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        for (win in windows) {
            val resetsAt = win.resetsAt ?: continue
            val resetDedupKey = buildResetDedupKey(accountId, win.windowId, resetsAt)
            val intent = Intent(context, QuotaResetReceiver::class.java).apply {
                action = QuotaResetReceiver.ACTION_QUOTA_RESET_COMPLETED
            }
            val existing = PendingIntent.getBroadcast(
                context,
                resetDedupKey.hashCode(),
                intent,
                PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE
            )
            if (existing != null) {
                alarmManager.cancel(existing)
                existing.cancel()
            }
        }
    }

    fun buildResetDedupKey(accountId: String, windowId: String, resetsAt: String?): String =
        "reset_done:$accountId:$windowId:$resetsAt"

    fun postPushNotification(
        context: Context,
        notificationId: Int,
        title: String,
        body: String
    ) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) return
        }

        NotificationChannels.ensureAlertChannel(context)
        val openPendingIntent = PendingIntents.openApp(context, requestCode = notificationId)

        val notification = NotificationCompat.Builder(context, CHANNEL_ID_ALERTS)
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(openPendingIntent)
            .build()

        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.notify(notificationId, notification)
    }
}
