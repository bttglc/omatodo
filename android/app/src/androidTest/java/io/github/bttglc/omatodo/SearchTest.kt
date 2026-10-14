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
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo

@RunWith(AndroidJUnit4::class)
class SearchTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val clock = Clock { Moment(1_791_788_400_000, 120) }

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("search-${System.nanoTime()}").apply { mkdirs() }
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

    private fun CoreWorker.added(line: String, place: String = "today"): Long = (core.add(line, place, true, clock.now()) as AddResult.Added).id

    private fun result(label: String) = rule.onNode(hasText(label) and hasAnyAncestor(hasTestTag("search-results")))

    private fun search(text: String) {
        rule.onNodeWithTag("search-field").performTextInput(text)
        rule.waitForIdle()
    }

    @Test
    fun pullDownSearches() {
        val w = worker()
        w.added("Alpha")
        show(w)
        rule.onNodeWithTag("list").performTouchInput { swipeDown() }
        rule.waitForIdle()
        rule.onNodeWithTag("search-field").assertIsDisplayed()
        search("alp")
        result("Alpha").assertIsDisplayed()
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onNodeWithTag("search-field").assertDoesNotExist()

        rule.onNodeWithContentDescription("Back").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("home").performTouchInput { swipeDown() }
        rule.waitForIdle()
        rule.onNodeWithTag("search-field").assertIsDisplayed()
    }

    @Test
    fun searchFurtherFindsNotes() {
        val w = worker()
        val id = w.added("Alpha")
        w.core.setNotes(id, "remember the passport", clock.now())
        show(w)
        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Search").performClick()
        search("passport")
        result("Alpha").assertDoesNotExist()
        rule.onNodeWithText("Search further", substring = true).performClick()
        rule.waitForIdle()
        result("Alpha").assertIsDisplayed()
    }

    @Test
    fun tapResultOpensIt() {
        val w = worker()
        w.added("Alpha #errands")
        w.added("Idea", "inbox")
        w.added("Call")
        show(w)
        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Search").performClick()
        search("errands")
        result("#errands").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("tag-filter").assert(hasText("#errands", substring = true))
        rule.onNodeWithText("Alpha").assertIsDisplayed()
        rule.onNodeWithText("Call").assertDoesNotExist()
        rule.onNodeWithContentDescription("Show every tag").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Call").assertIsDisplayed()

        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Search").performClick()
        search("idea")
        result("Idea").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("list-title").assert(hasText("Inbox"))
        rule.onNodeWithTag("open-todo").assertIsDisplayed()
    }

    @Test
    fun promptIsShown() {
        val w = worker()
        show(w)
        rule.onNodeWithContentDescription("List menu").performClick()
        rule.onNodeWithText("Search").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("›", substring = true, useUnmergedTree = true).assertExists()
    }
}
