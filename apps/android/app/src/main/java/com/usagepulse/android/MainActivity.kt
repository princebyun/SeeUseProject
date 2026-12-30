package com.usagepulse.android

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import com.usagepulse.android.notification.PendingIntents
import com.usagepulse.android.service.QuotaForegroundService
import com.usagepulse.android.sync.QuotaSyncCoordinator
import com.usagepulse.android.ui.UsagePulseTheme
import com.usagepulse.android.ui.dashboard.UsagePulseDashboardScreen
import com.usagepulse.android.ui.dashboard.UsagePulseViewModel

class MainActivity : ComponentActivity() {

    private val viewModel: UsagePulseViewModel by viewModels()

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { viewModel.refreshNotificationAccess() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        QuotaSyncCoordinator.init(this)
        QuotaForegroundService.syncWithSettings(this, viewModel.settingsFlow.value)
        handleReloginIntent(intent)

        setContent {
            UsagePulseTheme {
                UsagePulseDashboardScreen(viewModel = viewModel)
            }
        }
    }

    override fun onResume() {
        super.onResume()
        viewModel.refreshNotificationAccess()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleReloginIntent(intent)
    }

    private fun handleReloginIntent(intent: Intent?) {
        val accountId = intent?.getStringExtra(PendingIntents.EXTRA_RELOGIN_ACCOUNT_ID)
        if (!accountId.isNullOrBlank()) {
            viewModel.requestRelogin(accountId)
        }
    }
}
