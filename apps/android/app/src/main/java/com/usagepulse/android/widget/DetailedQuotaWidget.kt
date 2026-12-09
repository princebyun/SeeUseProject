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
import androidx.glance.appwidget.LinearProgressIndicator
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn
import androidx.glance.appwidget.lazy.items
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import com.usagepulse.android.MainActivity
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.CompactResetMode
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.data.SecureAccountStore

/**
 * 4x2 Detailed Multi-Account Home Widget showing 5h / 7d / tier gauge bars,
 * exact MM/DD(요일) HH:mm <-> countdown toggle, and manual Refresh button.
 */
class DetailedQuotaWidget : GlanceAppWidget() {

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
                    .background(ColorProvider(Color(0xF50F172A)))
                    .cornerRadius(20.dp)
                    .padding(14.dp)
            ) {
                // Header
                Row(
                    modifier = GlanceModifier
                        .fillMaxWidth()
                        .padding(bottom = 8.dp),
                    verticalAlignment = Alignment.Vertical.CenterVertically
                ) {
                    Text(
                        text = "UsagePulse",
                        style = TextStyle(
                            color = ColorProvider(Color(0xFFF8FAFC)),
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Bold
                        ),
                        modifier = GlanceModifier.clickable(actionStartActivity<MainActivity>())
                    )
                    Spacer(modifier = GlanceModifier.defaultWeight())
                    Text(
                        text = if (settings.compactResetMode == CompactResetMode.DATETIME) {
                            "날짜·시각"
                        } else {
                            "남은시간"
                        },
                        style = TextStyle(
                            color = ColorProvider(Color(0xFF94A3B8)),
                            fontSize = 11.sp
                        ),
                        modifier = GlanceModifier
                            .padding(end = 10.dp)
                            .clickable(actionRunCallback<ToggleCompactResetModeAction>())
                    )
                    Text(
                        text = "새로고침 ↻",
                        style = TextStyle(
                            color = ColorProvider(Color(0xFF34D399)),
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Bold
                        ),
                        modifier = GlanceModifier.clickable(actionRunCallback<RefreshWidgetsAction>())
                    )
                }

                if (accounts.isEmpty()) {
                    Column(
                        modifier = GlanceModifier
                            .fillMaxSize()
                            .clickable(actionStartActivity<MainActivity>()),
                        verticalAlignment = Alignment.Vertical.CenterVertically,
                        horizontalAlignment = Alignment.Horizontal.CenterHorizontally
                    ) {
                        Text(
                            text = "연결된 Claude 계정이 없습니다. 탭하여 추가하세요.",
                            style = TextStyle(
                                color = ColorProvider(Color(0xFF94A3B8)),
                                fontSize = 12.sp
                            )
                        )
                    }
                } else {
                    LazyColumn(modifier = GlanceModifier.fillMaxSize()) {
                        items(accounts, itemId = { it.accountId.hashCode().toLong() }) { acct ->
                            val snap = snapshots[acct.accountId]
                            Column(
                                modifier = GlanceModifier
                                    .fillMaxWidth()
                                    .padding(vertical = 4.dp)
                            ) {
                                Text(
                                    text = "${acct.provider.displayTitle} · ${acct.alias}",
                                    style = TextStyle(
                                        color = ColorProvider(Color(0xFFE2E8F0)),
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.Bold
                                    )
                                )

                                val windows = snap?.windows?.take(2).orEmpty()
                                if (windows.isEmpty()) {
                                    Text(
                                        text = "실시간 한도 조회 대기 중...",
                                        style = TextStyle(
                                            color = ColorProvider(Color(0xFF64748B)),
                                            fontSize = 11.sp
                                        )
                                    )
                                } else {
                                    val isAccountStale =
                                        snap?.isStale == true || acct.authStatus != AuthStatus.ACTIVE
                                    windows.forEach { win ->
                                        val pct = ThresholdEvaluator.resolveDisplay(
                                            win.usedPercent,
                                            settings.quotaDisplayMode
                                        )
                                        val isStalePast = isAccountStale &&
                                            ResetTimeFormatter.isResetPast(win.resetsAt, nowMs)
                                        // D1 / B10: follow UI_DATA_SPEC.md §3.3 compact format in both modes
                                        val resetLabel = if (isStalePast) {
                                            "리셋 지남"
                                        } else {
                                            ResetTimeFormatter.formatResetCompact(
                                                resetIso = win.resetsAt,
                                                windowKind = win.windowKind,
                                                mode = settings.compactResetMode,
                                                nowEpochMs = nowMs
                                            )
                                        }
                                        val barColor = if (isStalePast) {
                                            ColorProvider(Color(0xFF475569))
                                        } else {
                                            UsagePulseWidgetUpdater.thresholdColorProvider(pct.threshold)
                                        }

                                        Column(
                                            modifier = GlanceModifier
                                                .fillMaxWidth()
                                                .padding(top = 3.dp)
                                        ) {
                                            Row(
                                                modifier = GlanceModifier.fillMaxWidth(),
                                                verticalAlignment = Alignment.Vertical.CenterVertically
                                            ) {
                                                Text(
                                                    text = win.shortLabel,
                                                    style = TextStyle(
                                                        color = ColorProvider(
                                                            if (isStalePast) Color(0xFF94A3B8) else Color(0xFFCBD5E1)
                                                        ),
                                                        fontSize = 11.sp,
                                                        fontWeight = FontWeight.Medium
                                                    )
                                                )
                                                Spacer(modifier = GlanceModifier.defaultWeight())
                                                Text(
                                                    text = resetLabel,
                                                    style = TextStyle(
                                                        color = ColorProvider(
                                                            if (isStalePast) Color(0xFFFCD34D) else Color(0xFF94A3B8)
                                                        ),
                                                        fontSize = 10.sp
                                                    ),
                                                    modifier = GlanceModifier
                                                        .padding(end = 6.dp)
                                                        .clickable(
                                                            actionRunCallback<ToggleCompactResetModeAction>()
                                                        )
                                                )
                                                Text(
                                                    text = if (isStalePast) {
                                                        "마지막 ${pct.formattedPercent}"
                                                    } else {
                                                        pct.formattedPercent
                                                    },
                                                    style = TextStyle(
                                                        color = if (isStalePast) {
                                                            ColorProvider(Color(0xFF94A3B8))
                                                        } else {
                                                            UsagePulseWidgetUpdater.thresholdColorProvider(
                                                                pct.threshold
                                                            )
                                                        },
                                                        fontSize = 11.sp,
                                                        fontWeight = if (isStalePast) FontWeight.Normal else FontWeight.Bold
                                                    )
                                                )
                                            }

                                            LinearProgressIndicator(
                                                progress = pct.barFillFraction,
                                                modifier = GlanceModifier
                                                    .fillMaxWidth()
                                                    .height(6.dp)
                                                    .padding(top = 2.dp),
                                                color = barColor,
                                                backgroundColor = ColorProvider(Color(0xFF1E293B))
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

class DetailedQuotaWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = DetailedQuotaWidget()
}
