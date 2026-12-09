package com.usagepulse.android.ui.dashboard

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.usagepulse.android.auth.ClaudeLoginScreen
import com.usagepulse.android.core.AccountQuotaSnapshot
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.AuthStatus
import com.usagepulse.android.core.CompactResetMode
import com.usagepulse.android.core.ProviderAccount
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.core.ResetTimeFormatter
import com.usagepulse.android.core.StaleContext
import com.usagepulse.android.core.ThresholdEvaluator
import com.usagepulse.android.ui.toComposeColor

@Composable
fun UsagePulseDashboardScreen(
    viewModel: UsagePulseViewModel,
    onSyncForegroundService: (AndroidAppSettings) -> Unit
) {
    val accounts by viewModel.accountsFlow.collectAsState()
    val snapshots by viewModel.snapshotsFlow.collectAsState()
    val settings by viewModel.settingsFlow.collectAsState()
    val isRefreshing by viewModel.isRefreshing.collectAsState()
    val statusBanner by viewModel.statusBanner.collectAsState()
    val nowMs by viewModel.nowEpochMs.collectAsState()

    var showAddDialog by remember { mutableStateOf(false) }
    var showClaudeWebView by remember { mutableStateOf(false) }
    var showSettingsDialog by remember { mutableStateOf(false) }
    var pendingAlias by remember { mutableStateOf("Personal") }

    Scaffold(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding(),
        containerColor = MaterialTheme.colorScheme.background,
        topBar = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(MaterialTheme.colorScheme.surface)
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column {
                        Text(
                            text = "UsagePulse",
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.Bold,
                            color = MaterialTheme.colorScheme.onSurface
                        )
                        Text(
                            text = "실시간 Claude 한도(%) & 리셋 모니터",
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }

                    Row(verticalAlignment = Alignment.CenterVertically) {
                        IconButton(
                            onClick = { viewModel.refreshAll(isManual = true) },
                            enabled = !isRefreshing
                        ) {
                            Icon(Icons.Default.Refresh, contentDescription = "새로고침")
                        }
                        IconButton(onClick = { showSettingsDialog = true }) {
                            Icon(Icons.Default.Settings, contentDescription = "상태바 및 알림 설정")
                        }
                        Button(
                            onClick = { showAddDialog = true },
                            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp)
                        ) {
                            Icon(Icons.Default.Add, contentDescription = null)
                            Text("계정 추가", modifier = Modifier.padding(start = 4.dp))
                        }
                    }
                }

                // Global Display Mode Toggle (사용한 % <-> 남은 %) & Compact Widget Reset Toggle
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    FilterChip(
                        selected = settings.quotaDisplayMode == QuotaDisplayMode.USED,
                        onClick = {
                            viewModel.updateSettings {
                                val next = it.copy(quotaDisplayMode = QuotaDisplayMode.USED)
                                onSyncForegroundService(next)
                                next
                            }
                        },
                        label = { Text("사용한 %") }
                    )
                    FilterChip(
                        selected = settings.quotaDisplayMode == QuotaDisplayMode.REMAINING,
                        onClick = {
                            viewModel.updateSettings {
                                val next = it.copy(quotaDisplayMode = QuotaDisplayMode.REMAINING)
                                onSyncForegroundService(next)
                                next
                            }
                        },
                        label = { Text("남은 %") }
                    )
                    Spacer(modifier = Modifier.weight(1f))
                    FilterChip(
                        selected = settings.compactResetMode == CompactResetMode.COUNTDOWN,
                        onClick = {
                            viewModel.updateSettings {
                                it.copy(
                                    compactResetMode = if (it.compactResetMode == CompactResetMode.DATETIME) {
                                        CompactResetMode.COUNTDOWN
                                    } else {
                                        CompactResetMode.DATETIME
                                    }
                                )
                            }
                        },
                        label = {
                            Text(
                                if (settings.compactResetMode == CompactResetMode.DATETIME) {
                                    "위젯: 날짜·시각"
                                } else {
                                    "위젯: 카운트다운"
                                }
                            )
                        }
                    )
                }
            }
        }
    ) { innerPadding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            if (statusBanner != null) {
                item {
                    Card(
                        colors = CardDefaults.cardColors(containerColor = Color(0xFF064E3B))
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 10.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Text(
                                text = statusBanner.orEmpty(),
                                style = MaterialTheme.typography.bodySmall,
                                color = Color(0xFFA7F3D0),
                                modifier = Modifier.weight(1f)
                            )
                            TextButton(onClick = { viewModel.dismissBanner() }) {
                                Text("확인")
                            }
                        }
                    }
                }
            }

            if (accounts.isEmpty()) {
                item {
                    EmptyAccountsCard(onAddClick = { showAddDialog = true })
                }
            } else {
                items(accounts, key = { it.accountId }) { account ->
                    MobileAccountCard(
                        account = account,
                        snapshot = snapshots[account.accountId],
                        displayMode = settings.quotaDisplayMode,
                        nowEpochMs = nowMs,
                        showPaceMarker = settings.showPaceMarker,
                        onRefresh = { viewModel.refreshAccount(account.accountId) },
                        onDelete = { viewModel.deleteAccount(account.accountId) }
                    )
                }
            }
        }
    }

    if (showAddDialog) {
        AddAccountDialog(
            initialAlias = pendingAlias,
            onDismiss = { showAddDialog = false },
            onChooseClaudeWebView = { alias ->
                pendingAlias = alias
                showAddDialog = false
                showClaudeWebView = true
            }
        )
    }

    if (showClaudeWebView) {
        ClaudeLoginScreen(
            alias = pendingAlias,
            onSessionCaptured = { alias, sessionKey ->
                showClaudeWebView = false
                viewModel.registerClaudeWebSession(alias, sessionKey)
            },
            onDismiss = { showClaudeWebView = false }
        )
    }

    if (showSettingsDialog) {
        MobileSettingsDialog(
            settings = settings,
            onUpdate = { updated ->
                viewModel.updateSettings { updated }
                onSyncForegroundService(updated)
            },
            onDismiss = { showSettingsDialog = false }
        )
    }
}

@Composable
private fun EmptyAccountsCard(onAddClick: () -> Unit) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Text(
                text = "연결된 계정이 없습니다",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.Bold
            )
            Text(
                text = "Claude 웹 보안 로그인으로 Personal · Work 등 여러 Claude 계정을 독립적으로 연결하세요.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
            Button(onClick = onAddClick) {
                Text("계정 연결 시작하기")
            }
        }
    }
}

@Composable
private fun MobileAccountCard(
    account: ProviderAccount,
    snapshot: AccountQuotaSnapshot?,
    displayMode: QuotaDisplayMode,
    nowEpochMs: Long,
    showPaceMarker: Boolean,
    onRefresh: () -> Unit,
    onDelete: () -> Unit
) {
    val peak = snapshot?.peakUsedPercent ?: 0.0
    val threshold = ThresholdEvaluator.evaluate(peak)
    val accent = threshold.toComposeColor()

    val backoffUntilMs = ResetTimeFormatter.parseIsoInstant(account.backoffUntil)?.toEpochMilli()
    val isRateLimitedBackoffActive =
        account.authStatus == AuthStatus.RATE_LIMITED &&
            backoffUntilMs != null &&
            nowEpochMs < backoffUntilMs
    val lastSuccessText = ResetTimeFormatter.formatShortLocalTime(account.lastSuccessAt, nowEpochMs)
    val retryTimeText = ResetTimeFormatter.formatShortLocalTime(account.backoffUntil, nowEpochMs)
    val staleContext = StaleContext(
        isStale = snapshot?.isStale == true || account.authStatus != AuthStatus.ACTIVE,
        authStatus = account.authStatus,
        authMethod = account.authMethod,
        provider = account.provider,
        backoffUntil = account.backoffUntil,
        errorMessage = snapshot?.errorMessage
    )

    val providerBg = Color(0x33F97316)
    val providerFg = Color(0xFFFDBA74)

    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        border = BorderStroke(
            width = 1.dp,
            color = if (threshold.isElevated) accent.copy(alpha = 0.5f) else Color(0xFF1E293B)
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
                    Text(
                        text = account.provider.displayTitle,
                        style = MaterialTheme.typography.labelSmall,
                        fontWeight = FontWeight.Bold,
                        color = providerFg,
                        modifier = Modifier
                            .background(providerBg, RoundedCornerShape(6.dp))
                            .padding(horizontal = 8.dp, vertical = 3.dp)
                    )
                    Text(
                        text = account.alias,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Bold
                    )
                    Text(
                        text = threshold.labelKo,
                        style = MaterialTheme.typography.labelSmall,
                        color = accent,
                        modifier = Modifier
                            .background(accent.copy(alpha = 0.16f), RoundedCornerShape(999.dp))
                            .padding(horizontal = 8.dp, vertical = 2.dp)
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
                            tint = Color(0xFFF87171)
                        )
                    }
                }
            }

            if (account.authStatus == AuthStatus.AUTH_EXPIRED) {
                val suffix = lastSuccessText?.let { " (마지막 성공 $it)" }.orEmpty()
                Text(
                    text = "인증이 만료되었습니다. 계정을 다시 연결해 주세요.$suffix",
                    style = MaterialTheme.typography.labelMedium,
                    color = Color(0xFFFCA5A5)
                )
            } else if (account.authStatus == AuthStatus.RATE_LIMITED) {
                val parts = listOfNotNull(
                    lastSuccessText?.let { "마지막 성공 $it" },
                    retryTimeText?.let { "$it 이후 재시도" } ?: "백오프 후 자동 재시도"
                ).joinToString(" · ")
                Text(
                    text = "429 요청 제한 — $parts",
                    style = MaterialTheme.typography.labelMedium,
                    color = Color(0xFFFCD34D)
                )
            } else if (account.authStatus == AuthStatus.ERROR) {
                val parts = listOfNotNull(
                    lastSuccessText?.let { "마지막 성공 $it" },
                    retryTimeText?.let { "$it 이후 자동 재시도" } ?: "연결 확인 후 자동 재시도"
                ).joinToString(" · ")
                Text(
                    text = "조회 오류 — $parts",
                    style = MaterialTheme.typography.labelMedium,
                    color = Color(0xFFFCA5A5)
                )
            }

            if (snapshot != null && snapshot.windows.isNotEmpty()) {
                snapshot.windows.forEachIndexed { idx, win ->
                    if (idx > 0) {
                        HorizontalDivider(color = Color(0xFF1E293B))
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
        }
    }
}

@Composable
private fun AddAccountDialog(
    initialAlias: String,
    onDismiss: () -> Unit,
    onChooseClaudeWebView: (String) -> Unit
) {
    var alias by remember { mutableStateOf(initialAlias) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Claude 계정 추가") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(
                    value = alias,
                    onValueChange = { alias = it },
                    label = { Text("계정 별칭 (예: Personal, Work)") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                Button(
                    onClick = { onChooseClaudeWebView(alias) },
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Text("Claude 보안 WebView 로그인")
                }
            }
        },
        confirmButton = {},
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("취소") }
        }
    )
}

@Composable
private fun MobileSettingsDialog(
    settings: AndroidAppSettings,
    onUpdate: (AndroidAppSettings) -> Unit,
    onDismiss: () -> Unit
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("상태 표시줄 & 알림 설정") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text("상단 상태 표시줄 실시간 % 표시", style = MaterialTheme.typography.bodyMedium)
                    Switch(
                        checked = settings.statusBarEnabled,
                        onCheckedChange = { onUpdate(settings.copy(statusBarEnabled = it)) }
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        "소비 속도 기준선(Pace Marker) 표시",
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.weight(1f)
                    )
                    Switch(
                        checked = settings.showPaceMarker,
                        onCheckedChange = { onUpdate(settings.copy(showPaceMarker = it)) }
                    )
                }

                HorizontalDivider()

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        "${ThresholdEvaluator.WARNING_ALERT_PERCENT}% 주의 · ${ThresholdEvaluator.CRITICAL_ALERT_PERCENT}% 경고 알림",
                        style = MaterialTheme.typography.bodyMedium
                    )
                    Switch(
                        checked = settings.thresholdAlertsEnabled,
                        onCheckedChange = { onUpdate(settings.copy(thresholdAlertsEnabled = it)) }
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text("한도 리셋 완료 시각 알림", style = MaterialTheme.typography.bodyMedium)
                    Switch(
                        checked = settings.resetCompletedAlertsEnabled,
                        onCheckedChange = {
                            onUpdate(settings.copy(resetCompletedAlertsEnabled = it))
                        }
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("닫기") }
        }
    )
}
