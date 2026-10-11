package io.github.bttglc.omagtd

import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.graphics.Color
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omagtd_ffi.Moment
import uniffi.omagtd_ffi.Omagtd
import uniffi.omagtd_ffi.PaletteView

@RunWith(AndroidJUnit4::class)
class ScreensTest {
    @get:Rule
    val rule = createComposeRule()

    /** 2026-10-12 09:00 at UTC+2, moved by `minutes`. */
    private class TestClock(var minutes: Long = 0) : Clock {
        override fun now() = Moment(1_791_788_400_000 + minutes * 60_000, 120)
    }

    private fun worker(clock: Clock = TestClock()): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("screens-${System.nanoTime()}").apply { mkdirs() }
        val core = Omagtd.open(dir.resolve("omagtd.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, clock)
    }

    private fun show(worker: CoreWorker, place: String = "today") {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.open(place)
        rule.setContent { OmagtdApp(worker) }
        rule.waitForIdle()
    }

    private fun type(line: String) {
        rule.onNode(hasSetTextAction()).performTextInput(line)
        rule.waitForIdle()
    }

    @Test
    fun captureShowsMeaningAndAdds() {
        val w = worker()
        show(w)
        type("Call mom tomorrow #calls")
        rule.onNodeWithTag("meaning").assertIsDisplayed()
        rule.onNode(hasText("→", substring = true)).assertExists()
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasText("")).assertExists()
        rule.onNodeWithText("Add to Today").assertExists()
        assertEquals(listOf("Call mom"), w.core.view("upcoming", w.clock.now()).rows.filter { it.id != 0L }.map { it.title })
    }

    @Test
    fun newProjectAsksFirst() {
        val w = worker()
        show(w, "inbox")
        type("Plan trip +Holiday")
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.onNodeWithText("Create project \"Holiday\"?").assertIsDisplayed()
        rule.onNodeWithText("Create").performClick()
        rule.waitForIdle()
        assertTrue(w.core.places(w.clock.now()).any { it.title == "Holiday" })
    }

    @Test
    fun tapCircleCompletesWithUndo() {
        val w = worker()
        w.core.add("Call mom", "today", null, w.clock.now())
        show(w)
        rule.onNodeWithContentDescription("Complete Call mom").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Undo").assertIsDisplayed().performClick()
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Complete Call mom").assertExists()
        assertEquals(false, w.core.view("today", w.clock.now()).rows.single { it.title == "Call mom" }.done)
    }

    @Test
    fun placesSheetSwitchesLists() {
        val w = worker()
        w.core.add("Idea", "inbox", null, w.clock.now())
        show(w, "today")
        rule.onNodeWithTag("list-title").performClick()
        rule.onNodeWithTag("place-inbox").assertIsDisplayed().performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("list-title").assert(hasText("Inbox"))
        rule.onNodeWithText("Idea").assertIsDisplayed()
    }

    @Test
    fun dayChangeRefreshes() {
        val clock = TestClock()
        val w = worker(clock)
        w.core.add("Dentist tomorrow", "inbox", null, clock.now())
        show(w, "today")
        rule.onNodeWithText("Dentist").assertDoesNotExist()
        clock.minutes = 24 * 60
        w.refresh()
        rule.waitForIdle()
        rule.onNodeWithText("Dentist").assertIsDisplayed()
    }

    @Test
    fun paletteUsedExactly() {
        val palette = PaletteView("test", mapOf("background" to "#102030", "foreground" to "#d0d0d0", "accent" to "#ff8800", "dark_foreground" to "#808080"))
        val colors = colorsFrom(palette, dark = true)
        assertEquals(Color(0xFF102030), colors.background)
        assertEquals(Color(0xFFFF8800), colors.accent)
        assertEquals(Color(0xFF808080), colors.dim)
    }
}
