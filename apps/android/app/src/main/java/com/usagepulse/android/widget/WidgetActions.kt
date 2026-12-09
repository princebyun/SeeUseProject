package com.usagepulse.android.widget

import android.content.Context
import androidx.glance.GlanceId
import androidx.glance.action.ActionParameters
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.updateAll
import androidx.glance.unit.ColorProvider
import com.usagepulse.android.core.ThresholdLevel
import com.usagepulse.android.sync.QuotaSyncCoordinator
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
        QuotaSyncCoordinator.refreshAll(context, isManual = true)
    }
}

class ToggleCompactResetModeAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters
    ) {
        QuotaSyncCoordinator.applySettings(context) { current ->
            current.copy(compactResetMode = current.compactResetMode.toggled())
        }
    }
}
