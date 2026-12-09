package com.usagepulse.android.notification

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.usagepulse.android.MainActivity
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.ThresholdLevel
import com.usagepulse.android.data.QuotaRepository
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.widget.UsagePulseWidgetUpdater
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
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
                title = "[${level.labelKo} ${alertPercent}% 도달] ${account.alias} (${account.provider.displayTitle}) · ${win.shortLabel}",
                body = "${win.label} ${roundedUsed}% 사용 중 · 리셋: $resetText"
            )
        }
        return alerts
    }
}

object QuotaAlertManager {

    const val CHANNEL_ID_ALERTS = "usagepulse_quota_alerts"
    private val hookScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    fun installRepositoryPostRefreshHook(context: Context) {
        val appCtx = context.applicationContext
        val repository = QuotaRepository.getInstance(appCtx)
        if (repository.onPostRefreshHook == null) {
            repository.onPostRefreshHook = { snapshots ->
                processUpdatedSnapshots(appCtx, snapshots)
                hookScope.launch {
                    UsagePulseWidgetUpdater.updateAllWidgets(appCtx)
                }
            }
        }
    }

    fun processUpdatedSnapshots(
        context: Context,
        snapshots: Map<String, AccountQuotaSnapshot>
    ) {
        val store = SecureAccountStore.getInstance(context)
        val settings = store.settingsFlow.value
        val accounts = store.accountsFlow.value.filter { it.enabled }
        val nowMs = System.currentTimeMillis()

        ensureAlertChannel(context)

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
                    store.markAlertFired(alert.dedupKey)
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

            val resetDedupKey = "reset_done:${account.accountId}:${win.windowId}:${win.resetsAt}"
            val intent = Intent(context, QuotaResetReceiver::class.java).apply {
                action = QuotaResetReceiver.ACTION_QUOTA_RESET_COMPLETED
                putExtra(QuotaResetReceiver.EXTRA_DEDUP_KEY, resetDedupKey)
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

        ensureAlertChannel(context)
        val openPendingIntent = PendingIntent.getActivity(
            context,
            notificationId,
            Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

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

    private fun ensureAlertChannel(context: Context) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            CHANNEL_ID_ALERTS,
            "한도 임계치(${ThresholdEvaluator.WARNING_ALERT_PERCENT}%·${ThresholdEvaluator.CRITICAL_ALERT_PERCENT}%) 및 리셋 완료 알림",
            NotificationManager.IMPORTANCE_HIGH
        ).apply {
            description = "사용량 ${ThresholdEvaluator.WARNING_ALERT_PERCENT}% 주의, ${ThresholdEvaluator.CRITICAL_ALERT_PERCENT}% 경고 도달 및 한도 리셋 완료 시각에 푸시 알림을 보냅니다."
        }
        nm.createNotificationChannel(channel)
    }
}
