package com.usagepulse.android.widget

import android.content.Context
import androidx.compose.ui.graphics.Color
import androidx.glance.GlanceId
import androidx.glance.action.ActionParameters
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.updateAll
import androidx.glance.unit.ColorProvider
import com.usagepulse.android.core.CompactResetMode
import com.usagepulse.android.core.ThresholdLevel
import com.usagepulse.android.data.QuotaRepository
import com.usagepulse.android.data.SecureAccountStore

object UsagePulseWidgetUpdater {
    suspend fun updateAllWidgets(context: Context) {
        val appCtx = context.applicationContext
        CompactQuotaWidget().updateAll(appCtx)
        DetailedQuotaWidget().updateAll(appCtx)
    }

    fun thresholdColorProvider(level: ThresholdLevel): ColorProvider = when (level) {
        ThresholdLevel.NORMAL -> ColorProvider(Color(0xFF10B981))
        ThresholdLevel.WARNING -> ColorProvider(Color(0xFFF59E0B))
        ThresholdLevel.CRITICAL -> ColorProvider(Color(0xFFEF4444))
    }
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
