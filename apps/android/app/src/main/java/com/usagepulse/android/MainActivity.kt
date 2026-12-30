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
        // Rotation and process restore deliver the same intent again; only a new start counts.
        if (savedInstanceState == null) {
            handleReloginIntent(intent)
        }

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

    /** Opens the login screen for a tapped "다시 로그인" notification, once per tap. */
    private fun handleReloginIntent(intent: Intent) {
        val accountId = PendingIntents.takeReloginAccountId(intent) ?: return
        viewModel.requestRelogin(accountId)
    }
}
