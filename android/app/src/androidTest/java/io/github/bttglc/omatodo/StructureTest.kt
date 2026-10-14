package io.github.bttglc.omatodo

import androidx.activity.ComponentActivity
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.Insert
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.RowKind

@RunWith(AndroidJUnit4::class)
class StructureTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val clock = Clock { Moment(1_791_788_400_000, 120) }

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("structure-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, clock)
    }

    private fun show(worker: CoreWorker, place: String? = null) {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        if (place == null) worker.home() else worker.open(place)
        rule.setContent { OmatodoApp(worker) }
        rule.waitForIdle()
    }

    private fun bounds(text: String) = rule.onNodeWithText(text).fetchSemanticsNode().boundsInRoot

    /** Drags the + button to `to` (root coordinates) and lets go. */
    private fun dragPlusTo(to: Offset) {
        val plus = rule.onNodeWithContentDescription("New to-do")
        val from = plus.fetchSemanticsNode().boundsInRoot
        plus.performTouchInput {
            down(center)
            val start = center
            val end = to - from.topLeft
            repeat(12) { step -> moveTo(start + (end - start) * ((step + 1) / 12f)) }
            up()
        }
        rule.waitForIdle()
    }

    private fun name(text: String, confirm: String) {
        rule.onNodeWithTag("name-field").performTextReplacement(text)
        rule.onNodeWithText(confirm).performClick()
        rule.waitForIdle()
    }

    private fun projectsIn(w: CoreWorker, area: Long) = w.core.places(clock.now()).filter { it.id.startsWith("project:") && it.area == area }.map { it.title }

    @Test
    fun dropOnAreaMakesAProject() {
        val w = worker()
        val house = w.core.addArea("House", clock.now())
        w.core.addProject("Garden", house, clock.now())
        show(w)
        dragPlusTo(bounds("Garden").bottomCenter + Offset(0f, 4f))
        rule.onNodeWithText("New project in House").assertIsDisplayed()
        name("Kitchen", "Create")
        rule.onNodeWithTag("list-title").assert(hasText("Kitchen"))
        assertEquals(listOf("Garden", "Kitchen"), projectsIn(w, house))
    }

    @Test
    fun newAreaFromTheMenu() {
        val w = worker()
        show(w)
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("New area").performClick()
        name("Work", "Create")
        rule.onNodeWithText("Work").assertIsDisplayed()
        assertTrue(w.core.places(clock.now()).any { it.id.startsWith("area:") && it.title == "Work" })
    }

    @Test
    fun dropFarLeftMakesAHeading() {
        val w = worker()
        val kitchen = w.core.addProject("Kitchen", null, clock.now())
        w.core.insert("Tiles", "project:$kitchen", Insert.End, null, null, clock.now())
        w.core.addHeading("project:$kitchen", "Build", clock.now())
        show(w, "project:$kitchen")
        dragPlusTo(Offset(12f, bounds("Tiles").bottom + 4f))
        rule.onNodeWithText("New heading").assertIsDisplayed()
        name("Buy", "Create")
        val headings = w.core.view("project:$kitchen", clock.now()).rows.filter { it.kind == RowKind.HEADER && it.title.isNotEmpty() }.map { it.title }
        assertEquals("where it was dropped: above Build", listOf("Buy", "Build"), headings)
    }

    @Test
    fun renameFromTheMenu() {
        val w = worker()
        val kitchen = w.core.addProject("Kitchen", null, clock.now())
        show(w, "project:$kitchen")
        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Rename").performClick()
        name("Kitchen redo", "Rename")
        rule.onNodeWithTag("list-title").assert(hasText("Kitchen redo"))
    }

    @Test
    fun homeDragReorders() {
        val w = worker()
        val house = w.core.addArea("House", clock.now())
        w.core.addProject("Attic", house, clock.now())
        val cellar = w.core.addProject("Cellar", house, clock.now())
        show(w)
        val row = rule.onNodeWithTag("place-project:$cellar")
        val rowBounds = row.fetchSemanticsNode().boundsInRoot
        val target = bounds("House").bottomCenter + Offset(0f, -4f)
        row.performTouchInput {
            down(center)
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 200)
            val end = target - rowBounds.topLeft
            repeat(12) { step -> moveTo(center + (end - center) * ((step + 1) / 12f)) }
            up()
        }
        rule.waitForIdle()
        assertEquals(listOf("Cellar", "Attic"), projectsIn(w, house))
    }

    @Test
    fun completeProjectAsksFirst() {
        val w = worker()
        val kitchen = w.core.addProject("Kitchen", null, clock.now())
        w.core.insert("Tiles", "project:$kitchen", Insert.End, null, null, clock.now())
        show(w, "project:$kitchen")
        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Complete project").performClick()
        rule.onNodeWithText("Complete \"Kitchen\"", substring = true).assertIsDisplayed()
        rule.onNodeWithText("Complete all").performClick()
        rule.waitForIdle()
        assertTrue(w.core.detail(kitchen, clock.now()).done)
        rule.onNodeWithTag("home").assertIsDisplayed()
    }
}
