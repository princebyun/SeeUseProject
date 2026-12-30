package com.usagepulse.android

import android.app.Application
import com.usagepulse.android.core.DiagnosticLog
import com.usagepulse.android.sync.QuotaSyncCoordinator

class UsagePulseApp : Application() {
    override fun onCreate() {
        super.onCreate()
        DiagnosticLog.init(filesDir)
        QuotaSyncCoordinator.init(this)
    }
}
