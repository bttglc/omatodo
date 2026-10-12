package io.github.bttglc.omagtd

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import uniffi.omagtd_ffi.Insert

class MainActivity : ComponentActivity() {
    /** The list could be opened (else the damaged-database screen shows). */
    private var opened = false

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        Core.attempt(this).exceptionOrNull()?.let { damaged ->
            setContent { Damaged(damaged.message ?: damaged.toString()) }
            return
        }
        opened = true
        val worker = Workers.get(this)
        SyncWork.schedule(this)
        val notices = SystemNotices(applicationContext)
        if (savedInstanceState == null) arrived(intent)
        setContent { OmagtdApp(worker, notices) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (opened) arrived(intent)
    }

    @Composable
    private fun Damaged(reason: String) {
        val colors = colorsFrom(null, isSystemInDarkTheme())
        CompositionLocalProvider(LocalColors provides colors) {
            MaterialTheme(colorScheme = colors.scheme) {
                DamagedScreen(
                    reason,
                    onShare = { startActivity(Damage.share(this, Core.dbFile(this))) },
                    onStartOver = {
                        Damage.setAside(this, Core.dbFile(this))
                        recreate()
                    },
                )
            }
        }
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
            // Only through the alias omagtd's notification uses: MainActivity itself is exported.
            CLOSE_PROJECT -> intent.getLongExtra(ID, 0L).takeIf { it != 0L && intent.component?.className == CLOSE_ALIAS }?.let { id ->
                Reminders.dismiss(this, id)
                worker.open("project:$id")
                worker.closeRequest.value = id
            }
        }
    }

    companion object {
        const val NEW_TODO = "io.github.bttglc.omagtd.NEW_TODO"
        /** Done on a project's reminder: open it and complete it (asking first when to-dos are open). */
        const val CLOSE_PROJECT = "io.github.bttglc.omagtd.CLOSE_PROJECT"
        const val ID = "id"
        /** The not-exported way in for Done on a project's reminder (see the manifest). */
        const val CLOSE_ALIAS = "io.github.bttglc.omagtd.CloseProject"

        fun closeProject(context: android.content.Context, id: Long): Intent =
            Intent(CLOSE_PROJECT).setClassName(context.packageName, CLOSE_ALIAS).putExtra(ID, id)
    }

    override fun onResume() {
        super.onResume()
        if (!opened) return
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
        worker ?: CoreWorker(core, setUp = setUp, remember = remember, afterRefresh = { refreshed ->
            Reminders.scheduleAt(app, refreshed.nextAlarm)
            TodayWidget.draw(app, refreshed.today, refreshed.palette)
        }).also { worker = it }
    }

    /** The worker, when the app has one (a notification's Done refreshes what it shows). */
    fun running(): CoreWorker? = worker
}
