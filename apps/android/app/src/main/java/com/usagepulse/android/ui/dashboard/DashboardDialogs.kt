package com.usagepulse.android.ui.dashboard

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.ClaudeOrganizationOption
import com.usagepulse.android.core.DiagnosticLog
import com.usagepulse.android.core.ThresholdEvaluator
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun SettingSwitchRow(
    label: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    expandLabel: Boolean = false
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            modifier = if (expandLabel) Modifier.weight(1f) else Modifier
        )
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange
        )
    }
}

@Composable
internal fun AddAccountDialog(
    initialAlias: String,
    onDismiss: () -> Unit,
    onChooseClaudeWebView: (String) -> Unit
) {
    var alias by rememberSaveable(initialAlias) { mutableStateOf(initialAlias) }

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
internal fun DeleteAccountDialog(
    alias: String,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("계정 삭제") },
        text = {
            Text("‘$alias’ 계정을 삭제할까요? 저장된 인증 정보도 함께 삭제되며 되돌릴 수 없습니다.")
        },
        confirmButton = {
            TextButton(onClick = onConfirm) {
                Text("삭제", color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("취소") }
        }
    )
}

/** Chooses which organization of a claude.ai login the account shows (T23.5). */
@Composable
internal fun OrganizationDialog(
    chooser: OrganizationChooser,
    currentOrganizationId: String?,
    onRetry: () -> Unit,
    onSelect: (ClaudeOrganizationOption) -> Unit,
    onDismiss: () -> Unit
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("조직 선택") },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                val organizations = chooser.organizations
                when {
                    chooser.error != null -> Text(
                        text = chooser.error,
                        color = MaterialTheme.colorScheme.error
                    )
                    organizations == null -> Text("조직 목록을 불러오는 중입니다...")
                    organizations.isEmpty() -> Text("이 로그인에 연결된 조직이 없습니다.")
                    else -> organizations.forEach { org ->
                        val isCurrent = org.id == currentOrganizationId
                        OutlinedButton(
                            onClick = { onSelect(org) },
                            enabled = !isCurrent,
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Text(
                                listOfNotNull(
                                    org.name?.ifBlank { null } ?: "이름 없는 조직",
                                    org.planLabel,
                                    "표시 중".takeIf { isCurrent }
                                ).joinToString(" · ")
                            )
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (chooser.error != null) {
                TextButton(onClick = onRetry) { Text("다시 시도") }
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("취소") }
        }
    )
}

@Composable
private fun PollingIntervalRow(settings: AndroidAppSettings, onSelect: (Long) -> Unit) {
    Column {
        Text("자동 갱신 주기", style = MaterialTheme.typography.bodyMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AndroidAppSettings.POLLING_INTERVAL_OPTIONS_SECONDS.forEach { seconds ->
                FilterChip(
                    selected = settings.pollingIntervalSeconds == seconds,
                    onClick = { onSelect(seconds) },
                    enabled = settings.statusBarEnabled,
                    label = { Text("${seconds / 60}분") }
                )
            }
        }
        if (!settings.statusBarEnabled) {
            Text(
                text = "상태 표시줄 표시를 끄면 약 15분마다 갱신합니다.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

@Composable
internal fun MobileSettingsDialog(
    settings: AndroidAppSettings,
    onUpdate: (AndroidAppSettings) -> Unit,
    onDismiss: () -> Unit
) {
    var showLog by rememberSaveable { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("상태 표시줄 & 알림 설정") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                SettingSwitchRow(
                    label = "상단 상태 표시줄 실시간 % 표시",
                    checked = settings.statusBarEnabled,
                    onCheckedChange = { onUpdate(settings.copy(statusBarEnabled = it)) }
                )

                PollingIntervalRow(
                    settings = settings,
                    onSelect = { onUpdate(settings.copy(pollingIntervalSeconds = it)) }
                )

                SettingSwitchRow(
                    label = "소비 속도 기준선(Pace Marker) 표시",
                    checked = settings.showPaceMarker,
                    onCheckedChange = { onUpdate(settings.copy(showPaceMarker = it)) },
                    expandLabel = true
                )

                HorizontalDivider()

                SettingSwitchRow(
                    label = "${ThresholdEvaluator.WARNING_ALERT_PERCENT}% 주의 · ${ThresholdEvaluator.CRITICAL_ALERT_PERCENT}% 경고 알림",
                    checked = settings.thresholdAlertsEnabled,
                    onCheckedChange = { onUpdate(settings.copy(thresholdAlertsEnabled = it)) }
                )

                SettingSwitchRow(
                    label = "한도 리셋 완료 시각 알림",
                    checked = settings.resetCompletedAlertsEnabled,
                    onCheckedChange = { onUpdate(settings.copy(resetCompletedAlertsEnabled = it)) }
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("닫기") }
        },
        dismissButton = {
            TextButton(onClick = { showLog = true }) { Text("진단 로그") }
        }
    )
    if (showLog) DiagnosticLogDialog(onDismiss = { showLog = false })
}

/** Shows the local diagnostic log; the user can copy it when asking for help. */
@Composable
private fun DiagnosticLogDialog(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val lines by produceState<List<String>?>(null) {
        value = withContext(Dispatchers.IO) { DiagnosticLog.recentLines() }
    }
    val text = lines.orEmpty().joinToString("\n")

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("진단 로그") },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Text(
                    text = "오류 기록은 이 기기에만 저장되며 외부로 보내지 않습니다.",
                    style = MaterialTheme.typography.bodyMedium
                )
                Text(
                    text = if (lines?.isEmpty() == true) "기록된 오류가 없습니다." else text,
                    style = MaterialTheme.typography.bodySmall
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("닫기") }
        },
        dismissButton = {
            TextButton(
                enabled = text.isNotEmpty(),
                onClick = {
                    context.getSystemService(ClipboardManager::class.java)
                        .setPrimaryClip(ClipData.newPlainText("UsagePulse", text))
                }
            ) { Text("복사") }
        }
    )
}
