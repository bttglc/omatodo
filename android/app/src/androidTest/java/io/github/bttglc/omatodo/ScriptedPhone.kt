package io.github.bttglc.omatodo

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.Omatodo

/**
 * Steps of `tools/e2e/phone_sync.py` (not part of the normal suite: each needs the script's
 * folder): the phone joins the folder at /sdcard/Sync/e2e, adds, syncs and checks, as a person
 * would, with the real folder grant and the real core.
 */
@ScriptOnly
@RunWith(AndroidJUnit4::class)
class ScriptedPhone {
    private val args = InstrumentationRegistry.getArguments()
    private val dir = Folders.context.filesDir.resolve("e2e")

    private fun core(): Omatodo {
        assumeTrue("only for tools/e2e/phone_sync.py", args.getString("e2e") == "1")
        val tree = Folders.context.contentResolver.persistedUriPermissions.map { it.uri }.firstOrNull { it.toString().endsWith("e2e") }
            ?: Folders.grant("Sync/e2e", fresh = false)
        dir.mkdirs()
        return Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "scripted-phone", DocumentFolder(Folders.context, tree), FileSafe(dir))
    }

    @Test
    fun join() {
        val core = core()
        core.syncJoin(args.getString("passphrase") ?: "correct horse battery", "Phone", moment())
    }

    @Test
    fun add() {
        val core = core()
        val line = args.getString("line") ?: "From the phone"
        val count = args.getString("count")?.toInt() ?: 1
        repeat(count) { n -> core.add(if (count == 1) line else "$line $n", "inbox", null, moment()) }
        if (args.getString("sync") != "no") core.syncRound(moment())
    }

    @Test
    fun sync() {
        core().syncRound(moment())
    }

    /** A project, a to-do in it and a ticked checklist item, made on the phone and sent. */
    @Test
    fun structure() {
        val core = core()
        val project = core.addProject("Phone project", null, moment())
        val added = core.insert("Phone task", "project:$project", uniffi.omatodo_ffi.Insert.End, null, null, moment())
        val task = (added as uniffi.omatodo_ffi.AddResult.Added).id
        val item = core.addCheck(task, "Phone item", null, moment())
        core.setCheck(item, true, moment())
        core.syncRound(moment())
    }

    @Test
    fun expect() {
        val core = core()
        core.syncRound(moment())
        val inbox = core.view("inbox", moment()).rows.map { it.title }
        val wanted = (args.getString("titles") ?: "").split("|").filter { it.isNotEmpty() }
        assertTrue("inbox $inbox lacks some of $wanted", inbox.containsAll(wanted))
    }
}

/** What the computer sets that the phone uses: its reminders and its palettes (phone_sync.py steps). */
@ScriptOnly
@RunWith(AndroidJUnit4::class)
class ScriptedFromComputer {
    private val args = InstrumentationRegistry.getArguments()

    /** A reminder set on the computer, synced: the phone's next alarm is its time, and it rings then. */
    @Test
    fun reminds() {
        assumeTrue("only for tools/e2e/phone_sync.py", args.getString("e2e") == "1")
        val dir = Folders.context.filesDir.resolve("e2e")
        val tree = Folders.context.contentResolver.persistedUriPermissions.map { it.uri }.first { it.toString().endsWith("e2e") }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "scripted-phone", DocumentFolder(Folders.context, tree), FileSafe(dir))
        core.syncRound(moment())
        val title = args.getString("title") ?: error("title")
        val next = core.nextAlarm(moment())?.let { Reminders.alarmMs(it) } ?: error("no alarm waiting")
        val rang = core.ring(moment(next + 1_000)).map { it.title }
        assertTrue("at its alarm the phone rings $rang, not $title", title in rang)
    }

    /** The computer's palettes arrive; choosing one gives its colors exactly, and "follow" goes back. */
    @Test
    fun choosesAPalette() {
        assumeTrue("only for tools/e2e/phone_sync.py", args.getString("e2e") == "1")
        val dir = Folders.context.filesDir.resolve("e2e")
        val tree = Folders.context.contentResolver.persistedUriPermissions.map { it.uri }.first { it.toString().endsWith("e2e") }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "scripted-phone", DocumentFolder(Folders.context, tree), FileSafe(dir))
        core.syncRound(moment())
        val name = args.getString("name") ?: error("name")
        assertTrue("palettes ${core.paletteNames()}", name in core.paletteNames())
        core.choosePalette(name)
        val chosen = core.palettes().dark ?: error("no palette")
        assertTrue("chose ${chosen.name}", chosen.name == name)
        assertTrue("exactly as written: ${chosen.colors}", chosen.colors["background"] == args.getString("background"))
        core.choosePalette(null)
    }
}

/** The key in a file, so the scripted steps (separate processes) find it again. */
class FileSafe(dir: java.io.File) : uniffi.omatodo_ffi.KeySafe {
    private val file = dir.resolve("e2e.key")
    override fun load(): String? = file.takeIf { it.exists() }?.readText()
    override fun save(secret: String) = file.writeText(secret)
    override fun forget() {
        file.delete()
    }
}
