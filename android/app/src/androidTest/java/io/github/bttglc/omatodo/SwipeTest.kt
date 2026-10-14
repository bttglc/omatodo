package io.github.bttglc.omatodo

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.RowKind

@RunWith(AndroidJUnit4::class)
class SwipeTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val clock = Clock { Moment(1_791_788_400_000, 120) }

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("swipe-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, clock)
    }

    private fun show(worker: CoreWorker) {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.open("today")
        rule.setContent { OmatodoApp(worker) }
        rule.waitForIdle()
    }

    private fun CoreWorker.added(line: String): Long = (core.add(line, "today", true, clock.now()) as AddResult.Added).id

    private fun CoreWorker.whenOf(id: Long) = core.detail(id, clock.now()).`when`

    private fun swipe(id: Long, right: Boolean) {
        rule.onNodeWithTag("row-$id").performTouchInput { if (right) swipeRight() else swipeLeft() }
        rule.waitForIdle()
    }

    @Test
    fun swipeRightOpensWhen() {
        val w = worker()
        val a = w.added("Alpha")
        show(w)
        swipe(a, right = true)
        rule.onNodeWithTag("when-chooser").assertIsDisplayed()
        for (choice in listOf("Today", "Tomorrow", "Pick a day…", "Someday", "Clear")) {
            rule.onNode(hasText(choice) and hasAnyAncestor(hasTestTag("when-chooser"))).assertIsDisplayed()
        }
        rule.onNodeWithText("Tomorrow").performClick()
        rule.waitForIdle()
        assertTrue(w.whenOf(a), w.whenOf(a).startsWith("Tomorrow"))
    }

    @Test
    fun typedWhenShowsMeaning() {
        val w = worker()
        val a = w.added("Alpha")
        show(w)
        swipe(a, right = true)
        rule.onNodeWithTag("when-field").performTextInput("fri 9am")
        rule.waitForIdle()
        rule.onNodeWithTag("when-meaning").assert(hasText("Friday", substring = true))
        rule.onNodeWithText("Set").performClick()
        rule.waitForIdle()
        assertTrue(w.whenOf(a), w.whenOf(a).contains("09:00"))
    }

    @Test
    fun swipeLeftSelectsAndBarActs() {
        val w = worker()
        val a = w.added("Alpha")
        val b = w.added("Beta")
        w.added("Gamma")
        show(w)
        swipe(a, right = false)
        rule.onNodeWithText("Beta").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("2 selected").assertIsDisplayed()
        rule.onNodeWithText("Complete").performClick()
        rule.waitForIdle()
        assertTrue(w.core.detail(a, clock.now()).done && w.core.detail(b, clock.now()).done)
        rule.onNodeWithText("2 selected").assertDoesNotExist()
        rule.onNodeWithContentDescription("New to-do").assertIsDisplayed()
    }

    @Test
    fun swipe_acts_on_its_own_row() {
        val w = worker()
        val a = w.added("Alpha")
        val b = w.added("Beta")
        show(w)
        rule.onNodeWithText("Alpha").performClick() // Alpha open
        rule.waitForIdle()
        swipe(b, right = true)
        rule.onNodeWithText("Tomorrow").performClick()
        rule.waitForIdle()
        assertTrue(w.whenOf(b), w.whenOf(b).startsWith("Tomorrow"))
        assertEquals("Today", w.whenOf(a))

        rule.onNodeWithTag("list-end").performClick() // closes Alpha's card
        swipe(a, right = false)
        rule.onNodeWithText("1 selected").assertIsDisplayed()
        rule.onNodeWithText("Trash").performClick()
        rule.waitForIdle()
        assertTrue(w.core.view("today", clock.now()).rows.none { it.kind == RowKind.TASK })
        assertFalse(w.core.view("upcoming", clock.now()).rows.none { it.id == b })
    }

    @Test
    fun selectFromTheMenu() {
        val w = worker()
        val a = w.added("Alpha")
        w.added("Beta")
        val c = w.added("Gamma")
        show(w)
        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Select").performClick()
        rule.onNodeWithText("Alpha").performClick()
        rule.onNodeWithText("Gamma").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("2 selected").assertIsDisplayed()
        rule.onNodeWithText("Trash").performClick()
        rule.waitForIdle()
        assertEquals(listOf("Beta"), w.core.view("today", clock.now()).rows.filter { it.kind == RowKind.TASK }.map { it.title })
        rule.onNodeWithText("Undo").assertIsDisplayed().performClick()
        rule.waitForIdle()
        assertTrue(listOf(a, c).all { id -> w.core.view("today", clock.now()).rows.any { it.id == id } })
    }
}
