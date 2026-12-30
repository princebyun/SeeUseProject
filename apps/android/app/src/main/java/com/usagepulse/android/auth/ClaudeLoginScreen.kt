package com.usagepulse.android.auth

import android.view.View
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.usagepulse.android.core.DEFAULT_ACCOUNT_ALIAS

/**
 * Signs in to claude.ai. The web page keeps running while the key form is shown, and `MainActivity`
 * keeps it through a rotation; closing the screen removes the web session.
 */
@Composable
fun ClaudeLoginScreen(
    alias: String,
    onSessionCaptured: (alias: String, sessionKey: String) -> Unit,
    onDismiss: () -> Unit
) {
    var currentAlias by rememberSaveable {
        mutableStateOf(alias.ifBlank { DEFAULT_ACCOUNT_ALIAS })
    }
    var showManualPaste by rememberSaveable { mutableStateOf(false) }
    val page = remember { ClaudeLoginPage() }
    val finish by rememberUpdatedState { sessionKey: String ->
        onSessionCaptured(currentAlias.trim().ifEmpty { DEFAULT_ACCOUNT_ALIAS }, sessionKey)
    }
    DisposableEffect(Unit) {
        onDispose { ClaudeLoginPage.clearWebSession() }
    }

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false)
    ) {
        Surface(
            modifier = Modifier.fillMaxSize(),
            color = MaterialTheme.colorScheme.background
        ) {
            Column(modifier = Modifier.fillMaxSize()) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "Claude 보안 로그인 ($currentAlias)",
                            style = MaterialTheme.typography.titleMedium
                        )
                        Text(
                            text = "로그인 완료 시 세션이 Android Keystore에 암호화 저장됩니다",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                        page.host?.takeUnless { showManualPaste }?.let { host ->
                            Text(
                                text = "접속 중: $host",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                    }
                    OutlinedButton(onClick = onDismiss) {
                        Text("닫기")
                    }
                }

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    OutlinedTextField(
                        value = currentAlias,
                        onValueChange = { currentAlias = it },
                        label = { Text("계정 별칭 (Personal / Work)") },
                        singleLine = true,
                        modifier = Modifier.weight(1f)
                    )
                    OutlinedButton(onClick = { showManualPaste = !showManualPaste }) {
                        Text(if (showManualPaste) "웹 로그인" else "키 직접입력")
                    }
                }

                val showsWebPage = !showManualPaste && !page.failed
                Box(modifier = Modifier.fillMaxWidth().height(4.dp)) {
                    if (showsWebPage && page.progressPercent < 100) {
                        LinearProgressIndicator(
                            progress = { page.progressPercent / 100f },
                            modifier = Modifier.fillMaxWidth()
                        )
                    }
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f)
                ) {
                    key(page.generation) {
                        AndroidView(
                            modifier = Modifier.fillMaxSize(),
                            factory = { context -> page.create(context) { finish(it) } },
                            update = { webView ->
                                webView.visibility = if (showsWebPage) View.VISIBLE else View.INVISIBLE
                            },
                            onRelease = page::release
                        )
                    }
                    when {
                        showManualPaste -> SessionKeyForm(onSubmit = finish)
                        page.failed -> LoginPageFailure(onRetry = page::retry)
                    }
                }
            }
        }
    }
}

@Composable
private fun SessionKeyForm(onSubmit: (sessionKey: String) -> Unit) {
    // Not saveable: a secret must not be written to the saved state of the activity.
    var manualKey by remember { mutableStateOf("") }
    val typedKey = ClaudeCookieParser.parseTypedSessionKey(manualKey)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        OutlinedTextField(
            value = manualKey,
            onValueChange = { manualKey = it },
            label = { Text("claude.ai sessionKey 쿠키") },
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
            isError = manualKey.isNotBlank() && typedKey == null,
            supportingText = { Text("sk-ant-로 시작하는 값을 붙여 넣어 주세요.") },
            modifier = Modifier.fillMaxWidth()
        )
        Button(
            enabled = typedKey != null,
            onClick = { typedKey?.let(onSubmit) },
            modifier = Modifier.fillMaxWidth()
        ) {
            Text("Keystore 암호화 저장 및 연결")
        }
    }
}

@Composable
private fun LoginPageFailure(onRetry: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        Text(
            text = "로그인 페이지를 불러오지 못했습니다.\n네트워크 연결을 확인한 뒤 다시 시도해 주세요.",
            style = MaterialTheme.typography.bodyMedium,
            textAlign = TextAlign.Center
        )
        Button(onClick = onRetry) {
            Text("다시 시도")
        }
    }
}
