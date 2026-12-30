package com.usagepulse.android.ui.dashboard

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AccountStatusFormatter
import com.usagepulse.android.core.AccountStatusTone
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.RefreshStatusFormatter
import com.usagepulse.android.core.StaleContext
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.ui.UsagePulseColors
import com.usagepulse.android.ui.toComposeColor

@Composable
internal fun MobileAccountCard(
    account: ProviderAccount,
    snapshot: AccountQuotaSnapshot?,
    displayMode: QuotaDisplayMode,
    nowEpochMs: Long,
    showPaceMarker: Boolean,
    onRefresh: () -> Unit,
    onRelogin: () -> Unit,
    onDelete: () -> Unit
) {
    val staleContext = StaleContext.of(account, snapshot)
    val effectivePeak = StaleContext.effectivePeakUsedPercent(account, snapshot, nowEpochMs)
    val hasPrimaryWindow = snapshot?.windows?.any { it.windowKind.countsTowardPeak } == true
    val allStalePast = staleContext.isStale && hasPrimaryWindow && effectivePeak == null
    val threshold = ThresholdEvaluator.evaluate(effectivePeak ?: 0.0)
    val accent = threshold.toComposeColor()

    val isRateLimitedBackoffActive = AccountStatusFormatter.isRateLimitedBackoffActive(account, nowEpochMs)
    val statusBanner = AccountStatusFormatter.formatBanner(account, nowEpochMs)

    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        border = BorderStroke(
            width = 1.dp,
            color = if (!allStalePast && threshold.isElevated) accent.copy(alpha = 0.5f) else UsagePulseColors.BorderSubtle
        ),
        shape = RoundedCornerShape(16.dp)
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.weight(1f)
                ) {
                    Pill(
                        text = account.provider.displayTitle,
                        backgroundColor = UsagePulseColors.ClaudeBadgeBg,
                        textColor = UsagePulseColors.ClaudeBadgeFg,
                        cornerRadius = 6.dp,
                        horizontalPadding = 8.dp,
                        verticalPadding = 3.dp,
                        fontWeight = FontWeight.Bold
                    )
                    Text(
                        text = account.alias,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Bold
                    )
                    Pill(
                        text = if (allStalePast) "리셋 지남" else threshold.labelKo,
                        backgroundColor = if (allStalePast) {
                            UsagePulseColors.BorderSubtle
                        } else {
                            accent.copy(alpha = 0.16f)
                        },
                        textColor = if (allStalePast) {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        } else {
                            accent
                        },
                        cornerRadius = 999.dp,
                        horizontalPadding = 8.dp,
                        verticalPadding = 2.dp
                    )
                }

                Row {
                    IconButton(
                        onClick = onRefresh,
                        enabled = !isRateLimitedBackoffActive
                    ) {
                        Icon(Icons.Default.Refresh, contentDescription = "계정 새로고침")
                    }
                    IconButton(onClick = onDelete) {
                        Icon(
                            Icons.Default.Delete,
                            contentDescription = "계정 삭제",
                            tint = UsagePulseColors.ErrorIcon
                        )
                    }
                }
            }

            if (statusBanner != null) {
                Text(
                    text = statusBanner.text,
                    style = MaterialTheme.typography.labelMedium,
                    color = when (statusBanner.tone) {
                        AccountStatusTone.WARNING -> UsagePulseColors.WarningAmber
                        AccountStatusTone.ERROR -> UsagePulseColors.ErrorText
                    }
                )
            }

            if (account.authStatus == AuthStatus.AUTH_EXPIRED) {
                Button(onClick = onRelogin) {
                    Text("다시 로그인")
                }
            }

            if (snapshot != null && snapshot.windows.isNotEmpty()) {
                snapshot.windows.forEachIndexed { idx, win ->
                    if (idx > 0) {
                        HorizontalDivider(color = UsagePulseColors.BorderSubtle)
                    }
                    QuotaGaugeRow(
                        window = win,
                        displayMode = displayMode,
                        nowEpochMs = nowEpochMs,
                        showPaceMarker = showPaceMarker,
                        staleContext = staleContext
                    )
                }
            } else {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 12.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = snapshot?.errorMessage ?: "실시간 한도를 조회하는 중입니다...",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }

            // UI_DATA_SPEC.md §7.1: last successful refresh time ("마지막 갱신 14:32").
            RefreshStatusFormatter.formatLastRefreshed(
                RefreshStatusFormatter.effectiveFetchedAt(snapshot),
                nowEpochMs
            )?.let { label ->
                Text(
                    text = label,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.align(Alignment.End)
                )
            }
        }
    }
}
