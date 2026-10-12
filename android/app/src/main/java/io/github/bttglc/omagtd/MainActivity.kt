package io.github.bttglc.omagtd

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val worker = Workers.get(this)
        SyncWork.schedule(this)
        val notices = SystemNotices(applicationContext)
        setContent { OmagtdApp(worker, notices) }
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
        worker ?: CoreWorker(core, setUp = setUp, remember = remember, alarms = { c, at -> Reminders.schedule(app, c, at) }).also { worker = it }
    }

    /** The worker, when the app has one (a notification's Done refreshes what it shows). */
    fun running(): CoreWorker? = worker
}
