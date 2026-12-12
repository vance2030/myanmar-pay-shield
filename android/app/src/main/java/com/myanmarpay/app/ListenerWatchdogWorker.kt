package com.myanmarpay.app
import android.content.ComponentName
import android.content.Context
import android.service.notification.NotificationListenerService
import androidx.work.*
import java.util.concurrent.TimeUnit

class ListenerWatchdogWorker(appContext: Context, params: WorkerParameters) : Worker(appContext, params) {
    override fun doWork(): Result = try {
        NotificationListenerService.requestRebind(ComponentName(applicationContext, NotificationCaptureService::class.java))
        Result.success()
    } catch (_: Throwable) { Result.retry() }

    companion object {
        fun schedule(context: Context) {
            val req = PeriodicWorkRequestBuilder<ListenerWatchdogWorker>(15, TimeUnit.MINUTES).build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork("mpay_watchdog", ExistingPeriodicWorkPolicy.KEEP, req)
        }
    }
}
