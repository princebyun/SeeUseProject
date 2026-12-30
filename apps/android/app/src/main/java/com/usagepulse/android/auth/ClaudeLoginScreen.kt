package com.usagepulse.android.auth

import android.annotation.SuppressLint
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.usagepulse.android.core.DEFAULT_ACCOUNT_ALIAS

private fun CookieManager.clearAllAndFlush() {
    removeAllCookies(null)
    flush()
}

@SuppressLint("SetJavaScriptEnabled")
@Composable
fun ClaudeLoginScreen(
    alias: String,
    onSessionCaptured: (alias: String, sessionKey: String) -> Unit,
    onDismiss: () -> Unit
) {
    var currentAlias by remember { mutableStateOf(alias.ifBlank { DEFAULT_ACCOUNT_ALIAS }) }
    var manualKey by remember { mutableStateOf("") }
    var showManualPaste by remember { mutableStateOf(false) }
    var capturedOnce by remember { mutableStateOf(false) }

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

                if (showManualPaste) {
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
                            onClick = {
                                typedKey?.let { key ->
                                    onSessionCaptured(
                                        currentAlias.trim().ifEmpty { DEFAULT_ACCOUNT_ALIAS },
                                        key
                                    )
                                }
                            },
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Text("Keystore 암호화 저장 및 연결")
                        }
                    }
                } else {
                    AndroidView(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                        factory = { ctx ->
                            val cookieManager = CookieManager.getInstance()
                            cookieManager.setAcceptCookie(true)
                            // Clear prior WebView cookies so multi-account logins stay 100% isolated
                            cookieManager.clearAllAndFlush()

                            WebView(ctx).apply {
                                layoutParams = ViewGroup.LayoutParams(
                                    ViewGroup.LayoutParams.MATCH_PARENT,
                                    ViewGroup.LayoutParams.MATCH_PARENT
                                )
                                settings.javaScriptEnabled = true
                                settings.domStorageEnabled = true

                                webViewClient = object : WebViewClient() {
                                    override fun shouldOverrideUrlLoading(
                                        view: WebView?,
                                        request: WebResourceRequest?
                                    ): Boolean {
                                        inspectCookies(view)
                                        return false
                                    }

                                    override fun onPageFinished(view: WebView?, url: String?) {
                                        super.onPageFinished(view, url)
                                        inspectCookies(view)
                                    }

                                    private fun inspectCookies(view: WebView?) {
                                        if (capturedOnce) return
                                        val rawCookies = cookieManager.getCookie(ClaudeWeb.BASE_URL)
                                        val foundKey = ClaudeCookieParser.extractSessionKey(rawCookies)
                                        if (!foundKey.isNullOrBlank()) {
                                            capturedOnce = true
                                            // Scrub WebView cookies after capturing into Keystore
                                            cookieManager.clearAllAndFlush()
                                            view?.clearCache(true)
                                            onSessionCaptured(
                                                currentAlias.trim().ifEmpty { DEFAULT_ACCOUNT_ALIAS },
                                                foundKey
                                            )
                                        }
                                    }
                                }
                                loadUrl(ClaudeWeb.LOGIN_URL)
                            }
                        }
                    )
                }
            }
        }
    }
}
