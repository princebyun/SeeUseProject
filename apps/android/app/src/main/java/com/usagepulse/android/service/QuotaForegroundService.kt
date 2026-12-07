package com.usagepulse.android.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import com.usagepulse.android.MainActivity
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.StatusBarHeaderMode
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.data.QuotaRepository
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.notification.QuotaAlertManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

class QuotaForegroundService : Service() {

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var pollingJob: Job? = null

    private lateinit var store: SecureAccountStore
    private lateinit var repository: QuotaRepository
    private lateinit var notificationManager: NotificationManager

    override fun onCreate() {
        super.onCreate()
        store = SecureAccountStore.getInstance(this)
        repository = QuotaRepository.getInstance(this)
        QuotaAlertManager.installRepositoryPostRefreshHook(this)
        notificationManager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

        ensureSilentChannel()
        startForegroundCompat(
            buildOngoingNotification(
                accounts = store.accountsFlow.value,
                snapshots = store.snapshotsFlow.value,
                settings = store.settingsFlow.value,
                providerFilter = if (store.settingsFlow.value.statusBarMode == StatusBarHeaderMode.DUAL_CLAUDE_GEMINI) {
                    ProviderType.CLAUDE
                } else {
                    null
                },
                groupKey = GROUP_SLOT_PRIMARY
            )
        )

        // Observe state changes so status bar % icons update immediately on every poll or setting toggle
        serviceScope.launch {
            combine(
                store.accountsFlow,
                store.snapshotsFlow,
                store.settingsFlow
            ) { accounts, snapshots, settings ->
                Triple(accounts, snapshots, settings)
            }.collect { (accounts, snapshots, settings) ->
                if (!settings.statusBarEnabled) {
                    notificationManager.cancel(NOTIFICATION_ID_DUAL_GEMINI)
                    stopSelf()
                } else {
                    renderStatusBarNotifications(accounts, snapshots, settings)
                }
            }
        }

        startPeriodicPollLoop()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_REFRESH_NOW -> {
                serviceScope.launch {
                    repository.refreshAll(isManual = true)
                }
            }
            ACTION_STOP_SERVICE -> {
                notificationManager.cancel(NOTIFICATION_ID_DUAL_GEMINI)
                stopSelf()
                return START_NOT_STICKY
            }
        }
        return START_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        pollingJob?.cancel()
        notificationManager.cancel(NOTIFICATION_ID_DUAL_GEMINI)
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun startPeriodicPollLoop() {
        pollingJob?.cancel()
        pollingJob = serviceScope.launch {
            while (isActive) {
                repository.refreshAll(isManual = false)
                val intervalSec = store.settingsFlow.value.pollingIntervalSeconds.coerceAtLeast(60L)
                delay(intervalSec * 1000L)
            }
        }
    }

    private fun renderStatusBarNotifications(
        accounts: List<ProviderAccount>,
        snapshots: Map<String, AccountQuotaSnapshot>,
        settings: AndroidAppSettings
    ) {
        if (settings.statusBarMode == StatusBarHeaderMode.SINGLE_PEAK) {
            notificationManager.cancel(NOTIFICATION_ID_DUAL_GEMINI)
            val singleNotif = buildOngoingNotification(
                accounts = accounts,
                snapshots = snapshots,
                settings = settings,
                providerFilter = null,
                groupKey = GROUP_SLOT_PRIMARY
            )
            notificationManager.notify(NOTIFICATION_ID_PRIMARY, singleNotif)
        } else {
            // DUAL MODE: Two independent groupKeys keep Claude and Gemini % icons side-by-side in status bar!
            val claudeNotif = buildOngoingNotification(
                accounts = accounts,
                snapshots = snapshots,
                settings = settings,
                providerFilter = ProviderType.CLAUDE,
                groupKey = GROUP_SLOT_CLAUDE
            )
            val geminiNotif = buildOngoingNotification(
                accounts = accounts,
                snapshots = snapshots,
                settings = settings,
                providerFilter = ProviderType.GEMINI,
                groupKey = GROUP_SLOT_GEMINI
            )
            notificationManager.notify(NOTIFICATION_ID_PRIMARY, claudeNotif)
            notificationManager.notify(NOTIFICATION_ID_DUAL_GEMINI, geminiNotif)
        }
    }

    private fun buildOngoingNotification(
        accounts: List<ProviderAccount>,
        snapshots: Map<String, AccountQuotaSnapshot>,
        settings: AndroidAppSettings,
        providerFilter: ProviderType?,
        groupKey: String
    ): Notification {
        val enabledAccounts = accounts.filter {
            it.enabled && (providerFilter == null || it.provider == providerFilter)
        }

        val peakUsed: Double? = enabledAccounts
            .mapNotNull { snapshots[it.accountId] }
            .filter { it.windows.isNotEmpty() }
            .maxOfOrNull { it.peakUsedPercent }

        val badgeTag = when (providerFilter) {
            ProviderType.CLAUDE -> "C"
            ProviderType.GEMINI -> "G"
            null -> null
        }

        val smallIcon = StatusBarIconRenderer.createPercentageIcon(
            usedPercent = peakUsed,
            displayMode = settings.quotaDisplayMode,
            providerBadge = badgeTag
        )

        val nowMs = System.currentTimeMillis()
        val lines = buildExpandedLines(enabledAccounts, snapshots, settings.quotaDisplayMode, nowMs)
        val summaryTitle = buildSummaryTitle(providerFilter, peakUsed, settings.quotaDisplayMode)
        val summaryBody = if (lines.isNotEmpty()) {
            lines.joinToString("\n")
        } else {
            "계정을 연결하면 실시간 5h·7d 한도와 리셋 날짜·시각이 표시됩니다."
        }

        val openAppPendingIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val refreshPendingIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, QuotaForegroundService::class.java).apply {
                action = ACTION_REFRESH_NOW
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        return NotificationCompat.Builder(this, CHANNEL_ID_STATUS_HEADER)
            .setSmallIcon(smallIcon)
            .setContentTitle(summaryTitle)
            .setContentText(lines.firstOrNull() ?: summaryBody)
            .setStyle(NotificationCompat.BigTextStyle().bigText(summaryBody))
            .setOngoing(true)
            .setSilent(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setGroup(groupKey)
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

    private fun buildSummaryTitle(
        providerFilter: ProviderType?,
        peakUsed: Double?,
        mode: QuotaDisplayMode
    ): String {
        val prefix = when (providerFilter) {
            ProviderType.CLAUDE -> "Claude 실시간 한도"
            ProviderType.GEMINI -> "Gemini 실시간 한도"
            null -> "UsagePulse 실시간 한도"
        }
        if (peakUsed == null) return "$prefix — 대기 중"
        val disp = ThresholdEvaluator.resolveDisplay(peakUsed, mode)
        return "$prefix · ${disp.formattedWithVerb} (${disp.threshold.labelKo})"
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
                lines += "[${acct.provider.displayTitle} · ${acct.alias}] 조회 대기 중"
                continue
            }
            for (win in snap.windows.take(2)) {
                val pct = ThresholdEvaluator.resolveDisplay(win.usedPercent, mode)
                val resetStr = ResetTimeFormatter.formatResetFull(
                    resetIso = win.resetsAt,
                    windowKind = win.windowKind,
                    nowEpochMs = nowMs
                )
                lines += "${acct.alias} ${win.shortLabel}: ${pct.formattedPercent} · $resetStr"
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

    private fun ensureSilentChannel() {
        val channel = NotificationChannel(
            CHANNEL_ID_STATUS_HEADER,
            "상단 상태 표시줄 실시간 % 헤더",
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = "상단 상태 표시줄에 실시간 AI 사용량 % 아이콘을 무음으로 상시 표시합니다."
            setSound(null, null)
            enableVibration(false)
            setShowBadge(false)
        }
        notificationManager.createNotificationChannel(channel)
    }

    companion object {
        const val CHANNEL_ID_STATUS_HEADER = "usagepulse_status_header_silent"
        const val NOTIFICATION_ID_PRIMARY = 1001
        const val NOTIFICATION_ID_DUAL_GEMINI = 1002

        private const val GROUP_SLOT_PRIMARY = "usagepulse_slot_primary"
        private const val GROUP_SLOT_CLAUDE = "usagepulse_slot_claude"
        private const val GROUP_SLOT_GEMINI = "usagepulse_slot_gemini"

        const val ACTION_REFRESH_NOW = "com.usagepulse.android.action.REFRESH_NOW"
        const val ACTION_STOP_SERVICE = "com.usagepulse.android.action.STOP_SERVICE"

        fun syncWithSettings(context: Context, settings: AndroidAppSettings) {
            val appCtx = context.applicationContext
            val intent = Intent(appCtx, QuotaForegroundService::class.java)
            if (settings.statusBarEnabled) {
                appCtx.startForegroundService(intent)
            } else {
                appCtx.stopService(intent)
            }
        }
    }
}
