package io.github.bttglc.omatodo

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.requiredWidth
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo

/** The phone reads as comfortably as the terminal: one alignment, Back everywhere, clear choices, room to touch. */
@RunWith(AndroidJUnit4::class)
class ReadabilityTest {
    @get:Rule
    val rule = createComposeRule()

    private class TestClock : Clock {
        override fun now() = Moment(1_791_788_400_000, 120)
    }

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("readability-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, TestClock())
    }

    private fun show(worker: CoreWorker, place: String? = "today") {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        if (place != null) worker.open(place) else worker.home()
        rule.setContent { OmatodoApp(worker) }
        rule.waitForIdle()
    }

    private fun boundsOf(tag: String, index: Int = 0): Rect =
        rule.onAllNodesWithTag(tag, useUnmergedTree = true)[index].fetchSemanticsNode().boundsInRoot

    private fun dp(px: Float) = with(rule.density) { px.toDp().value }

    @Test
    fun checkboxesShareOneColumn() {
        val w = worker()
        w.core.add("Existing", "today", null, w.clock.now())
        show(w)
        val row = boundsOf("glyph-check")
        val title = rule.onNodeWithText("Existing").fetchSemanticsNode().boundsInRoot
        rule.onNodeWithContentDescription("New to-do").performClick()
        rule.waitForIdle()
        val typed = boundsOf("glyph-check", 1)
        val field = rule.onNode(hasSetTextAction()).fetchSemanticsNode().boundsInRoot
        assertEquals("the typed row's checkbox under the list's", dp(row.left), dp(typed.left), 1f)
        assertEquals("the typed words under the titles", dp(title.left), dp(field.left), 1f)
        rule.onNodeWithContentDescription("Close the new to-do").performClick()
        rule.onNodeWithText("Existing").performClick()
        rule.waitForIdle()
        val opened = boundsOf("glyph-check")
        assertEquals("the opened to-do's checkbox in the same column", dp(row.left), dp(opened.left), 1f)
        assertEquals("a row's checkbox sits on the screen's edge", Sizes.edge.value, dp(row.left), 1f)
    }

    @Test
    fun settingsScreensGoBack() {
        val w = worker()
        show(w, place = null)
        for (item in listOf("Settings", "Theme", "Sync")) {
            rule.onNodeWithContentDescription("Menu").performClick()
            rule.onNodeWithText(item).performClick()
            rule.waitForIdle()
            rule.onNodeWithText("Close").assertDoesNotExist()
            rule.onNodeWithContentDescription("Back").performClick()
            rule.waitForIdle()
            rule.onNodeWithTag("home").assertIsDisplayed()
        }
    }

    @Test
    fun menusKeepOffTheEdge() {
        val w = worker()
        show(w, place = null)
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.waitForIdle()
        // On the screen: the menu is a window of its own.
        val home = rule.onNodeWithTag("home").fetchSemanticsNode()
        val edge = home.positionOnScreen.x + home.size.width
        val frame = rule.onNodeWithTag("menu", useUnmergedTree = true).fetchSemanticsNode()
        val right = frame.positionOnScreen.x + frame.size.width
        assertTrue("the menu ends ${dp(edge - right)}dp from the edge", dp(edge - right) >= Sizes.edge.value - 1f)
        rule.onAllNodesWithTag("menu-rule", useUnmergedTree = true).fetchSemanticsNodes().let { rules ->
            assertEquals("Search │ New project, New area │ the rest", 2, rules.size)
        }
    }

    @Test
    fun openedTodoActionsCarryTheirGlyphs() {
        val w = worker()
        w.core.add("Call mom", "today", null, w.clock.now())
        show(w)
        rule.onNodeWithText("Call mom").performClick()
        rule.waitForIdle()
        for (name in listOf("deadline", "tags", "checklist", "repeat", "move", "trash")) {
            rule.onNodeWithTag("glyph-action-$name", useUnmergedTree = true).assertExists()
        }
        rule.onNodeWithTag("glyph-when", useUnmergedTree = true).assertExists()
        val trash = rule.onNodeWithTag("action-trash").captureToImage().toPixelMap()
        val reds = setOf(colorsFrom(null, dark = true).red, colorsFrom(null, dark = false).red)
        val found = (0 until trash.width).any { x -> (0 until trash.height).any { y -> trash[x, y] in reds } }
        assertTrue("Trash is drawn in the palette's red", found)
    }

    @Test
    fun oneOfSeveralIsARadioAndOnOffIsASwitch() {
        val w = worker()
        show(w, place = null)
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Settings").performClick()
        rule.waitForIdle()
        // Two choices for when completed to-dos leave, three for how dates are typed: one dot each.
        assertEquals(2, rule.onAllNodesWithTag("radio-chosen", useUnmergedTree = true).fetchSemanticsNodes().size)
        assertEquals(3, rule.onAllNodesWithTag("radio-not-chosen", useUnmergedTree = true).fetchSemanticsNodes().size)
        assertEquals("no checkbox for a choice of one", 0, rule.onAllNodesWithTag("glyph-chosen", useUnmergedTree = true).fetchSemanticsNodes().size)
        val dot = boundsOf("radio-chosen")
        assertEquals("the dot on the left, at the edge", Sizes.edge.value, dp(dot.left), 1f)
        // Reminders and the deadline notice turn on and off at once: switches, at the right.
        val width = rule.onNodeWithTag("settings").fetchSemanticsNode().boundsInRoot.right
        val switches = rule.onAllNodesWithTag("switch", useUnmergedTree = true).fetchSemanticsNodes()
        assertEquals(2, switches.size)
        for (s in switches) assertEquals("at the right edge", Sizes.edge.value, dp(width - s.boundsInRoot.right), 1f)
        rule.onNodeWithText("Reminders").assertIsOn().performClick()
        rule.onNodeWithText("Reminders").assertIsOff()
    }

    @Test
    fun checklistButtonsAreLargeEnoughToTouch() {
        val w = worker()
        val id = (w.core.add("Passport", "today", true, w.clock.now()) as uniffi.omatodo_ffi.AddResult.Added).id
        w.core.addCheck(id, "Photos", null, w.clock.now())
        show(w)
        rule.onNodeWithText("Passport").performClick()
        rule.waitForIdle()
        for (label in listOf("Tick Photos", "Move Photos", "Remove Photos")) {
            rule.onNodeWithContentDescription(label).assertHeightIsAtLeast(48.dp).assertWidthIsAtLeast(48.dp)
        }
    }

    @Test
    fun aScreenStopsAtItsWidestOnALargeScreen() {
        val w = worker()
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = w.isIdle
        })
        w.open("today")
        // A tablet's width, or a phone on its side.
        rule.setContent { androidx.compose.foundation.layout.Box(androidx.compose.ui.Modifier.requiredWidth(900.dp)) { OmatodoApp(w) } }
        rule.waitForIdle()
        val list = rule.onNodeWithTag("list").fetchSemanticsNode().boundsInRoot
        assertEquals(Sizes.widest.value, dp(list.right - list.left), 1f)
    }

    /** The app at the phone's largest font size. */
    private fun showAtLargestFont(worker: CoreWorker, place: String?) {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        if (place != null) worker.open(place) else worker.home()
        rule.setContent {
            val density = androidx.compose.ui.platform.LocalDensity.current
            androidx.compose.runtime.CompositionLocalProvider(
                androidx.compose.ui.platform.LocalDensity provides androidx.compose.ui.unit.Density(density.density, 2f),
            ) { OmatodoApp(worker) }
        }
        rule.waitForIdle()
    }

    /** The text's layout: whether it is cut off, and on how many lines. */
    private fun layout(node: androidx.compose.ui.test.SemanticsNodeInteraction): androidx.compose.ui.text.TextLayoutResult {
        val results = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        node.fetchSemanticsNode().config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult].action!!(results)
        return results.first()
    }

    @Test
    fun atTheLargestFontNothingIsCutOff() {
        val w = worker()
        showAtLargestFont(w, place = null)
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Settings").performClick()
        rule.waitForIdle()
        for (label in listOf("At the end of the day", "Deadline notice at")) {
            assertTrue("\"$label\" is cut off", !layout(rule.onNodeWithText(label, useUnmergedTree = true)).hasVisualOverflow)
        }
    }

    @Test
    fun atTheLargestFontAnOpenedToDoWrapsAndStacks() {
        val w = worker()
        w.core.add("Renew passport and book the photo appointment", "today", null, w.clock.now())
        showAtLargestFont(w, place = "today")
        rule.onNodeWithText("Renew passport and book the photo appointment").performClick()
        rule.waitForIdle()
        assertTrue("the whole title shows", layout(rule.onNodeWithTag("open-title")).lineCount > 1)
        // Too narrow for two to a line: one under another, each word whole inside its cell.
        val cells = listOf("deadline", "tags", "checklist", "repeat", "move", "trash").map { boundsOf("action-$it") }
        assertTrue("stacked: $cells", cells.map { it.left }.distinct().size == 1 && cells.map { it.top }.distinct().size == cells.size)
        for (label in listOf("Deadline", "Checklist", "Repeat", "Tags", "Move", "Trash")) {
            val node = rule.onNodeWithText(label, useUnmergedTree = true).fetchSemanticsNode()
            assertTrue("\"$label\" inside its cell", node.boundsInRoot.right <= node.parent!!.boundsInRoot.right)
        }
    }

    @Test
    fun theThemesChoicesAreOneUnbrokenList() {
        // One choice among all of them, so no subhead splits it (NN/g: radio lists must appear unified).
        rule.setContent { PaletteList(listOf("latte", "nord"), uniffi.omatodo_ffi.PaletteChoice.One("nord"), onClose = {}, onChoose = {}) }
        rule.onNodeWithTag("section-rule", useUnmergedTree = true).assertDoesNotExist()
        assertEquals(1, rule.onAllNodesWithTag("radio-chosen", useUnmergedTree = true).fetchSemanticsNodes().size)
        assertEquals(3, rule.onAllNodesWithTag("radio-not-chosen", useUnmergedTree = true).fetchSemanticsNodes().size)
    }

    @Test
    fun homesPlacesAreLargerThanRows() {
        val w = worker()
        show(w, place = null)
        // Home is where every visit starts: its places read larger than a list's rows, 56dp tall.
        val row = rule.onNodeWithTag("place-inbox").fetchSemanticsNode().boundsInRoot
        assertTrue("56dp tall: ${dp(row.height)}", dp(row.height) >= 56f - 0.5f)
        assertEquals(Sizes.place, layout(rule.onNodeWithText("Inbox", useUnmergedTree = true)).layoutInput.style.fontSize)
        val glyph = boundsOf("glyph-inbox")
        assertEquals("its glyph as large as the words", with(rule.density) { (Sizes.placeGlyph * 1.6f).toDp().value }, dp(glyph.width), 1f)
    }
}
