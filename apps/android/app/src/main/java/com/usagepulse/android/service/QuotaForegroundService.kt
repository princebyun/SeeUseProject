package com.usagepulse.android.service

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.usagepulse.android.core.ALL_ACCOUNTS_PAUSED_TEXT
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AccountStatusFormatter
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.DiagnosticLog
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.RefreshStatusFormatter
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.StaleContext
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.awaitNextPoll
import com.usagepulse.android.core.runIsolated
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.notification.NotificationChannels
import com.usagepulse.android.notification.PendingIntents
import com.usagepulse.android.sync.QuotaSyncCoordinator
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.time.Instant

class QuotaForegroundService : Service() {

    private val serviceExceptionHandler = CoroutineExceptionHandler { _, throwable ->
        DiagnosticLog.failure(TAG, "Service task", throwable)
    }
    private val serviceScope =
        CoroutineScope(SupervisorJob() + Dispatchers.Main + serviceExceptionHandler)
    private var pollingJob: Job? = null
    private var isForegroundStarted = false

    private val screenOnCount = MutableStateFlow(0)
    private val screenOnReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            screenOnCount.update { it + 1 }
        }
    }

    private lateinit var store: SecureAccountStore
    private lateinit var notificationManager: NotificationManager

    override fun onCreate() {
        super.onCreate()
        QuotaSyncCoordinator.init(this)
        store = SecureAccountStore.getInstance(this)
        notificationManager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

        NotificationChannels.ensureStatusHeaderChannel(this)
        notificationManager.cancel(LEGACY_NOTIFICATION_ID_DUAL_SLOT)
        isForegroundStarted = runIsolated(TAG, "startForeground") {
            startForegroundCompat(
                buildOngoingNotification(
                    accounts = store.accountsFlow.value,
                    snapshots = store.snapshotsFlow.value,
                    settings = store.settingsFlow.value
                )
            )
        } != null
        if (!isForegroundStarted) {
            // The OS may refuse a foreground start, e.g. when it restarts this sticky service in the
            // background. QuotaSyncWorker keeps syncing and opening the app starts the service again.
            stopSelf()
            return
        }

        // The system sends this event only to receivers registered while running.
        ContextCompat.registerReceiver(
            this,
            screenOnReceiver,
            IntentFilter(Intent.ACTION_SCREEN_ON),
            ContextCompat.RECEIVER_NOT_EXPORTED
        )

        // Observe state changes so status bar % icons update immediately on every poll or setting
        // toggle. The ticker and the screen turning on re-evaluate countdowns and outdated values
        // when nothing is fetched.
        serviceScope.launch {
            combine(
                store.accountsFlow,
                store.snapshotsFlow,
                store.settingsFlow,
                minuteTicker(),
                screenOnCount
            ) { accounts, snapshots, settings, _, _ ->
                Triple(accounts, snapshots, settings)
            }.collect { (accounts, snapshots, settings) ->
                if (!settings.statusBarEnabled) {
                    stopSelf()
                } else {
                    runIsolated(TAG, "Status bar notification") {
                        renderStatusBarNotifications(accounts, snapshots, settings)
                    }
                }
            }
        }

        startPeriodicPollLoop()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!isForegroundStarted) return START_NOT_STICKY
        when (intent?.action) {
            ACTION_REFRESH_NOW -> {
                serviceScope.launch {
                    QuotaSyncCoordinator.refreshAll(applicationContext, isManual = true)
                }
            }
            ACTION_STOP_SERVICE -> {
                stopSelf()
                return START_NOT_STICKY
            }
        }
        return START_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        if (isForegroundStarted) unregisterReceiver(screenOnReceiver)
        pollingJob?.cancel()
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun startPeriodicPollLoop() {
        pollingJob?.cancel()
        pollingJob = serviceScope.launch {
            while (isActive) {
                store.accountsFlow.first { accounts -> accounts.any { it.enabled } }
                runIsolated(TAG, "Polling cycle") {
                    QuotaSyncCoordinator.refreshAll(applicationContext, isManual = false)
                }
                awaitNextPoll(
                    intervalMs = store.settingsFlow.map { it.pollingIntervalMs },
                    wakeUps = screenOnCount,
                    lastPollMs = SystemClock.elapsedRealtime(),
                    clock = SystemClock::elapsedRealtime
                )
            }
        }
    }

    private fun renderStatusBarNotifications(
        accounts: List<ProviderAccount>,
        snapshots: Map<String, AccountQuotaSnapshot>,
        settings: AndroidAppSettings
    ) {
        val singleNotif = buildOngoingNotification(
            accounts = accounts,
            snapshots = snapshots,
            settings = settings
        )
        notificationManager.notify(NOTIFICATION_ID_PRIMARY, singleNotif)
    }

    private fun buildOngoingNotification(
        accounts: List<ProviderAccount>,
        snapshots: Map<String, AccountQuotaSnapshot>,
        settings: AndroidAppSettings
    ): Notification {
        val enabledAccounts = accounts.filter { it.enabled }
        val nowMs = System.currentTimeMillis()
        val peakUsed: Double? = computeEffectivePeakUsed(enabledAccounts, snapshots, nowMs)

        val smallIcon = StatusBarIconRenderer.createPercentageIcon(
            usedPercent = peakUsed,
            displayMode = settings.quotaDisplayMode
        )

        val lines = buildExpandedLines(enabledAccounts, snapshots, settings.quotaDisplayMode, nowMs)
        val summaryTitle =
            buildSummaryTitle(enabledAccounts, snapshots, settings.quotaDisplayMode, nowMs)
        // UI_DATA_SPEC.md §7.1: show when quota data was last refreshed (header time + body line).
        val lastFetchedMs = RefreshStatusFormatter.latestFetchedAtMs(enabledAccounts, snapshots)
        val lastRefreshedLine = lastFetchedMs?.let {
            RefreshStatusFormatter.formatLastRefreshed(Instant.ofEpochMilli(it).toString(), nowMs)
        }
        val summaryBody = if (lines.isNotEmpty()) {
            (lines + listOfNotNull(lastRefreshedLine)).joinToString("\n")
        } else if (accounts.isNotEmpty() && enabledAccounts.isEmpty()) {
            ALL_ACCOUNTS_PAUSED_TEXT
        } else {
            "Claude 계정을 연결하면 실시간 5h·7d 한도와 리셋 날짜·시각이 표시됩니다."
        }

        val openAppPendingIntent = PendingIntents.openApp(this, requestCode = 0)
        val refreshPendingIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, QuotaForegroundService::class.java).apply {
                action = ACTION_REFRESH_NOW
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val builder = NotificationCompat.Builder(this, CHANNEL_ID_STATUS_HEADER)
            .setSmallIcon(smallIcon)
            .setContentTitle(summaryTitle)
            .setContentText(lines.firstOrNull() ?: summaryBody)
            .setStyle(NotificationCompat.BigTextStyle().bigText(summaryBody))
            .setOngoing(true)
            .setSilent(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(lastFetchedMs != null)
        if (lastFetchedMs != null) {
            builder.setWhen(lastFetchedMs)
        }
        return builder
            .setGroup(GROUP_SLOT_PRIMARY)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setContentIntent(openAppPendingIntent)
            .addAction(
                android.R.drawable.ic_popup_sync,
                "새로고침",
                refreshPendingIntent
            )
            .build()
    }

    private fun minuteTicker() = flow {
        while (true) {
            emit(Unit)
            delay(RENDER_INTERVAL_MS)
        }
    }

    private fun buildExpandedLines(
        accounts: List<ProviderAccount>,
        snapshots: Map<String, AccountQuotaSnapshot>,
        mode: QuotaDisplayMode,
        nowMs: Long
    ): List<String> {
        val lines = mutableListOf<String>()
        for (acct in accounts) {
            val snap = snapshots[acct.accountId]
            if (snap == null || snap.windows.isEmpty()) {
                val notice = AccountStatusFormatter.formatShortNotice(acct, snap, nowMs)
                lines += "[${acct.providerWithAlias}] ${notice ?: "조회 대기 중"}"
                continue
            }
            for (win in snap.windows.take(2)) {
                lines += formatExpandedWindowLine(acct, snap, win, mode, nowMs)
            }
        }
        return lines
    }

    private fun startForegroundCompat(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceCompat.startForeground(
                this,
                NOTIFICATION_ID_PRIMARY,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
            )
        } else {
            startForeground(NOTIFICATION_ID_PRIMARY, notification)
        }
    }

    companion object {
        private const val TAG = "QuotaForegroundService"
        private const val RENDER_INTERVAL_MS = 60_000L
        const val CHANNEL_ID_STATUS_HEADER = NotificationChannels.STATUS_HEADER
        const val NOTIFICATION_ID_PRIMARY = 1001
        private const val LEGACY_NOTIFICATION_ID_DUAL_SLOT = 1002

        private const val GROUP_SLOT_PRIMARY = "usagepulse_slot_primary"

        const val ACTION_REFRESH_NOW = "com.usagepulse.android.action.REFRESH_NOW"
        const val ACTION_STOP_SERVICE = "com.usagepulse.android.action.STOP_SERVICE"

        /**
         * Peak used% across enabled accounts excluding obsolete stale past-reset windows (§3.4 / AD-3)
         * and accounts that need a new login, whose values can no longer change (§7.3).
         */
        fun computeEffectivePeakUsed(
            enabledAccounts: List<ProviderAccount>,
            snapshots: Map<String, AccountQuotaSnapshot>,
            nowMs: Long
        ): Double? = enabledAccounts
            .filter { it.authStatus != AuthStatus.AUTH_EXPIRED }
            .mapNotNull { acct ->
                StaleContext.effectivePeakUsedPercent(acct, snapshots[acct.accountId], nowMs)
            }
            .maxOrNull()

        fun buildSummaryTitle(
            enabledAccounts: List<ProviderAccount>,
            snapshots: Map<String, AccountQuotaSnapshot>,
            mode: QuotaDisplayMode,
            nowMs: Long
        ): String {
            val prefix = "Claude 실시간 한도"
            val notice = enabledAccounts.firstNotNullOfOrNull { acct ->
                AccountStatusFormatter.formatShortNotice(acct, snapshots[acct.accountId], nowMs)
                    ?.let { if (enabledAccounts.size > 1) "${acct.alias} $it" else it }
            }
            val peakUsed = computeEffectivePeakUsed(enabledAccounts, snapshots, nowMs)
                ?: return "$prefix — ${notice ?: "대기 중"}"
            val disp = ThresholdEvaluator.resolveDisplay(peakUsed, mode)
            val summary = "$prefix · ${disp.formattedWithVerb} (${disp.threshold.labelKo})"
            return if (notice != null) "$summary · $notice" else summary
        }

        /**
         * Formats one expanded notification line honoring §3.4 stale past-reset rules (AD-3).
         */
        fun formatExpandedWindowLine(
            account: ProviderAccount,
            snapshot: AccountQuotaSnapshot,
            win: QuotaWindow,
            mode: QuotaDisplayMode,
            nowMs: Long,
            zoneId: java.time.ZoneId = java.time.ZoneId.systemDefault()
        ): String {
            val pct = ThresholdEvaluator.resolveDisplay(win.usedPercent, mode)
            val staleCtx = StaleContext.of(account, snapshot)
            return if (staleCtx.isPastReset(win.resetsAt, nowMs)) {
                val staleLabel = ResetTimeFormatter.formatStalePastResetLabel(
                    ctx = staleCtx,
                    nowEpochMs = nowMs,
                    zoneId = zoneId
                )
                "${account.alias} ${win.shortLabel}: 마지막 ${pct.formattedPercent} · $staleLabel"
            } else {
                val resetStr = ResetTimeFormatter.formatResetFull(
                    resetIso = win.resetsAt,
                    windowKind = win.windowKind,
                    nowEpochMs = nowMs,
                    zoneId = zoneId
                )
                val notice = AccountStatusFormatter.formatShortNotice(account, snapshot, nowMs)
                if (notice != null) {
                    "${account.alias} ${win.shortLabel}: 마지막 ${pct.formattedPercent} · $notice · $resetStr"
                } else {
                    "${account.alias} ${win.shortLabel}: ${pct.formattedPercent} · $resetStr"
                }
            }
        }

        fun syncWithSettings(context: Context, settings: AndroidAppSettings) {
            val appCtx = context.applicationContext
            val intent = Intent(appCtx, QuotaForegroundService::class.java)
            // Android 12+ throws ForegroundServiceStartNotAllowedException for background starts.
            runIsolated(TAG, "Status bar service start/stop") {
                if (settings.statusBarEnabled) {
                    appCtx.startForegroundService(intent)
                } else {
                    appCtx.stopService(intent)
                }
            }
        }
    }
}
