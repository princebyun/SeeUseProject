package com.usagepulse.android.ui.dashboard

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.usagepulse.android.R
import com.usagepulse.android.auth.ClaudeLoginScreen
import com.usagepulse.android.core.CompactResetMode
import com.usagepulse.android.core.DEFAULT_ACCOUNT_ALIAS
import com.usagepulse.android.core.QuotaDisplayMode
import com.usagepulse.android.notification.NotificationAccess
import com.usagepulse.android.ui.UsagePulseColors

@Composable
fun UsagePulseDashboardScreen(
    viewModel: UsagePulseViewModel
) {
    val accounts by viewModel.accountsFlow.collectAsState()
    val snapshots by viewModel.snapshotsFlow.collectAsState()
    val settings by viewModel.settingsFlow.collectAsState()
    val isRefreshing by viewModel.isRefreshing.collectAsState()
    val statusBanner by viewModel.statusBanner.collectAsState()
    val nowMs by viewModel.nowEpochMs.collectAsState()
    val notificationAccess by viewModel.notificationAccess.collectAsState()
    val context = LocalContext.current
    val reloginAccountId by viewModel.reloginAccountId.collectAsState()
    val organizationChooser by viewModel.organizationChooser.collectAsState()

    var showAddDialog by rememberSaveable { mutableStateOf(false) }
    var showClaudeWebView by rememberSaveable { mutableStateOf(false) }
    var showSettingsDialog by rememberSaveable { mutableStateOf(false) }
    var pendingAlias by rememberSaveable { mutableStateOf(DEFAULT_ACCOUNT_ALIAS) }
    var pendingReloginAccountId by rememberSaveable { mutableStateOf<String?>(null) }
    var pendingDeleteAccountId by rememberSaveable { mutableStateOf<String?>(null) }

    LaunchedEffect(reloginAccountId) {
        val targetId = reloginAccountId ?: return@LaunchedEffect
        accounts.find { it.accountId == targetId }?.let { target ->
            pendingReloginAccountId = target.accountId
            pendingAlias = target.alias
            showAddDialog = false
            showClaudeWebView = true
        }
        viewModel.consumeReloginRequest()
    }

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
                            text = stringResource(R.string.app_name),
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
                    DisplayModeChip(
                        label = "사용한 %",
                        selected = settings.quotaDisplayMode == QuotaDisplayMode.USED,
                        onClick = {
                            viewModel.updateSettings { it.copy(quotaDisplayMode = QuotaDisplayMode.USED) }
                        }
                    )
                    DisplayModeChip(
                        label = "남은 %",
                        selected = settings.quotaDisplayMode == QuotaDisplayMode.REMAINING,
                        onClick = {
                            viewModel.updateSettings { it.copy(quotaDisplayMode = QuotaDisplayMode.REMAINING) }
                        }
                    )
                    Spacer(modifier = Modifier.weight(1f))
                    DisplayModeChip(
                        label = "위젯: ${settings.compactResetMode.labelKo}",
                        selected = settings.compactResetMode == CompactResetMode.COUNTDOWN,
                        onClick = {
                            viewModel.updateSettings {
                                it.copy(compactResetMode = it.compactResetMode.toggled())
                            }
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
            val wantsNotifications = settings.thresholdAlertsEnabled ||
                settings.resetCompletedAlertsEnabled ||
                settings.statusBarEnabled
            val accessMessage = notificationAccess.messageKo
            if (wantsNotifications && accessMessage != null) {
                item {
                    NotificationBlockedCard(
                        message = accessMessage,
                        onOpenSettings = {
                            context.startActivity(
                                NotificationAccess.settingsIntent(context, notificationAccess)
                            )
                        }
                    )
                }
            }

            if (statusBanner != null) {
                item {
                    Card(
                        colors = CardDefaults.cardColors(containerColor = UsagePulseColors.SuccessBannerBg)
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
                                color = UsagePulseColors.SuccessBannerFg,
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
                        onRelogin = { viewModel.requestRelogin(account.accountId) },
                        onToggleEnabled = {
                            viewModel.setAccountEnabled(account.accountId, !account.enabled)
                        },
                        onSelectOrganization = {
                            viewModel.openOrganizationChooser(account.accountId)
                        },
                        onDelete = { pendingDeleteAccountId = account.accountId }
                    )
                }
            }
        }
    }

    accounts.find { it.accountId == pendingDeleteAccountId }?.let { target ->
        DeleteAccountDialog(
            alias = target.alias,
            onDismiss = { pendingDeleteAccountId = null },
            onConfirm = {
                pendingDeleteAccountId = null
                viewModel.deleteAccount(target.accountId)
            }
        )
    }

    organizationChooser?.let { chooser ->
        OrganizationDialog(
            chooser = chooser,
            currentOrganizationId = accounts
                .find { it.accountId == chooser.accountId }
                ?.organizationId,
            onRetry = { viewModel.openOrganizationChooser(chooser.accountId) },
            onSelect = { viewModel.selectOrganization(chooser.accountId, it) },
            onDismiss = viewModel::closeOrganizationChooser
        )
    }

    if (showAddDialog) {
        AddAccountDialog(
            initialAlias = pendingAlias,
            onDismiss = { showAddDialog = false },
            onChooseClaudeWebView = { alias ->
                pendingReloginAccountId = null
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
                val reloginId = pendingReloginAccountId
                pendingReloginAccountId = null
                showClaudeWebView = false
                viewModel.registerClaudeWebSession(
                    alias = alias,
                    sessionKey = sessionKey,
                    reloginAccountId = reloginId
                )
            },
            onDismiss = {
                pendingReloginAccountId = null
                showClaudeWebView = false
            }
        )
    }

    if (showSettingsDialog) {
        MobileSettingsDialog(
            settings = settings,
            onUpdate = { updated -> viewModel.updateSettings { updated } },
            onDismiss = { showSettingsDialog = false }
        )
    }
}

@Composable
private fun DisplayModeChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit
) {
    FilterChip(
        selected = selected,
        onClick = onClick,
        label = { Text(label) }
    )
}

@Composable
private fun NotificationBlockedCard(message: String, onOpenSettings: () -> Unit) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Text(
                text = message,
                style = MaterialTheme.typography.bodySmall,
                color = UsagePulseColors.WarningAmber,
                modifier = Modifier.weight(1f)
            )
            TextButton(onClick = onOpenSettings) {
                Text("설정 열기")
            }
        }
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
