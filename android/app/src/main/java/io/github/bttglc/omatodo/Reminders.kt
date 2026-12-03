package io.github.bttglc.omatodo

import android.Manifest
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.NoticeView
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.SyncSetup

/**
 * Reminders on the phone. The core says when the next notice is due and which are due now; the
 * phone sets an exact alarm for that moment, posts each notice (Done and Open), and sets the next.
 */
object Reminders {
    private const val CHANNEL = "reminders"
    private const val DEADLINES = -1

    /** Sets the alarm for the next notice (or none when nothing is waiting). */
    fun schedule(context: Context, core: Omatodo? = Core.attempt(context).getOrNull(), at: Moment = moment()) {
        core ?: return
        scheduleAt(context, runCatching { core.nextAlarm(at) }.getOrNull())
    }

    /** Sets the alarm for the next notice at `local` (as the core says it), or none. */
    fun scheduleAt(context: Context, local: String?) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val ring = PendingIntent.getBroadcast(
            context, 0, Intent(context, AlarmReceiver::class.java), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val next = local?.let { alarmMs(it) }
        when {
            next == null -> alarms.cancel(ring)
            Build.VERSION.SDK_INT >= 31 && !alarms.canScheduleExactAlarms() -> alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, ring)
            else -> alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, ring)
        }
    }

    /**
     * The moment of a local date and time (`YYYY-MM-DDTHH:MM`, as the core says when the next
     * notice is) in the phone's time zone, DST included: 9:00 stays 9:00 across a clock change.
     */
    fun alarmMs(local: String, zone: java.time.ZoneId = java.time.ZoneId.systemDefault()): Long =
        java.time.LocalDateTime.parse(local).atZone(zone).toInstant().toEpochMilli()

    /**
     * What is due now, posted and the next alarm set: when an alarm goes off, after a reboot (a
     * reminder missed while the phone was off rings late, as the computer's would) and once
     * notifications are allowed. Sync runs via WorkManager so a slow folder never hits the
     * broadcast timeout.
     */
    fun catchUp(context: Context) {
        val core = Core.attempt(context).getOrNull() ?: return
        runCatching { ring(context, core, moment()) }
        runCatching { schedule(context, core) }
        runCatching { TodayWidget.update(context, core, moment()) }
        Workers.running()?.refresh()
        if (runCatching { core.syncSetup() is SyncSetup.On }.getOrDefault(false)) {
            runCatching { SyncWork.now(context) }
        }
    }

    /** Posts what is due now (each once), and returns it. Nothing is taken while notifications aren't allowed. */
    fun ring(context: Context, core: Omatodo, at: Moment): List<NoticeView> {
        if (!SystemNotices(context).granted()) return emptyList()
        val due = runCatching { core.ring(at) }.getOrElse { return emptyList() }
        due.forEach { notice ->
            val project = notice.id?.let { id -> runCatching { core.detail(id, at).isProject }.getOrDefault(false) } ?: false
            post(context, notice, project)
        }
        return due
    }

    private fun post(context: Context, notice: NoticeView, project: Boolean) {
        val manager = context.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Reminders", NotificationManager.IMPORTANCE_HIGH))
        val number = notice.id?.toInt() ?: DEADLINES
        val activityFlags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        val open = PendingIntent.getActivity(
            context, number, Intent(context, MainActivity::class.java).addFlags(activityFlags),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val built = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notice)
            .setContentTitle(notice.title)
            .setContentText(notice.body)
            .setContentIntent(open)
            .setAutoCancel(true)
            .setCategory(Notification.CATEGORY_REMINDER)
        notice.id?.let { id ->
            // A project may still have open to-dos: Done opens it in omatodo, which asks first.
            val done = if (project) {
                PendingIntent.getActivity(
                    context, number,
                    MainActivity.closeProject(context, id).addFlags(activityFlags),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
            } else {
                PendingIntent.getBroadcast(
                    context, number, Intent(context, DoneReceiver::class.java).putExtra(DoneReceiver.ID, id),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
            }
            built.addAction(Notification.Action.Builder(null, "Done", done).build())
            built.addAction(Notification.Action.Builder(null, "Open", open).build())
        }
        manager.notify(number, built.build())
    }

    /** Takes a notification away (its to-do was done). */
    fun dismiss(context: Context, id: Long) = context.getSystemService(NotificationManager::class.java).cancel(id.toInt())
}

/** The alarm went off: what is due, and the next alarm. */
class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext
        val result = goAsync()
        Thread {
            try {
                Reminders.catchUp(app)
            } finally {
                result.finish()
            }
        }.start()
    }
}

/** Done on a reminder's notification: completes the to-do (as tapping its circle does). */
class DoneReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getLongExtra(ID, 0L).takeIf { it != 0L } ?: return
        val app = context.applicationContext
        Reminders.dismiss(app, id)
        val result = goAsync()
        Thread {
            try {
                val core = Core.attempt(app).getOrNull() ?: return@Thread
                runCatching { core.setDone(id, true, false, moment()) }
                runCatching { Reminders.schedule(app, core) }
                Workers.running()?.run { refresh(); soon() }
            } finally {
                result.finish()
            }
        }.start()
    }

    companion object {
        const val ID = "id"
    }
}

/**
 * After a reboot or an update, alarms are gone; after the clock or the time zone changes, they are
 * at the wrong moment: ring what was missed, and set the next one again.
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext
        val result = goAsync()
        Thread {
            try {
                Reminders.catchUp(app)
            } finally {
                result.finish()
            }
        }.start()
    }
}

/** Whether notifications may be shown, and whether the person was asked already. */
interface NoticePermission {
    fun granted(): Boolean
    fun asked(): Boolean
    fun markAsked()
}

/** Nothing to ask (tests, and phones before Android 13). */
object NoAsking : NoticePermission {
    override fun granted() = true
    override fun asked() = true
    override fun markAsked() {}
}

class SystemNotices(private val context: Context) : NoticePermission {
    private val prefs get() = context.getSharedPreferences("omatodo", Context.MODE_PRIVATE)
    override fun granted() = Build.VERSION.SDK_INT < 33 || context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
    override fun asked() = prefs.getBoolean("asked_notices", false)
    override fun markAsked() = prefs.edit().putBoolean("asked_notices", true).apply()
}
