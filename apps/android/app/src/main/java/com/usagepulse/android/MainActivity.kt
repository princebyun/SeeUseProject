package com.usagepulse.android

import android.Manifest
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import com.usagepulse.android.notification.QuotaAlertManager
import com.usagepulse.android.notification.QuotaSyncWorker
import com.usagepulse.android.service.QuotaForegroundService
import com.usagepulse.android.ui.UsagePulseTheme
import com.usagepulse.android.ui.dashboard.UsagePulseDashboardScreen
import com.usagepulse.android.ui.dashboard.UsagePulseViewModel

class MainActivity : ComponentActivity() {

    private val viewModel: UsagePulseViewModel by viewModels()

    private val geminiAuthLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        viewModel.completeGeminiPkceCallback(result.data)
    }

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
                    onLaunchGeminiPkce = { alias ->
                        val intent = viewModel.prepareGeminiPkceIntent(alias)
                        geminiAuthLauncher.launch(intent)
                    },
                    onSyncForegroundService = { updatedSettings ->
                        QuotaForegroundService.syncWithSettings(this, updatedSettings)
                    }
                )
            }
        }
    }
}
