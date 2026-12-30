package com.usagepulse.android.widget

import android.content.Context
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
import com.usagepulse.android.MainActivity
import com.usagepulse.android.core.AccountStatusFormatter
import com.usagepulse.android.data.SecureAccountStore

/**
 * 2x1 Compact Home Widget showing the most critical limit of up to two accounts and its clickable
 * compact reset time/countdown.
 */
class CompactQuotaWidget : GlanceAppWidget() {

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val store = SecureAccountStore.getInstance(context)

        provideContent {
            val state = WidgetState.collectFromStore(store)
            val shownAccounts = state.mostCriticalAccounts(MAX_ACCOUNTS)
            Column(
                modifier = GlanceModifier
                    .fillMaxSize()
                    .background(WidgetPalette.CompactBg)
                    .cornerRadius(16.dp)
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.Vertical.CenterVertically
            ) {
                WidgetHeader(
                    context = context,
                    titleSize = 12.sp,
                    refreshLabel = "↻",
                    refreshColor = WidgetPalette.Muted,
                    refreshSize = 14.sp,
                    hiddenAccounts = state.accounts.size - shownAccounts.size
                )

                if (state.accounts.isEmpty()) {
                    Text(
                        text = state.emptyText("탭하여 계정 연결"),
                        style = TextStyle(
                            color = WidgetPalette.Muted,
                            fontSize = 11.sp
                        ),
                        modifier = GlanceModifier.clickable(actionStartActivity<MainActivity>())
                    )
                } else {
                    shownAccounts.forEach { acct ->
                        val row = buildWidgetWindowRows(
                            account = acct,
                            snapshot = state.snapshots[acct.accountId],
                            settings = state.settings,
                            nowMs = state.nowMs,
                            maxRows = 1
                        ).firstOrNull()

                        Row(
                            modifier = GlanceModifier
                                .fillMaxWidth()
                                .padding(top = 2.dp),
                            verticalAlignment = Alignment.Vertical.CenterVertically
                        ) {
                            Text(
                                text = acct.alias,
                                style = TextStyle(
                                    color = WidgetPalette.Body,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.Medium
                                )
                            )
                            Spacer(modifier = GlanceModifier.defaultWeight())
                            if (row != null) {
                                Text(
                                    text = "${row.shortLabel} ${row.formattedPercent}",
                                    style = TextStyle(
                                        color = if (row.isOutdated) {
                                            WidgetPalette.Muted
                                        } else {
                                            UsagePulseWidgetUpdater.thresholdColorProvider(row.threshold)
                                        },
                                        fontSize = 11.sp,
                                        fontWeight = if (row.isOutdated) FontWeight.Normal else FontWeight.Bold
                                    ),
                                    modifier = GlanceModifier.padding(end = 6.dp)
                                )
                                Text(
                                    text = row.compactStatusLabel,
                                    style = TextStyle(
                                        color = if (row.isOutdated) {
                                            WidgetPalette.WarningAmber
                                        } else {
                                            WidgetPalette.Muted
                                        },
                                        fontSize = 10.sp
                                    ),
                                    modifier = GlanceModifier.clickable(
                                        actionRunCallback<ToggleCompactResetModeAction>()
                                    )
                                )
                            } else {
                                val notice = AccountStatusFormatter.formatShortNotice(
                                    account = acct,
                                    snapshot = state.snapshots[acct.accountId],
                                    nowEpochMs = state.nowMs
                                )
                                Text(
                                    text = notice ?: "--%",
                                    style = TextStyle(
                                        color = if (notice != null) {
                                            WidgetPalette.WarningAmber
                                        } else {
                                            WidgetPalette.Subtle
                                        },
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

    private companion object {
        const val MAX_ACCOUNTS = 2
    }
}

class CompactQuotaWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = CompactQuotaWidget()
}
