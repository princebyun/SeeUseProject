package com.usagepulse.android.widget

import android.content.Context
import androidx.glance.GlanceId
import androidx.glance.action.ActionParameters
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.updateAll
import androidx.glance.unit.ColorProvider
import com.usagepulse.android.core.CompactResetMode
import com.usagepulse.android.core.ThresholdLevel
import com.usagepulse.android.data.QuotaRepository
import com.usagepulse.android.data.SecureAccountStore
import com.usagepulse.android.ui.toComposeColor

object UsagePulseWidgetUpdater {
    suspend fun updateAllWidgets(context: Context) {
        val appCtx = context.applicationContext
        CompactQuotaWidget().updateAll(appCtx)
        DetailedQuotaWidget().updateAll(appCtx)
    }

    fun thresholdColorProvider(level: ThresholdLevel): ColorProvider =
        ColorProvider(level.toComposeColor())
}

class RefreshWidgetsAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters
    ) {
        QuotaRepository.getInstance(context).refreshAll(isManual = true)
        UsagePulseWidgetUpdater.updateAllWidgets(context)
    }
}

class ToggleCompactResetModeAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters
    ) {
        val store = SecureAccountStore.getInstance(context)
        val current = store.settingsFlow.value
        val nextMode = if (current.compactResetMode == CompactResetMode.DATETIME) {
            CompactResetMode.COUNTDOWN
        } else {
            CompactResetMode.DATETIME
        }
        store.updateSettings(current.copy(compactResetMode = nextMode))
        UsagePulseWidgetUpdater.updateAllWidgets(context)
    }
}
