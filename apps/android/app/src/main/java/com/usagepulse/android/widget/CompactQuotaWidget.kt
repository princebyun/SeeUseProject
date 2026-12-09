package com.usagepulse.android.widget

import android.content.Context
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.action.actionStartActivity
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.padding
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import com.usagepulse.android.MainActivity
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.data.SecureAccountStore

/**
 * 2x1 Compact Home Widget showing each account's key % and clickable compact reset time/countdown.
 */
class CompactQuotaWidget : GlanceAppWidget() {

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val store = SecureAccountStore.getInstance(context)
        val accounts = store.accountsFlow.value.filter { it.enabled }
        val snapshots = store.snapshotsFlow.value
        val settings = store.settingsFlow.value
        val nowMs = System.currentTimeMillis()

        provideContent {
            Column(
                modifier = GlanceModifier
                    .fillMaxSize()
                    .background(ColorProvider(Color(0xF20F172A)))
                    .cornerRadius(16.dp)
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.Vertical.CenterVertically
            ) {
                Row(
                    modifier = GlanceModifier.fillMaxWidth(),
                    verticalAlignment = Alignment.Vertical.CenterVertically
                ) {
                    Text(
                        text = "UsagePulse",
                        style = TextStyle(
                            color = ColorProvider(Color(0xFFF8FAFC)),
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold
                        ),
                        modifier = GlanceModifier.clickable(actionStartActivity<MainActivity>())
                    )
                    Spacer(modifier = GlanceModifier.defaultWeight())
                    Text(
                        text = "↻",
                        style = TextStyle(
                            color = ColorProvider(Color(0xFF94A3B8)),
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Bold
                        ),
                        modifier = GlanceModifier
                            .padding(horizontal = 4.dp)
                            .clickable(actionRunCallback<RefreshWidgetsAction>())
                    )
                }

                if (accounts.isEmpty()) {
                    Text(
                        text = "탭하여 계정 연결",
                        style = TextStyle(
                            color = ColorProvider(Color(0xFF94A3B8)),
                            fontSize = 11.sp
                        ),
                        modifier = GlanceModifier.clickable(actionStartActivity<MainActivity>())
                    )
                } else {
                    accounts.take(2).forEach { acct ->
                        val snap = snapshots[acct.accountId]
                        val win = snap?.windows?.firstOrNull()
                        val isAccountStale =
                            snap?.isStale == true || acct.authStatus != AuthStatus.ACTIVE
                        Row(
                            modifier = GlanceModifier
                                .fillMaxWidth()
                                .padding(top = 2.dp),
                            verticalAlignment = Alignment.Vertical.CenterVertically
                        ) {
                            Text(
                                text = acct.alias,
                                style = TextStyle(
                                    color = ColorProvider(Color(0xFFCBD5E1)),
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.Medium
                                )
                            )
                            Spacer(modifier = GlanceModifier.defaultWeight())
                            if (win != null) {
                                val pct = ThresholdEvaluator.resolveDisplay(
                                    win.usedPercent,
                                    settings.quotaDisplayMode
                                )
                                val isStalePast = isAccountStale &&
                                    ResetTimeFormatter.isResetPast(win.resetsAt, nowMs)
                                val resetCompact = if (isStalePast) {
                                    "리셋 지남"
                                } else {
                                    ResetTimeFormatter.formatResetCompact(
                                        resetIso = win.resetsAt,
                                        windowKind = win.windowKind,
                                        mode = settings.compactResetMode,
                                        nowEpochMs = nowMs
                                    )
                                }
                                Text(
                                    text = "${win.shortLabel} ${pct.formattedPercent}",
                                    style = TextStyle(
                                        color = if (isStalePast) {
                                            ColorProvider(Color(0xFF94A3B8))
                                        } else {
                                            UsagePulseWidgetUpdater.thresholdColorProvider(pct.threshold)
                                        },
                                        fontSize = 11.sp,
                                        fontWeight = if (isStalePast) FontWeight.Normal else FontWeight.Bold
                                    ),
                                    modifier = GlanceModifier.padding(end = 6.dp)
                                )
                                Text(
                                    text = resetCompact,
                                    style = TextStyle(
                                        color = ColorProvider(
                                            if (isStalePast) Color(0xFFFCD34D) else Color(0xFF94A3B8)
                                        ),
                                        fontSize = 10.sp
                                    ),
                                    modifier = GlanceModifier.clickable(
                                        actionRunCallback<ToggleCompactResetModeAction>()
                                    )
                                )
                            } else {
                                Text(
                                    text = "--%",
                                    style = TextStyle(
                                        color = ColorProvider(Color(0xFF64748B)),
                                        fontSize = 11.sp
                                    )
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

class CompactQuotaWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = CompactQuotaWidget()
}
