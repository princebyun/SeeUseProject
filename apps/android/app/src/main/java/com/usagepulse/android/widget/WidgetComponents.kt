package com.usagepulse.android.widget

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceModifier
import androidx.glance.action.actionStartActivity
import androidx.glance.action.clickable
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.layout.Alignment
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.padding
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import com.usagepulse.android.MainActivity
import com.usagepulse.android.R
import com.usagepulse.android.core.ALL_ACCOUNTS_PAUSED_TEXT
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AccountStatusFormatter
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.QuotaWindow
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.StaleContext
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.core.ThresholdLevel
import com.usagepulse.android.data.SecureAccountStore

object WidgetPalette {
    val CompactBg = ColorProvider(Color(0xF20F172A))
    val DetailedBg = ColorProvider(Color(0xF50F172A))
    val Title = ColorProvider(Color(0xFFF8FAFC))
    val Heading = ColorProvider(Color(0xFFE2E8F0))
    val Body = ColorProvider(Color(0xFFCBD5E1))
    val Muted = ColorProvider(Color(0xFF94A3B8))
    val Subtle = ColorProvider(Color(0xFF64748B))
    val StaleBar = ColorProvider(Color(0xFF475569))
    val Track = ColorProvider(Color(0xFF1E293B))
    val WarningAmber = ColorProvider(Color(0xFFFCD34D))
    val AccentEmerald = ColorProvider(Color(0xFF34D399))
}

data class WidgetState(
    val accounts: List<ProviderAccount>,
    val snapshots: Map<String, AccountQuotaSnapshot>,
    val settings: AndroidAppSettings,
    val nowMs: Long,
    val allAccountsPaused: Boolean = false
) {
    /** Text of a widget without any account to show. */
    fun emptyText(noAccountText: String): String =
        if (allAccountsPaused) ALL_ACCOUNTS_PAUSED_TEXT else noAccountText

    /**
     * The [max] accounts closest to a limit, in the order of the account list so that they do not
     * swap places (UI_DATA_SPEC.md §7.6).
     */
    fun mostCriticalAccounts(max: Int): List<ProviderAccount> {
        val shown = accounts
            .sortedByDescending { account ->
                StaleContext.effectivePeakUsedPercent(account, snapshots[account.accountId], nowMs) ?: -1.0
            }
            .take(max)
        return accounts.filter { it in shown }
    }

    companion object {
        fun fromValues(
            accounts: List<ProviderAccount>,
            snapshots: Map<String, AccountQuotaSnapshot>,
            settings: AndroidAppSettings,
            nowMs: Long = System.currentTimeMillis()
        ): WidgetState = WidgetState(
            accounts = accounts.filter { it.enabled },
            snapshots = snapshots,
            settings = settings,
            nowMs = nowMs,
            allAccountsPaused = accounts.isNotEmpty() && accounts.none { it.enabled }
        )

        /**
         * Observes [store]'s reactive StateFlows inside a Glance composition so updates occurring
         * during an active ~45s Glance session (refresh / mode toggle) immediately recompose (AU-1).
         */
        @Composable
        fun collectFromStore(
            store: SecureAccountStore,
            nowProvider: () -> Long = System::currentTimeMillis
        ): WidgetState {
            val accounts by store.accountsFlow.collectAsState()
            val snapshots by store.snapshotsFlow.collectAsState()
            val settings by store.settingsFlow.collectAsState()
            return fromValues(
                accounts = accounts,
                snapshots = snapshots,
                settings = settings,
                nowMs = nowProvider()
            )
        }
    }
}

data class WidgetWindowRow(
    val shortLabel: String,
    val formattedPercent: String,
    val detailedPercentText: String,
    val resetLabel: String,
    val barFillFraction: Float,
    val threshold: ThresholdLevel,
    val isStalePast: Boolean,
    /** Why the value is not live (UI_DATA_SPEC.md §7.3); `null` while it is current. */
    val notice: String? = null
) {
    /** The value is only the last known one: render it dimmed, never as a live threshold color. */
    val isOutdated: Boolean get() = isStalePast || notice != null

    /** Label for the single status slot of the 2x1 widget. */
    val compactStatusLabel: String get() = notice ?: resetLabel
}

/** The most critical window is always shown; the others fill the remaining rows in their usual order. */
private fun selectWidgetWindows(
    account: ProviderAccount,
    snapshot: AccountQuotaSnapshot?,
    nowMs: Long,
    maxRows: Int
): List<QuotaWindow> {
    val windows = snapshot?.windows.orEmpty()
    val critical = StaleContext.mostCriticalWindow(account, snapshot, nowMs)
        ?: return windows.take(maxRows)
    val shown = listOf(critical) + windows.filter { it != critical }.take(maxRows - 1)
    return windows.filter { it in shown }
}

/**
 * Pure row shaper shared by 2x1 Compact and 4x2 Detailed Glance widgets (A4 / D1 / D9).
 */
fun buildWidgetWindowRows(
    account: ProviderAccount,
    snapshot: AccountQuotaSnapshot?,
    settings: AndroidAppSettings,
    nowMs: Long,
    maxRows: Int
): List<WidgetWindowRow> {
    val windows = selectWidgetWindows(account, snapshot, nowMs, maxRows)
    if (windows.isEmpty()) return emptyList()
    val staleContext = StaleContext.of(account, snapshot)
    val notice = AccountStatusFormatter.formatShortNotice(account, snapshot, nowMs)
    return windows.map { win ->
        val pct = ThresholdEvaluator.resolveDisplay(win.usedPercent, settings.quotaDisplayMode)
        val isStalePast = staleContext.isPastReset(win.resetsAt, nowMs)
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
        WidgetWindowRow(
            shortLabel = win.shortLabel,
            formattedPercent = pct.formattedPercent,
            detailedPercentText = if (isStalePast || notice != null) {
                "마지막 ${pct.formattedPercent}"
            } else {
                pct.formattedPercent
            },
            resetLabel = resetLabel,
            barFillFraction = pct.barFillFraction,
            threshold = pct.threshold,
            isStalePast = isStalePast,
            notice = notice
        )
    }
}

@Composable
fun WidgetHeader(
    context: Context,
    titleSize: TextUnit,
    refreshLabel: String,
    refreshColor: ColorProvider,
    refreshSize: TextUnit,
    resetModeLabel: String? = null,
    hiddenAccounts: Int = 0,
    bottomPadding: Dp = 0.dp
) {
    Row(
        modifier = GlanceModifier
            .fillMaxWidth()
            .padding(bottom = bottomPadding),
        verticalAlignment = Alignment.Vertical.CenterVertically
    ) {
        Text(
            text = context.getString(R.string.app_name),
            style = TextStyle(
                color = WidgetPalette.Title,
                fontSize = titleSize,
                fontWeight = FontWeight.Bold
            ),
            modifier = GlanceModifier.clickable(actionStartActivity<MainActivity>())
        )
        Spacer(modifier = GlanceModifier.defaultWeight())
        if (hiddenAccounts > 0) {
            Text(
                text = "외 ${hiddenAccounts}개 계정",
                style = TextStyle(
                    color = WidgetPalette.Muted,
                    fontSize = 10.sp
                ),
                modifier = GlanceModifier
                    .padding(end = 4.dp)
                    .clickable(actionStartActivity<MainActivity>())
            )
        }
        if (resetModeLabel != null) {
            Text(
                text = resetModeLabel,
                style = TextStyle(
                    color = WidgetPalette.Muted,
                    fontSize = 11.sp
                ),
                modifier = GlanceModifier
                    .padding(end = 10.dp)
                    .clickable(actionRunCallback<ToggleCompactResetModeAction>())
            )
        }
        Text(
            text = refreshLabel,
            style = TextStyle(
                color = refreshColor,
                fontSize = refreshSize,
                fontWeight = FontWeight.Bold
            ),
            modifier = GlanceModifier
                .padding(horizontal = if (resetModeLabel == null) 4.dp else 0.dp)
                .clickable(actionRunCallback<RefreshWidgetsAction>())
        )
    }
}
