package io.github.bttglc.omatodo

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.RowKind

@RunWith(AndroidJUnit4::class)
class OpenTodoTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val clock = Clock { Moment(1_791_788_400_000, 120) }

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("open-${System.nanoTime()}").apply { mkdirs() }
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

    private fun CoreWorker.added(line: String, place: String = "today"): Long =
        (core.add(line, place, true, clock.now()) as AddResult.Added).id

    private fun today(w: CoreWorker) = w.core.view("today", clock.now()).rows.filter { it.kind == RowKind.TASK }.map { it.title }

    private fun openRow(title: String) {
        rule.onNodeWithText(title).performClick()
        rule.waitForIdle()
    }

    @Test
    fun tapOpensInPlace() {
        val w = worker()
        w.added("Alpha", "inbox")
        w.added("Beta", "inbox")
        show(w, "inbox")
        openRow("Alpha")
        rule.onNodeWithTag("open-todo").assertIsDisplayed()
        rule.onNodeWithText("Notes").assertIsDisplayed()
        for (button in listOf("When", "Deadline", "Tags", "Move", "Trash")) rule.onNodeWithText(button).assertIsDisplayed()
        rule.onNodeWithText("Beta").assertIsDisplayed()
    }

    @Test
    fun notesAndTitleSave() {
        val w = worker()
        val id = w.added("Alpha")
        w.added("Beta")
        show(w)
        openRow("Alpha")
        rule.onNodeWithTag("open-title").performTextReplacement("Alpha two")
        rule.onNodeWithTag("open-notes").performTextInput("Bring the list")
        openRow("Beta") // outside the card: closes it
        rule.onNodeWithTag("open-todo").assertDoesNotExist()
        val detail = w.core.detail(id, clock.now())
        assertEquals("Alpha two", detail.title)
        assertEquals("Bring the list", detail.notes)
    }

    /** The title reads as a new line does: markers move it, a schedule sets When, Done applies it. */
    @Test
    fun anEditedTitleReadsAsALine() {
        val w = worker()
        w.core.addProject("Kitchen", null, clock.now())
        val id = w.added("Alpha")
        show(w)
        openRow("Alpha")
        rule.onNodeWithTag("open-title").performTextReplacement("Alpha +Kitchen 9am")
        rule.waitForIdle()
        rule.onNodeWithTag("open-meaning").assert(hasText("→ Kitchen", substring = true))
        rule.onNodeWithTag("open-title").performImeAction()
        rule.waitForIdle()
        val detail = w.core.detail(id, clock.now())
        assertEquals("Alpha" to "Kitchen", detail.title to detail.placeTitle)
        assertTrue(detail.`when`, detail.`when`.contains("09:00"))
        rule.onNodeWithTag("open-title").assert(hasText("Alpha"))
    }

    /** A new name is asked about before anything is made; closing keeps its words as text. */
    @Test
    fun anEditedTitleAsksBeforeMakingANewName() {
        val w = worker()
        val id = w.added("Alpha")
        w.added("Beta")
        show(w)
        openRow("Alpha")
        rule.onNodeWithTag("open-title").performTextReplacement("Alpha +Garden")
        rule.onNodeWithTag("open-title").performImeAction()
        rule.waitForIdle()
        rule.onNodeWithText("Create project \"Garden\"?").assertIsDisplayed()
        rule.onNodeWithText("Create").performClick()
        rule.waitForIdle()
        assertEquals("Garden", w.core.detail(id, clock.now()).placeTitle)

        val beta = w.core.view("today", clock.now()).rows.first { it.title == "Beta" }.id
        openRow("Beta") // outside the card: closes it
        openRow("Beta")
        rule.onNodeWithTag("open-title").performTextReplacement("Beta +Shed")
        openRow("Alpha") // outside the card: closes it
        assertEquals("Beta +Shed", w.core.detail(beta, clock.now()).title)
    }

    /** A to-do arriving above an opened one (a sync, the linger) leaves its typing where it is. */
    @Test
    fun typingSurvivesARowAddedAbove() {
        val w = worker()
        w.added("Beta", "inbox")
        show(w, "inbox")
        openRow("Beta")
        rule.onNodeWithTag("open-notes").performTextInput("Half typed")
        rule.runOnIdle { w.core.insert("Alpha", "inbox", uniffi.omatodo_ffi.Insert.Top, true, null, clock.now()) }
        rule.runOnIdle { w.refresh() }
        rule.waitForIdle()
        rule.onNodeWithText("Alpha").assertIsDisplayed()
        rule.onNodeWithTag("open-notes").assert(hasText("Half typed"))
    }

    @Test
    fun addDeadlineAndTags() {
        val w = worker()
        val id = w.added("Alpha")
        show(w)
        openRow("Alpha")
        rule.onNodeWithText("Deadline").performClick()
        rule.onNodeWithTag("deadline-field").performTextInput("fri")
        rule.onNodeWithText("Set").performClick()
        rule.waitForIdle()
        assertNotNull(w.core.detail(id, clock.now()).deadline)
        rule.onNodeWithTag("open-deadline").assertIsDisplayed()

        rule.onNodeWithText("Tags").performClick()
        rule.onNodeWithTag("new-tag").performTextInput("errands")
        rule.onNodeWithText("Set").performClick()
        rule.waitForIdle()
        assertEquals(listOf("errands"), w.core.detail(id, clock.now()).tags)
        rule.onNodeWithText("#errands").assertIsDisplayed()
    }

    @Test
    fun moveAndTrashFromTheCard() {
        val w = worker()
        w.added("Tiles +Kitchen", "inbox")
        val alpha = w.added("Alpha")
        w.added("Beta")
        show(w)
        openRow("Alpha")
        rule.onNodeWithText("Move").performClick()
        rule.onNodeWithText("Kitchen").performClick()
        rule.waitForIdle()
        assertTrue(w.core.detail(alpha, clock.now()).place.startsWith("project:"))

        openRow("Beta")
        rule.onNodeWithText("Trash").performClick()
        rule.waitForIdle()
        assertEquals(listOf("Alpha"), today(w))
        rule.onNodeWithText("Undo").assertIsDisplayed().performClick()
        rule.waitForIdle()
        assertEquals(listOf("Alpha", "Beta"), today(w))
    }

    @Test
    fun tapOutsideCloses() {
        val w = worker()
        w.added("Alpha")
        show(w)
        openRow("Alpha")
        rule.onNodeWithTag("list-end").performClick()
        rule.onNodeWithTag("open-todo").assertDoesNotExist()
        openRow("Alpha")
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onNodeWithTag("open-todo").assertDoesNotExist()
        rule.onNodeWithTag("list-title").assertIsDisplayed()
        rule.onNodeWithContentDescription("New to-do").assertIsDisplayed()
    }

    @Test
    fun typedRepeatShowsInTheCard() {
        val w = worker()
        val id = w.added("Water plants", "today")
        show(w)
        openRow("Water plants")
        // Monday 12 October: every monday starts today, so it stays in Today.
        rule.onNode(hasText("Today") and hasAnyAncestor(hasTestTag("open-todo"))).performClick()
        rule.onNodeWithTag("when-field").performTextInput("every monday")
        rule.onNodeWithText("Set").performClick()
        rule.waitForIdle()
        assertNotNull(w.core.detail(id, clock.now()).repeat)
        rule.onNodeWithTag("open-repeat").assertIsDisplayed()
    }

    @Test
    fun stopRepeating() {
        val w = worker()
        val id = w.added("Water plants", "today")
        w.core.setRepeat(id, "every 2 weeks", clock.now())
        show(w)
        openRow("Water plants")
        rule.onNodeWithTag("open-repeat").assert(hasText("Every 2 weeks", substring = true)).performClick()
        rule.onNodeWithText("Stop repeating").performClick()
        rule.waitForIdle()
        assertEquals(null, w.core.detail(id, clock.now()).repeat)

        rule.onNodeWithText("Repeat").performClick()
        rule.onNodeWithTag("repeat-field").performTextInput("every 3 days")
        rule.onNodeWithTag("repeat-meaning").assert(hasText("Every 3 days", substring = true))
        rule.onNodeWithText("Set").performClick()
        rule.waitForIdle()
        assertEquals("Every 3 days", w.core.detail(id, clock.now()).repeat)
    }

    @Test
    fun circleInTheCardCompletes() {
        val w = worker()
        val id = w.added("Alpha")
        show(w)
        openRow("Alpha")
        rule.onNodeWithContentDescription("Complete Alpha").performClick()
        rule.waitForIdle()
        assertTrue(w.core.detail(id, clock.now()).done)
        rule.onNodeWithContentDescription("Reopen Alpha").performClick()
        rule.waitForIdle()
        assertTrue(!w.core.detail(id, clock.now()).done)
    }

    @Test
    fun sigilBarShowsWhenEditingTitleAndHidesOnNotes() {
        val w = worker()
        w.core.addProject("Kitchen", null, clock.now())
        w.added("Alpha")
        show(w)
        openRow("Alpha")
        rule.onNodeWithTag("sigil-bar").assertDoesNotExist()
        rule.onNodeWithTag("open-title").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("sigil-bar").assertIsDisplayed()
        rule.onNodeWithTag("insert-project").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("+Kitchen").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("open-title").assert(hasText("+Kitchen", substring = true))
        rule.onNodeWithTag("open-notes").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("sigil-bar").assertDoesNotExist()
    }

    @Test
    fun notesLinksAndChooserPresetsWork() {
        val w = worker()
        val id = w.added("Alpha")
        w.core.setNotes(id, "Docs at https://example.com/guide.", clock.now())
        show(w)
        openRow("Alpha")
        rule.onNodeWithTag("open-links").assertIsDisplayed()
        rule.onNodeWithContentDescription("Open https://example.com/guide").assertIsDisplayed()

        rule.onNodeWithText("Deadline").performClick()
        rule.onNodeWithText("Tomorrow").performClick()
        rule.waitForIdle()
        assertNotNull(w.core.detail(id, clock.now()).deadline)

        rule.onNodeWithText("Repeat").performClick()
        rule.onNodeWithText("Weekdays").performClick()
        rule.waitForIdle()
        assertEquals("Weekdays", w.core.detail(id, clock.now()).repeat)
    }
}
