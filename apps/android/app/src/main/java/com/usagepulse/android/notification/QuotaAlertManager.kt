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
import com.usagepulse.android.core.AuthMethod
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.ThresholdLevel
import com.usagepulse.android.core.WindowKind
import com.usagepulse.android.data.SecureAccountStore
import kotlin.math.roundToInt

data class PendingThresholdAlert(
    val dedupKey: String,
    val alsoSuppressKey: String?,
    val thresholdPercent: Int,
    val title: String,
    val body: String
)

data class PendingAuthExpiryAlert(
    val accountId: String,
    val dedupKey: String,
    val title: String,
    val body: String
)

object QuotaAlertEvaluator {

    fun buildAuthExpiredDedupKey(accountId: String): String = "auth_expired:$accountId"

    /**
     * One-shot auth-expiry alert evaluator (`UI_DATA_SPEC.md` §8.5, T19.3).
     * Emits only for enabled `WEB_SESSION` accounts in `AUTH_EXPIRED` state; clears and re-arms
     * automatically once the account recovers to `ACTIVE`.
     */
    fun evaluateAuthExpiryAlert(
        account: ProviderAccount,
        hasAlertFired: (String) -> Boolean,
        clearAlertFired: (String) -> Unit
    ): PendingAuthExpiryAlert? {
        if (!account.enabled || account.authMethod != AuthMethod.WEB_SESSION) return null
        val dedupKey = buildAuthExpiredDedupKey(account.accountId)
        return when (account.authStatus) {
            AuthStatus.ACTIVE -> {
                clearAlertFired(dedupKey)
                null
            }
            AuthStatus.AUTH_EXPIRED -> {
                if (hasAlertFired(dedupKey)) return null
                PendingAuthExpiryAlert(
                    accountId = account.accountId,
                    dedupKey = dedupKey,
                    title = "[인증 만료] ${account.aliasWithProvider}",
                    body = "세션이 만료되어 자동 갱신이 중지되었습니다. 탭하여 다시 로그인해 주세요."
                )
            }
            AuthStatus.RATE_LIMITED, AuthStatus.ERROR -> null
        }
    }

    /**
     * Returns `true` when the account-wide weekly quota (`seven_day` / `antigravity_gemini_weekly`
     * or any untagged `WEEKLY_7D` window) has reached `100%`. Model-specific weekly sub-caps
     * (e.g. `seven_day_opus`) do not block the full `5h` session and therefore return `false`.
     */
    fun isWeeklyCapExhausted(snapshot: AccountQuotaSnapshot): Boolean =
        snapshot.windows.any { w ->
            w.windowKind == WindowKind.WEEKLY_7D &&
                (w.modelTag == null || w.windowId == "seven_day" || w.windowId == "antigravity_gemini_weekly") &&
                w.usedPercent >= 100.0
        }

    /**
     * Suppresses `5h` alerts while the account-wide `7d` cap is exhausted (`>= 100%`) because the
     * user remains blocked by `7d` until the weekly reset (`UI_DATA_SPEC.md` §8, T19.1).
     */
    fun isWindowSuppressedByWeeklyCap(
        window: QuotaWindow,
        snapshot: AccountQuotaSnapshot
    ): Boolean = window.windowKind == WindowKind.ROLLING_5H && isWeeklyCapExhausted(snapshot)

    /**
     * Schedules a reset-completion alarm only when the snapshot is fresh, the window reached
     * Caution (`>= 70%`), and it is not a `5h` window suppressed by an exhausted `7d` cap
     * (`UI_DATA_SPEC.md` §8, T19.1).
     */
    fun shouldScheduleResetAlarm(
        window: QuotaWindow,
        snapshot: AccountQuotaSnapshot
    ): Boolean {
        if (snapshot.isStale) return false
        if (ThresholdEvaluator.evaluate(window.usedPercent) == ThresholdLevel.NORMAL) return false
        if (isWindowSuppressedByWeeklyCap(window, snapshot)) return false
        return true
    }

    /**
     * Pure threshold alert evaluator (70% Warning & 85% Critical) deduplicated per `(accountId, windowId, resetsAt)`.
     */
    fun evaluateAccountAlerts(
        account: ProviderAccount,
        snapshot: AccountQuotaSnapshot,
        nowEpochMs: Long,
        hasAlertFired: (String) -> Boolean
    ): List<PendingThresholdAlert> {
        if (snapshot.isStale) return emptyList()
        val alerts = mutableListOf<PendingThresholdAlert>()
        for (win in snapshot.windows) {
            if (isWindowSuppressedByWeeklyCap(win, snapshot)) continue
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
            val authExpiryAlert = QuotaAlertEvaluator.evaluateAuthExpiryAlert(
                account = acct,
                hasAlertFired = store::hasAlertFired,
                clearAlertFired = store::clearAlertFired
            )
            if (authExpiryAlert != null && store.markAlertFiredIfNew(authExpiryAlert.dedupKey)) {
                postAuthExpiredNotification(context, authExpiryAlert)
            }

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
            if (QuotaAlertEvaluator.isWindowSuppressedByWeeklyCap(win, snapshot)) {
                win.resetsAt?.let { cancelResetAlarm(context, alarmManager, account.accountId, win.windowId, it) }
                continue
            }
            if (!QuotaAlertEvaluator.shouldScheduleResetAlarm(win, snapshot)) continue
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
                putExtra(QuotaResetReceiver.EXTRA_WINDOW_KIND, win.windowKind.name)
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
            cancelResetAlarm(context, alarmManager, accountId, win.windowId, resetsAt)
        }
    }

    private fun cancelResetAlarm(
        context: Context,
        alarmManager: AlarmManager,
        accountId: String,
        windowId: String,
        resetsAt: String
    ) {
        val resetDedupKey = buildResetDedupKey(accountId, windowId, resetsAt)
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

    fun buildResetDedupKey(accountId: String, windowId: String, resetsAt: String?): String =
        "reset_done:$accountId:$windowId:$resetsAt"

    fun postAuthExpiredNotification(
        context: Context,
        alert: PendingAuthExpiryAlert
    ) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) return
        }

        NotificationChannels.ensureAlertChannel(context)
        val notificationId = alert.dedupKey.hashCode()
        val reloginPendingIntent = PendingIntents.openAppForRelogin(
            context = context,
            accountId = alert.accountId,
            requestCode = notificationId
        )

        val notification = NotificationCompat.Builder(context, CHANNEL_ID_ALERTS)
            .setSmallIcon(android.R.drawable.ic_dialog_alert)
            .setContentTitle(alert.title)
            .setContentText(alert.body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(alert.body))
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(reloginPendingIntent)
            .addAction(0, "다시 로그인", reloginPendingIntent)
            .build()

        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.notify(notificationId, notification)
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
