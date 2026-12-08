package io.github.bttglc.omatodo

import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.captureToImage
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.PaletteView
import uniffi.omatodo_ffi.RowKind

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
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, clock)
    }

    private fun show(worker: CoreWorker, place: String = "today") {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.open(place)
        rule.setContent { OmatodoApp(worker) }
        rule.waitForIdle()
    }

    private fun type(line: String) {
        rule.onNode(hasSetTextAction()).performTextInput(line)
        rule.waitForIdle()
    }

    private fun today(w: CoreWorker) = w.core.view("today", w.clock.now()).rows.filter { it.kind == RowKind.TASK }.map { it.title }

    private fun center(text: String) = rule.onNodeWithText(text).fetchSemanticsNode().boundsInRoot.center

    /** Drags the + button to `target` (root coordinates; null: wherever the Inbox target shows) and lets go. */
    private fun dragPlusTo(target: Offset?) {
        val plus = rule.onNodeWithContentDescription("New to-do")
        val from = plus.fetchSemanticsNode().boundsInRoot
        plus.performTouchInput {
            down(center)
            repeat(5) { moveBy(Offset(-10f, -10f)) }
        }
        rule.waitForIdle()
        val to = target ?: rule.onNodeWithContentDescription("Inbox target").fetchSemanticsNode().boundsInRoot.center
        plus.performTouchInput {
            val start = from.center + Offset(-50f, -50f)
            repeat(10) { step -> moveTo(start + (to - start) * ((step + 1) / 10f) - from.topLeft) }
            up()
        }
        rule.waitForIdle()
    }

    @Test
    fun tapAddsAtTheEnd() {
        val w = worker()
        w.core.add("Existing", "today", null, w.clock.now())
        show(w)
        rule.onNodeWithContentDescription("New to-do").performClick()
        rule.onNodeWithText("Add to Today").assertIsDisplayed()
        type("Call mom tomorrow")
        rule.onNodeWithTag("meaning").assertIsDisplayed()
        rule.onNode(hasText("→", substring = true)).assertExists()
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        assertEquals(listOf("Call mom"), w.core.view("upcoming", w.clock.now()).rows.filter { it.kind == RowKind.TASK }.map { it.title })
        rule.onNode(hasSetTextAction() and hasText("")).assertExists()
        type("Last")
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        type("After it")
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        assertEquals(listOf("Existing", "Last", "After it"), today(w))
        rule.onNodeWithContentDescription("Close the new to-do").performClick()
        rule.onNode(hasSetTextAction()).assertDoesNotExist()
    }

    @Test
    fun dragDropsBetweenRows() {
        val w = worker()
        w.core.add("First", "today", null, w.clock.now())
        w.core.add("Third", "today", null, w.clock.now())
        show(w)
        val between = (center("First") + center("Third")) / 2f
        dragPlusTo(between)
        type("Second")
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        assertEquals(listOf("First", "Second", "Third"), today(w))
    }

    @Test
    fun dropOnInboxTarget() {
        val w = worker()
        w.core.add("Existing", "today", null, w.clock.now())
        show(w)
        dragPlusTo(null)
        rule.onNodeWithText("Add to Inbox").assertIsDisplayed()
        type("Idea")
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        assertEquals(listOf("Idea"), w.core.view("inbox", w.clock.now()).rows.filter { it.kind == RowKind.TASK }.map { it.title })
        assertEquals(listOf("Existing"), today(w))
    }

    @Test
    fun newNameAsksFirst() {
        val w = worker()
        show(w, "inbox")
        rule.onNodeWithContentDescription("New to-do").performClick()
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
    fun completedLingersThenLeaves() {
        val clock = TestClock()
        val w = worker(clock)
        w.core.add("Call mom", "today", null, clock.now())
        show(w)
        rule.onNodeWithContentDescription("Complete Call mom").performClick()
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Reopen Call mom").assertExists()
        clock.minutes = 1
        Thread.sleep(4_500)
        rule.waitForIdle()
        rule.onNodeWithText("Call mom").assertDoesNotExist()
        assertTrue(w.core.view("logbook", clock.now()).rows.any { it.title == "Call mom" })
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

    private fun added(w: CoreWorker, line: String, place: String): Long = (w.core.add(line, place, true, w.clock.now()) as uniffi.omatodo_ffi.AddResult.Added).id

    @Test
    fun dueToDoShowsItsFlag() {
        val w = worker()
        added(w, "Pay rent by today", "anytime")
        show(w, "anytime")
        rule.onNodeWithTag("glyph-due", useUnmergedTree = true).assertExists()
        rule.onNodeWithText("today", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun canceledShowsItsGlyph() {
        val clock = TestClock()
        val w = worker(clock)
        val project = w.core.addProject("Garden", null, clock.now())
        w.core.closeProject(project, true, true, clock.now())
        clock.minutes = 24 * 60
        show(w, "logbook")
        rule.onNodeWithTag("glyph-canceled", useUnmergedTree = true).assertExists()
    }

    @Test
    fun titleLineCarriesTheGlyph() {
        val w = worker()
        show(w, "today")
        rule.onNode(hasTestTag("glyph-today") and hasAnyAncestor(hasTestTag("title-line")), useUnmergedTree = true).assertExists()
    }

    @Test
    fun longRowWraps() {
        val w = worker()
        val id = added(w, "Renew the passport before the trip to the mountains #travel #papers #urgent by today", "anytime")
        listOf("Photos", "Form", "Fee").forEach { w.core.addCheck(id, it, null, w.clock.now()) }
        show(w, "anytime")
        val title = rule.onNodeWithText("Renew the passport", substring = true, useUnmergedTree = true).assertIsDisplayed().fetchSemanticsNode().boundsInRoot
        val due = rule.onNodeWithText("today", useUnmergedTree = true).assertIsDisplayed().fetchSemanticsNode().boundsInRoot
        assertTrue("details under the title: $title / $due", due.top >= title.bottom)
        val box = rule.onNodeWithContentDescription("Complete Renew", substring = true).fetchSemanticsNode().boundsInRoot
        val min = with(rule.density) { 48.dp.toPx() }
        assertTrue("checkbox at least 48dp: $box", box.width >= min - 1 && box.height >= min - 1)
    }

    @Test
    fun rowSpeechHasDetails() {
        val w = worker()
        added(w, "Buy milk #errands", "anytime")
        show(w, "anytime")
        rule.onNode(hasContentDescription("#errands", substring = true)).assertExists()
    }

    @Test
    fun projectRowShowsItsProgress() {
        val w = worker()
        val project = w.core.addProject("Garden", null, w.clock.now())
        w.core.setWhenChoice(listOf(project), uniffi.omatodo_ffi.WhenChoice.Today, w.clock.now())
        val seeds = added(w, "Seeds +Garden", "inbox")
        added(w, "Soil +Garden", "inbox")
        w.core.setDone(seeds, true, true, w.clock.now())
        show(w, "today")
        rule.onNodeWithTag("glyph-progress-1-2", useUnmergedTree = true).assertExists()
    }

    @Test
    fun pairFollowsTheSystem() {
        val w = worker()
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = w.isIdle
        })
        w.open("today")
        var dark by mutableStateOf(false)
        rule.setContent {
            val base = androidx.compose.ui.platform.LocalConfiguration.current
            val night = android.content.res.Configuration(base).apply {
                uiMode = (uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK.inv()) or
                    (if (dark) android.content.res.Configuration.UI_MODE_NIGHT_YES else android.content.res.Configuration.UI_MODE_NIGHT_NO)
            }
            androidx.compose.runtime.CompositionLocalProvider(androidx.compose.ui.platform.LocalConfiguration provides night) { OmatodoApp(w) }
        }
        rule.waitForIdle()
        w.palettes.value = uniffi.omatodo_ffi.Palettes(
            PaletteView("catppuccin-latte", mapOf("background" to "#eff1f5", "foreground" to "#4c4f69")),
            PaletteView("tokyo-night", mapOf("background" to "#1a1b26", "foreground" to "#a9b1d6")),
        )
        fun corner() = rule.onRoot().captureToImage().toPixelMap()[4, 4]
        rule.waitForIdle()
        assertEquals(Color(0xFFEFF1F5), corner())
        dark = true
        rule.waitForIdle()
        assertEquals("switches without a restart", Color(0xFF1A1B26), corner())
    }

    @Test
    fun aTapPutsANameInTheLine() {
        val w = worker()
        w.core.addProject("Garden", null, w.clock.now())
        w.core.addProject("Kitchen", null, w.clock.now())
        show(w)
        rule.onNodeWithContentDescription("New to-do").performClick()
        // The names the word completes to, where the computer would take them with Tab.
        type("Call +Gar")
        rule.onNodeWithText("+Garden").performClick()
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasText("Call +Garden ")).assertExists()
        // A likely typo's name, a tap away.
        rule.onNode(hasSetTextAction()).performTextReplacement("Buy +Kitchn paint")
        rule.waitForIdle()
        rule.onNodeWithText("did you mean Kitchen?").performClick()
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasText("Buy +Kitchen paint")).assertExists()
    }

    @Test
    fun sigilBarInsertsMarkersAndOpensCompletions() {
        val w = worker()
        w.core.addProject("Garden", null, w.clock.now())
        w.core.addArea("Home", w.clock.now())
        added(w, "Seed #errands", "inbox")
        show(w)
        rule.onNodeWithContentDescription("New to-do").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("sigil-bar").assertIsDisplayed()
        rule.onNodeWithContentDescription("New to-do").assertDoesNotExist()
        for (tag in listOf("insert-project", "insert-area", "insert-tag", "insert-quote")) {
            rule.onNodeWithTag(tag).assertHeightIsAtLeast(48.dp).assertWidthIsAtLeast(48.dp)
        }
        type("Water plants")
        rule.onNodeWithTag("insert-project").performClick()
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasText("Water plants +")).assertExists()
        rule.onNodeWithText("+Garden").performClick()
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasText("Water plants +Garden ")).assertExists()
        rule.onNodeWithTag("insert-area").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("%Home").assertIsDisplayed()
        // Switching to another marker replaces the bare sigil in place.
        rule.onNodeWithTag("insert-tag").performClick()
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasText("Water plants +Garden #")).assertExists()
        rule.onNodeWithText("#errands").performClick()
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasText("Water plants +Garden #errands ")).assertExists()
        rule.onNodeWithContentDescription("Close the new to-do").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("sigil-bar").assertDoesNotExist()
        rule.onNodeWithContentDescription("New to-do").assertIsDisplayed()
    }
}
