package io.github.bttglc.omagtd

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import uniffi.omagtd_ffi.Insert

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val worker = Workers.get(this)
        SyncWork.schedule(this)
        val notices = SystemNotices(applicationContext)
        if (savedInstanceState == null) arrived(intent)
        setContent { OmagtdApp(worker, notices) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        arrived(intent)
    }

    /** Text shared from another app, the New to-do shortcut, the Today widget. */
    private fun arrived(intent: Intent?) {
        val worker = Workers.get(this)
        when (intent?.action) {
            Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)?.let { shared ->
                // Never added unseen: it waits as a typed row in the Inbox.
                val line = shared.lines().map { it.trim() }.filter { it.isNotEmpty() }.joinToString(" ")
                worker.open("inbox")
                worker.typing.value = Typing("inbox", Insert.End, line)
            }
            NEW_TODO -> {
                worker.open("inbox")
                worker.typing.value = Typing("inbox", Insert.End)
            }
            TodayWidget.OPEN_TODAY -> worker.open("today")
        }
    }

    companion object {
        const val NEW_TODO = "io.github.bttglc.omagtd.NEW_TODO"
    }

    override fun onResume() {
        super.onResume()
        Workers.get(this).run { refresh(); sync() }
    }
}

/** One worker per process, over the one core. */
object Workers {
    @Volatile private var worker: CoreWorker? = null

    fun get(context: android.content.Context): CoreWorker = worker ?: synchronized(this) {
        val app = context.applicationContext
        val remember = object : Remember {
            override fun folder(tree: android.net.Uri?) = Prefs.setFolder(app, tree)
            override fun setUp() = Prefs.markSetUp(app)
        }
        val core = Core.get(app)
        val setUp = Prefs.setUp(app) || core.syncSetup() !is uniffi.omagtd_ffi.SyncSetup.Off
        worker ?: CoreWorker(core, setUp = setUp, remember = remember, afterRefresh = { c, at ->
            Reminders.schedule(app, c, at)
            TodayWidget.update(app, c, at)
        }).also { worker = it }
    }

    /** The worker, when the app has one (a notification's Done refreshes what it shows). */
    fun running(): CoreWorker? = worker
}
