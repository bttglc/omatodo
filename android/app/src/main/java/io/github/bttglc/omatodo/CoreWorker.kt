package io.github.bttglc.omatodo

import android.os.Handler
import android.os.Looper
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.DoneResult
import uniffi.omatodo_ffi.EditResult
import uniffi.omatodo_ffi.Insert
import uniffi.omatodo_ffi.LinePreview
import uniffi.omatodo_ffi.ListScreen
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.PlaceRow

/** A little longer than the core keeps a completed to-do in its list (`LINGER_SECONDS`). */
const val LINGER_MS = 3_500L

/** What time it is (tests move it). */
fun interface Clock {
    fun now(): Moment
}

val systemClock = Clock { moment() }

/** A new to-do being typed as a row: in which list, and where it goes there. */
data class Typing(val place: String, val position: Insert, val text: String = "")

/** Where the app keeps the folder it was given and that setup was done (tests keep nothing). */
interface Remember {
    fun folder(tree: android.net.Uri?) {}
    fun setUp() {}
}

/**
 * The one thread that talks to the core: screens never wait on the database. Every call runs in
 * order on it; results come back on the main thread and as state the screens observe.
 */
class CoreWorker(
    val core: Omatodo,
    val clock: Clock = systemClock,
    val folder: SwitchableFolder = Core.folder,
    setUp: Boolean = true,
    private val remember: Remember = object : Remember {},
    /** After every refresh (something may have changed): the next notice's alarm, the widget. */
    private val afterRefresh: (uniffi.omatodo_ffi.Refreshed) -> Unit = { },
) {
    private val thread = Executors.newSingleThreadExecutor { Thread(it, "omatodo-core") }
    private val main = Handler(Looper.getMainLooper())
    private val pending = AtomicInteger(0)

    val place = MutableStateFlow("today")
    /** The home screen shows (the lists, areas and projects) instead of a list. */
    val atHome = MutableStateFlow(true)
    /** The row being typed in the open list, if one is open. */
    val typing = MutableStateFlow<Typing?>(null)
    /** A reminder (or the day's deadline notice) is waiting to be shown. */
    val noticeWaiting = MutableStateFlow(false)
    /** A project to complete, asked for from outside (Done on its reminder); the list shows the question. */
    val closeRequest = MutableStateFlow<Long?>(null)
    /** Search is open (over home or a list). */
    val searching = MutableStateFlow(false)
    /** The tag the open list is narrowed to (a tag found by search). */
    val tag = MutableStateFlow<Long?>(null)
    /** Selecting (after a swipe left, or Select in the list's menu), and what is selected. */
    val selecting = MutableStateFlow(false)
    val selected = MutableStateFlow<Set<Long>>(emptySet())
    /** The to-do opened in place, and everything about it. */
    val opened = MutableStateFlow<Long?>(null)
    val detail = MutableStateFlow<uniffi.omatodo_ffi.TaskDetail?>(null)
    val screen = MutableStateFlow<ListScreen?>(null)
    val places = MutableStateFlow<List<PlaceRow>>(emptyList())
    val palettes = MutableStateFlow(uniffi.omatodo_ffi.Palettes(null, null))
    val preview = MutableStateFlow<LinePreview?>(null)
    /** What the opened to-do's edited title means. */
    val titlePreview = MutableStateFlow<LinePreview?>(null)
    /** "Completed · Undo" and the like, shown once. */
    val offer = MutableStateFlow<String?>(null)
    /** A problem in a line (the core's words), shown until the next refresh. */
    val problem = MutableStateFlow<String?>(null)
    /** Setup was done (alone or syncing): the lists show. */
    val setUp = MutableStateFlow(setUp)
    /** A question sync asks now (shown once), and the one waiting to be answered. */
    val question = MutableStateFlow<uniffi.omatodo_ffi.Question?>(null)
    val waiting = MutableStateFlow<uniffi.omatodo_ffi.Question?>(null)
    val sync = MutableStateFlow(core.syncSetup())

    /** Nothing is running or waiting (tests wait for this). */
    val isIdle: Boolean get() = pending.get() == 0

    fun <T> run(work: (Omatodo) -> T, then: (T) -> Unit = {}) {
        pending.incrementAndGet()
        thread.execute {
            try {
                val result = runCatching { work(core) }
                val posted = main.post {
                    try {
                        result.onSuccess(then).onFailure { problem.value = it.message }
                    } finally {
                        pending.decrementAndGet()
                    }
                }
                if (!posted) pending.decrementAndGet()
            } catch (e: Throwable) {
                pending.decrementAndGet()
                throw e
            }
        }
    }

    /** Opens a list. */
    fun open(id: String) {
        place.value = id
        tag.value = null
        searching.value = false
        atHome.value = false
        typing.value = null
        opened.value = null
        select(false)
        refresh()
    }

    /** Back to the home screen. */
    fun home() {
        atHome.value = true
        tag.value = null
        typing.value = null
        opened.value = null
        select(false)
        refresh()
    }

    /** Goes where a search result points: its list with the to-do opened, or the open list
     * (Anytime from home) narrowed to a tag. */
    fun goTo(found: uniffi.omatodo_ffi.FindRow) {
        searching.value = false
        val tagId = found.target.removePrefix("tag:").takeIf { found.target.startsWith("tag:") }?.toLongOrNull()
        if (tagId != null) {
            if (atHome.value) open("anytime")
            tag.value = tagId
            refresh()
            return
        }
        open(found.target)
        found.select?.let { openTodo(it) }
    }

    /** Starts selecting (with `id` selected), or stops. */
    fun select(on: Boolean, id: Long? = null) {
        selecting.value = on
        selected.value = if (on && id != null) setOf(id) else emptySet()
        if (on) {
            typing.value = null
            opened.value = null
        }
    }

    /** Adds a to-do to the selection, or takes it out. */
    fun toggle(id: Long) {
        selected.value = if (id in selected.value) selected.value - id else selected.value + id
    }

    /** Opens a to-do in place (closing the typed row), or closes it (`null`). */
    fun openTodo(id: Long?) {
        opened.value = id
        detail.value = null
        if (id != null) typing.value = null
        loadDetail()
    }

    private fun loadDetail() {
        val id = opened.value ?: return
        run({ core -> runCatching { core.detail(id, clock.now()) }.getOrNull() }) { shown ->
            if (opened.value != id) return@run
            if (shown == null) opened.value = null else detail.value = shown
        }
    }

    /** Changes the list through the core, then shows it again; `said` ("Trashed") offers Undo. */
    fun change(said: String? = null, work: (Omatodo, Moment) -> Unit) {
        run({ core -> work(core, clock.now()) }) {
            if (said != null) offer.value = said
            refresh()
            soon()
        }
    }

    /** Reads the open list, the places and the colors again (the day may have changed). */
    fun refresh() {
        loadDetail()
        val id = place.value
        val narrowed = tag.value
        run({ core ->
            // One read of the list for everything shown: the screen, home, the widget, the alarm.
            core.refresh(id, narrowed, clock.now()).also { afterRefresh(it) }
        }) { refreshed ->
            noticeWaiting.value = refreshed.nextAlarm != null
            places.value = refreshed.places
            palettes.value = refreshed.palettes
            sync.value = refreshed.sync
            if (place.value == id && tag.value == narrowed) {
                screen.value = refreshed.screen
                place.value = refreshed.screen.place
            }
        }
    }

    private val typed = AtomicReference<Triple<String, Int, String>?>(null)

    /** What the line being typed means (for `into`, the open list by default); only the newest line is read. */
    fun preview(line: String, cursor: Int, into: String = place.value) {
        if (typed.getAndSet(Triple(line, cursor, into)) != null) return
        run({ core ->
            val (text, at, list) = typed.getAndSet(null) ?: return@run null
            core.preview(text, at.toUInt(), list, clock.now())
        }) { if (it != null) preview.value = it }
    }

    private val titleTyped = AtomicReference<Triple<Long, String, Int>?>(null)

    /** What an opened to-do's edited title means; only the newest line is read. */
    fun previewTitle(id: Long, line: String, cursor: Int) {
        if (titleTyped.getAndSet(Triple(id, line, cursor)) != null) return
        run({ core ->
            val (task, text, at) = titleTyped.getAndSet(null) ?: return@run null
            core.editPreview(task, text, at.toUInt(), clock.now())
        }) { if (it != null) titlePreview.value = it }
    }

    /** Saves an opened to-do's edited title, read as a new line is; [done] hears a question first. */
    fun edit(id: Long, line: String, createNew: Boolean?, done: (EditResult) -> Unit = {}) {
        run({ core -> core.edit(id, line, createNew, clock.now()) }) { result ->
            done(result)
            if (result is EditResult.Done) {
                refresh()
                soon()
            }
        }
    }

    /** Adds a typed line where the + button was dropped (or at the end); in a list narrowed to a tag, with that tag. */
    fun insert(line: String, into: String, position: Insert, createNew: Boolean?, done: (AddResult) -> Unit) {
        val narrowed = tag.value.takeIf { into == place.value }
        run({ core -> core.insert(line, into, position, createNew, narrowed, clock.now()) }) { result ->
            done(result)
            if (result is AddResult.Added) {
                refresh()
                soon()
            }
        }
    }

    fun setDone(id: Long, done: Boolean, confirmed: Boolean, result: (DoneResult) -> Unit = {}) {
        run({ core -> core.setDone(id, done, confirmed, clock.now()) }) {
            result(it)
            if (it is DoneResult.Done) {
                if (done) {
                    offer.value = "Completed"
                    lingerThenRefresh()
                }
                refresh()
                soon()
            }
        }
    }

    private val linger = Runnable { refresh() }

    /** A completed to-do stays a moment (the core's linger), then the list shows it gone. */
    fun lingerThenRefresh() {
        main.removeCallbacks(linger)
        main.postDelayed(linger, LINGER_MS)
    }

    fun undo() {
        run({ core -> core.undo(clock.now()) }) {
            refresh()
            soon()
        }
    }

    /** One sync round now; what arrives shows, a question opens. */
    fun sync() {
        run({ core -> core.syncRound(clock.now()) to core.syncSetup() }) { (report, setup) ->
            sync.value = setup
            problem.value = report.problem
            if (report.question != null && report.question != waiting.value) question.value = report.question
            waiting.value = report.question
            if (report.applied > 0u) refresh()
        }
    }

    private val pendingSync = Runnable { sync() }

    /** A sync about a second after the last edit (edits close together share one). */
    fun soon() {
        main.removeCallbacks(pendingSync)
        main.postDelayed(pendingSync, 1_000)
    }

    fun answer(key: String) {
        question.value = null
        if (key == "later") return
        run({ core -> core.syncAnswer(key, clock.now()) }) {
            waiting.value = null
            sync()
            refresh()
        }
    }

    /** The new passphrase after another device changed the folder's key; `wrong` says why not. */
    fun rejoin(passphrase: String, wrong: (String) -> Unit) {
        run({ core -> runCatching { core.syncRejoin(passphrase, clock.now()); core.syncSetup() } }) { result ->
            result.onSuccess { setup ->
                question.value = null
                waiting.value = null
                sync.value = setup
                sync()
                refresh()
            }.onFailure { wrong(it.message ?: "That passphrase doesn't unlock this folder") }
        }
    }

    fun useFolder(storage: uniffi.omatodo_ffi.FolderStorage, tree: android.net.Uri?) {
        folder.target = storage
        remember.folder(tree)
    }

    fun markSetUp() {
        setUp.value = true
        remember.setUp()
        refresh()
    }

    /** Runs a sync call (setup, devices, passphrase…) and refreshes what it changed. */
    fun <T> syncCall(work: (Omatodo) -> T, then: (T) -> Unit = {}) {
        run({ core -> work(core) to core.syncSetup() }) { (result, setup) ->
            sync.value = setup
            then(result)
            refresh()
        }
    }
}
