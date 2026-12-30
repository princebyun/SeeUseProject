package com.usagepulse.android.sync

import android.content.Context
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.runIsolated
import com.usagepulse.android.data.QuotaRepository
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.notification.NotificationChannels
import com.usagepulse.android.notification.QuotaAlertManager
import com.usagepulse.android.notification.QuotaSyncWorker
import com.usagepulse.android.service.QuotaForegroundService
import com.usagepulse.android.widget.UsagePulseWidgetUpdater
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Single coordinator for Android refresh, alert evaluation, foreground service sync,
 * and Jetpack Glance widget updates (A1).
 *
 * Ensures cold starts from widgets or WorkManager still run threshold alerts and reset alarms,
 * and every refresh/settings mutation updates Glance widgets exactly once.
 */
object QuotaSyncCoordinator {

    private const val TAG = "QuotaSyncCoordinator"

    private val initialized = AtomicBoolean(false)

    fun init(context: Context) {
        val appCtx = context.applicationContext
        if (!initialized.compareAndSet(false, true)) return

        NotificationChannels.ensureAll(appCtx)
        val repository = QuotaRepository.getInstance(appCtx)
        repository.onPostRefreshHook = { snapshots ->
            QuotaAlertManager.processUpdatedSnapshots(appCtx, snapshots)
        }
        // Before the first poll, which replaces the values of the finished cycles.
        runIsolated(TAG, "Reset alarms") { QuotaAlertManager.restoreResetAlarms(appCtx) }
        QuotaSyncWorker.schedulePeriodicSync(appCtx)
    }

    /** The launcher or Glance may reject an update; the refreshed data is already saved. */
    private suspend fun updateWidgets(appCtx: Context) {
        runIsolated(TAG, "Widget update") { UsagePulseWidgetUpdater.updateAllWidgets(appCtx) }
    }

    suspend fun refreshAll(
        context: Context,
        isManual: Boolean,
        bypassIntervalGate: Boolean = false
    ): List<AccountQuotaSnapshot> {
        val appCtx = context.applicationContext
        init(appCtx)
        val repository = QuotaRepository.getInstance(appCtx)
        // Pausing or deleting the last account already updated the widgets.
        if (!isManual && repository.store.accountsFlow.value.none { it.enabled }) return emptyList()
        val updated = repository.refreshAll(
            isManual = isManual,
            bypassIntervalGate = bypassIntervalGate
        )
        updateWidgets(appCtx)
        return updated
    }

    suspend fun refreshAccount(
        context: Context,
        accountId: String,
        isManual: Boolean = true
    ): AccountQuotaSnapshot? {
        val appCtx = context.applicationContext
        init(appCtx)
        val snap = QuotaRepository.getInstance(appCtx).refreshAccountById(accountId, isManual = isManual)
        updateWidgets(appCtx)
        return snap
    }

    suspend fun applySettings(
        context: Context,
        transform: (AndroidAppSettings) -> AndroidAppSettings
    ): AndroidAppSettings {
        val appCtx = context.applicationContext
        init(appCtx)
        val store = SecureAccountStore.getInstance(appCtx)
        val normalized = store.updateSettings(transform(store.settingsFlow.value))
        QuotaForegroundService.syncWithSettings(appCtx, normalized)
        updateWidgets(appCtx)
        return normalized
    }

    suspend fun notifyDataChanged(context: Context) {
        val appCtx = context.applicationContext
        init(appCtx)
        updateWidgets(appCtx)
    }
}
