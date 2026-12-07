package com.usagepulse.android

import android.Manifest
import android.content.ActivityNotFoundException
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.browser.customtabs.CustomTabsIntent
import androidx.lifecycle.lifecycleScope
import com.usagepulse.android.notification.QuotaAlertManager
import com.usagepulse.android.notification.QuotaSyncWorker
import com.usagepulse.android.service.QuotaForegroundService
import com.usagepulse.android.ui.UsagePulseTheme
import com.usagepulse.android.ui.dashboard.UsagePulseDashboardScreen
import com.usagepulse.android.ui.dashboard.UsagePulseViewModel
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {

    private val viewModel: UsagePulseViewModel by viewModels()

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { /* handled gracefully */ }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        QuotaAlertManager.installRepositoryPostRefreshHook(this)
        QuotaSyncWorker.schedulePeriodicSync(this)
        QuotaForegroundService.syncWithSettings(this, viewModel.settingsFlow.value)

        setContent {
            UsagePulseTheme {
                UsagePulseDashboardScreen(
                    viewModel = viewModel,
                    onLaunchGeminiPkce = { alias -> launchGeminiLogin(alias) },
                    onSyncForegroundService = { updatedSettings ->
                        QuotaForegroundService.syncWithSettings(this, updatedSettings)
                    }
                )
            }
        }
    }

    /**
     * Opens Google's consent page in Chrome Custom Tabs; Google then redirects to the app's
     * loopback receiver (see `GeminiAppAuthManager`).
     */
    private fun launchGeminiLogin(alias: String) {
        lifecycleScope.launch {
            val authorizationUrl = viewModel.beginGeminiLogin(alias) ?: return@launch
            try {
                CustomTabsIntent.Builder()
                    .setShowTitle(true)
                    .build()
                    .launchUrl(this@MainActivity, Uri.parse(authorizationUrl))
            } catch (_: ActivityNotFoundException) {
                viewModel.onGeminiBrowserUnavailable()
            }
        }
    }
}
