package io.github.bttglc.omatodo

import android.content.Context
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit

/** Every 15 minutes while the app isn't open: a sync round, the next alarm, the widget (WorkManager: no Google services needed). */
class SyncWork(context: Context, params: WorkerParameters) : Worker(context, params) {
    override fun doWork(): Result {
        val core = Core.attempt(applicationContext).getOrNull() ?: return Result.success()
        if (runCatching { core.syncSetup() is uniffi.omatodo_ffi.SyncSetup.On }.getOrDefault(false)) {
            runCatching { core.syncRound(moment()) }
        }
        // Even without sync: the alarm is set again, so a reminder never waits on a stale moment.
        runCatching { Reminders.ring(applicationContext, core, moment()) }
        runCatching { Reminders.schedule(applicationContext, core) }
        runCatching { TodayWidget.update(applicationContext, core, moment()) }
        Workers.running()?.refresh()
        return Result.success()
    }

    companion object {
        fun schedule(context: Context) {
            val every = PeriodicWorkRequestBuilder<SyncWork>(15, TimeUnit.MINUTES).build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork("sync", ExistingPeriodicWorkPolicy.KEEP, every)
        }

        fun now(context: Context) {
            val once = OneTimeWorkRequestBuilder<SyncWork>().build()
            WorkManager.getInstance(context).enqueueUniqueWork("sync-now", ExistingWorkPolicy.KEEP, once)
        }
    }
}
