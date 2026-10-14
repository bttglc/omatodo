package io.github.bttglc.omatodo

import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import java.util.regex.Pattern
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.SyncSetup

@RunWith(AndroidJUnit4::class)
class SyncTest {
    @get:Rule
    val rule = createComposeRule()

    /** A fresh phone: its own database, no folder yet, not set up. */
    private fun fresh(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("sync-${System.nanoTime()}").apply { mkdirs() }
        val folder = SwitchableFolder()
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint-${System.nanoTime()}", folder, MemoryKeySafe())
        return CoreWorker(core, folder = folder, setUp = false)
    }

    private fun show(worker: CoreWorker) {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        rule.setContent { OmatodoApp(worker) }
        rule.waitForIdle()
    }

    /** The real folder picker: "Use this folder", then "Allow". */
    private fun pickInSystemPicker() {
        val device = Folders.device
        device.wait(Until.findObject(By.text(Pattern.compile("(?i)use this folder"))), 15_000)?.click() ?: error("no picker")
        device.wait(Until.findObject(By.text(Pattern.compile("(?i)allow"))), 10_000)?.click()
    }

    @Test
    fun aloneNeedsNoFolder() {
        val w = fresh()
        show(w)
        rule.onNodeWithText("Use omatodo on this phone").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("home").assertIsDisplayed()
        assertEquals(SyncSetup.Off, w.core.syncSetup())
    }

    @Test
    fun setupStartsAFolder() {
        Folders.shell("rm -rf /sdcard/Sync")
        Folders.shell("mkdir -p /sdcard/Sync")
        val w = fresh()
        show(w)
        rule.onNodeWithText("Sync with your computer").performClick()
        rule.onNodeWithText("Pick the folder").performClick()
        pickInSystemPicker()
        rule.waitUntil(15_000) { runCatching { rule.onNodeWithTag("passphrase").assertExists() }.isSuccess }
        rule.onNodeWithTag("passphrase").performTextInput("correct horse battery")
        rule.onNodeWithTag("passphrase-again").performTextInput("correct horse battery")
        rule.onNodeWithText("Start syncing").performClick()
        rule.waitForIdle()
        assertTrue(w.core.syncSetup() is SyncSetup.On)
        assertTrue(Folders.shell("ls /sdcard/Sync/omatodo-sync").contains("key.age"))
    }

    @Test
    fun joinAsksWhenThePhoneHasTodos() {
        // A computer (another core) starts the folder; this phone has a to-do of its own.
        val tree = Folders.grant("Sync")
        val other = Folders.context.cacheDir.resolve("other-${System.nanoTime()}").apply { mkdirs() }
        val computer = Omatodo.open(other.resolve("omatodo.db").path, other.path, "computer", DocumentFolder(Folders.context, tree), MemoryKeySafe())
        computer.syncStart("correct horse battery", "Laptop", moment())
        computer.add("From the laptop", "inbox", null, moment())
        computer.syncRound(moment())
        val w = fresh()
        w.core.add("On the phone", "inbox", null, moment())
        w.useFolder(DocumentFolder(Folders.context, tree), tree)
        show(w)
        rule.onNodeWithText("Sync with your computer").performClick()
        rule.onNodeWithText("Use this folder").performClick()
        rule.onNodeWithTag("passphrase").performTextInput("correct horse battery")
        rule.onNodeWithText("Join").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Merge both", substring = true).assertIsDisplayed().performClick()
        rule.waitForIdle()
        val inbox = w.core.view("inbox", moment()).rows.map { it.title }
        assertTrue(inbox.containsAll(listOf("From the laptop", "On the phone")))
    }

    @Test
    fun devicesListedWithLastSync() {
        val tree = Folders.grant("Sync")
        val other = Folders.context.cacheDir.resolve("other-${System.nanoTime()}").apply { mkdirs() }
        val computer = Omatodo.open(other.resolve("omatodo.db").path, other.path, "computer", DocumentFolder(Folders.context, tree), MemoryKeySafe())
        computer.syncStart("correct horse battery", "Laptop", moment())
        computer.syncRound(moment())
        val w = fresh()
        w.useFolder(DocumentFolder(Folders.context, tree), tree)
        w.core.syncJoin("correct horse battery", "Phone", moment())
        w.markSetUp()
        show(w)
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Sync").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Laptop").assertIsDisplayed()
        rule.onAllNodesWithTag("device-detail", useUnmergedTree = true)[0].assert(hasText("synced", substring = true))
    }

    @Test
    fun questionOpensAndCanBeAnsweredLater() {
        val tree = Folders.grant("Sync")
        val other = Folders.context.cacheDir.resolve("other-${System.nanoTime()}").apply { mkdirs() }
        val computer = Omatodo.open(other.resolve("omatodo.db").path, other.path, "computer", DocumentFolder(Folders.context, tree), MemoryKeySafe())
        computer.syncStart("correct horse battery", "Laptop", moment())
        repeat(60) { computer.add("Item $it", "inbox", null, moment()) }
        computer.syncRound(moment())
        val w = fresh()
        w.useFolder(DocumentFolder(Folders.context, tree), tree)
        w.core.syncJoin("correct horse battery", "Phone", moment())
        w.markSetUp()
        // The laptop removes everything at once: the phone asks before following.
        computer.view("inbox", moment()).rows.filter { it.id != 0L }.forEach { computer.setDone(it.id, true, true, moment()) }
        computer.syncRound(moment())
        show(w)
        w.sync()
        rule.waitForIdle()
        rule.onNodeWithText("would remove", substring = true).assertIsDisplayed()
        rule.onNodeWithText("Later (sync stays paused)").performClick()
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Sync").performClick()
        rule.onNodeWithText("Answer the question").performClick()
        rule.onNodeWithText("would remove", substring = true).assertIsDisplayed()
    }

    /** The laptop changes the key: the phone asks for the new passphrase, and is back in with it. */
    @Test
    fun aNewKeyElsewhereAsksForTheNewPassphrase() {
        val tree = Folders.grant("Sync")
        val other = Folders.context.cacheDir.resolve("other-${System.nanoTime()}").apply { mkdirs() }
        val computer = Omatodo.open(other.resolve("omatodo.db").path, other.path, "computer", DocumentFolder(Folders.context, tree), MemoryKeySafe())
        computer.syncStart("correct horse battery", "Laptop", moment())
        computer.syncRound(moment())
        val w = fresh()
        w.useFolder(DocumentFolder(Folders.context, tree), tree)
        w.core.syncJoin("correct horse battery", "Phone", moment())
        w.markSetUp()
        val title = "Phone ${System.nanoTime()}"
        w.core.add(title, "inbox", true, moment())
        computer.syncNewKey("a brand new passphrase", moment())
        show(w)
        w.sync()
        rule.waitForIdle()
        rule.onNodeWithText("changed this folder's key", substring = true).assertIsDisplayed()
        rule.onNodeWithText("Type the new passphrase").performClick()
        rule.onNodeWithTag("rejoin-passphrase").performTextInput("correct horse battery")
        rule.onNodeWithText("Sync again").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("doesn't unlock", substring = true).assertIsDisplayed()
        rule.onNodeWithTag("rejoin-passphrase").performTextClearance()
        rule.onNodeWithTag("rejoin-passphrase").performTextInput("a brand new passphrase")
        rule.onNodeWithText("Sync again").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("changed this folder's key", substring = true).assertDoesNotExist()
        computer.syncRound(moment())
        assertTrue(computer.view("inbox", moment()).rows.any { it.title == title })
    }
}
