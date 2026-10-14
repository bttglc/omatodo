package io.github.bttglc.omatodo

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.RowKind

@RunWith(AndroidJUnit4::class)
class TrashTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private class TestClock(var minutes: Long = 0) : Clock {
        override fun now() = Moment(1_791_788_400_000 + minutes * 60_000, 120)
    }

    private val clock = TestClock()

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("trash-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, clock)
    }

    private fun show(worker: CoreWorker, place: String) {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.open(place)
        rule.setContent { OmatodoApp(worker) }
        rule.waitForIdle()
    }

    private fun CoreWorker.added(line: String): Long = (core.add(line, "today", true, clock.now()) as AddResult.Added).id

    private fun today(w: CoreWorker) = w.core.view("today", clock.now()).rows.filter { it.kind == RowKind.TASK }.map { it.title }

    @Test
    fun reopenFromLogbook() {
        val w = worker()
        val id = w.added("Call")
        w.core.setDone(id, true, false, clock.now())
        clock.minutes = 1
        show(w, "logbook")
        rule.onNodeWithContentDescription("Reopen Call").performClick()
        rule.waitForIdle()
        assertEquals(listOf("Call"), today(w))
    }

    @Test
    fun putBackFromTrash() {
        val w = worker()
        val a = w.added("Alpha")
        val b = w.added("Beta")
        w.core.trash(listOf(a, b), clock.now())
        show(w, "trash")
        rule.onNodeWithContentDescription("New to-do").assertDoesNotExist()
        rule.onNodeWithTag("row-$a").performTouchInput { swipeRight() }
        rule.onNodeWithTag("when-chooser").assertDoesNotExist()
        rule.onNodeWithText("Alpha").performClick()
        rule.onNodeWithText("Put back").performClick()
        rule.waitForIdle()
        assertEquals(listOf("Alpha"), today(w))
        rule.onNodeWithTag("row-$b").performTouchInput { swipeLeft() }
        rule.onNodeWithText("Put back").performClick()
        rule.waitForIdle()
        assertEquals(listOf("Alpha", "Beta"), today(w))
    }

    @Test
    fun emptyTrashAsksWithCount() {
        val w = worker()
        w.core.trash(listOf(w.added("Alpha"), w.added("Beta")), clock.now())
        show(w, "trash")
        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Empty Trash").performClick()
        rule.onNodeWithText("Delete 2 to-dos for good?", substring = true).assertIsDisplayed()
        rule.onNodeWithText("Keep them").performClick()
        assertEquals(2u, w.core.trashCount(clock.now()))
        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Empty Trash").performClick()
        rule.onNodeWithText("Empty").performClick()
        rule.waitForIdle()
        assertEquals(0u, w.core.trashCount(clock.now()))
        rule.onNodeWithText("Undo").assertIsDisplayed()
    }
}
