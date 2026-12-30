package com.usagepulse.android.notification

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import com.usagepulse.android.sync.QuotaSyncCoordinator
import kotlinx.coroutines.CancellationException
import java.util.concurrent.TimeUnit

class QuotaSyncWorker(
    appContext: Context,
    params: WorkerParameters
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        return try {
            val forceRefresh = inputData.getBoolean(KEY_FORCE_REFRESH, false)
            val targetAccountId = inputData.getString(KEY_TARGET_ACCOUNT_ID)
            if (!targetAccountId.isNullOrBlank()) {
                QuotaSyncCoordinator.refreshAccount(
                    applicationContext,
                    accountId = targetAccountId,
                    isManual = false
                )
            } else {
                QuotaSyncCoordinator.refreshAll(
                    applicationContext,
                    isManual = false,
                    bypassIntervalGate = forceRefresh
                )
            }
            Result.success()
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            Result.retry()
        }
    }

    companion object {
        private const val PERIODIC_WORK_NAME = "usagepulse_periodic_quota_sync"
        private const val IMMEDIATE_WORK_NAME = "usagepulse_immediate_reset_sync"
        const val KEY_FORCE_REFRESH = "force_refresh"
        const val KEY_TARGET_ACCOUNT_ID = "target_account_id"

        fun schedulePeriodicSync(context: Context) {
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(NetworkType.CONNECTED)
                .build()

            val request = PeriodicWorkRequestBuilder<QuotaSyncWorker>(15L, TimeUnit.MINUTES)
                .setConstraints(constraints)
                .build()

            WorkManager.getInstance(context.applicationContext).enqueueUniquePeriodicWork(
                PERIODIC_WORK_NAME,
                ExistingPeriodicWorkPolicy.KEEP,
                request
            )
        }

        fun enqueueImmediateSync(context: Context, targetAccountId: String? = null) {
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(NetworkType.CONNECTED)
                .build()

            val data = workDataOf(
                KEY_FORCE_REFRESH to true,
                KEY_TARGET_ACCOUNT_ID to targetAccountId
            )
            val oneShot = OneTimeWorkRequestBuilder<QuotaSyncWorker>()
                .setConstraints(constraints)
                .setInputData(data)
                .build()

            val workName = if (!targetAccountId.isNullOrBlank()) {
                "${IMMEDIATE_WORK_NAME}_$targetAccountId"
            } else {
                IMMEDIATE_WORK_NAME
            }
            WorkManager.getInstance(context.applicationContext).enqueueUniqueWork(
                workName,
                ExistingWorkPolicy.REPLACE,
                oneShot
            )
        }
    }
}
