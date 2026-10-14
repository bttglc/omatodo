package io.github.bttglc.omatodo

import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyChild
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.hasTestTag
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import uniffi.omatodo_ffi.PaletteChoice
import androidx.compose.ui.test.isDialog
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo

@RunWith(AndroidJUnit4::class)
class HomeTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val clock = Clock { Moment(1_791_788_400_000, 120) }

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("home-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, clock)
    }

    private fun showHome(worker: CoreWorker) {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.home()
        rule.setContent { OmatodoApp(worker) }
        rule.waitForIdle()
    }

    private fun CoreWorker.added(line: String, place: String): Long =
        (core.add(line, place, true, clock.now()) as AddResult.Added).id

    @Test
    fun homeListsEverythingWithCounts() {
        val w = worker()
        w.added("Idea", "inbox")
        w.added("Call mom", "today")
        val first = w.added("Book flights +Holiday", "inbox")
        w.added("Pack +Holiday", "inbox")
        w.core.setDone(first, true, false, clock.now())
        showHome(w)
        rule.onNodeWithTag("home").assertIsDisplayed()
        rule.onNodeWithTag("place-inbox").assert(hasText("Inbox")).assert(hasText("1"))
        rule.onNodeWithTag("place-today").assert(hasText("Today"))
        for (list in listOf("upcoming", "anytime", "someday", "logbook", "trash")) {
            rule.onNodeWithTag("home").performScrollToNode(hasTestTag("place-$list"))
            rule.onNodeWithTag("place-$list").assertIsDisplayed()
        }
        rule.onNodeWithTag("home").performScrollToNode(hasText("Holiday"))
        rule.onNode(hasContentDescription("1 of 2 done")).assertIsDisplayed()
    }

    @Test
    fun tapOpensAndBackReturns() {
        val w = worker()
        w.added("Idea", "inbox")
        showHome(w)
        rule.onNodeWithTag("place-inbox").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("list-title").assert(hasText("Inbox"))
        rule.onNodeWithText("Idea").assertIsDisplayed()
        rule.onNodeWithContentDescription("Back").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("home").assertIsDisplayed()

        rule.onNodeWithTag("place-inbox").performClick()
        rule.waitForIdle()
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onNodeWithTag("home").assertIsDisplayed()
    }

    @Test
    fun settingsFromHome() {
        val w = worker()
        showHome(w)
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Sync").assertIsDisplayed()
        rule.onNodeWithText("Theme").assertIsDisplayed().performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("theme").assertIsDisplayed()
        rule.onNodeWithText("Follow the computer").assertIsDisplayed()
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onNodeWithTag("home").assertIsDisplayed()

        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Sync").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Sync is off: your to-dos stay on this phone.").assertIsDisplayed()
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onNodeWithTag("home").assertIsDisplayed()
    }

    @Test
    fun chooseAPalette() {
        var chosen: String? = "unset"
        rule.setContent { PaletteList(listOf("e2e-dusk", "nord"), PaletteChoice.One("nord"), onClose = {}, onChoose = { chosen = it }) }
        rule.onNode(hasTestTag("radio-chosen") and hasAnyAncestor(hasAnyChild(hasText("nord"))), useUnmergedTree = true).assertExists()
        rule.onNodeWithText("e2e-dusk").performClick()
        assertEquals("e2e-dusk", chosen)
        rule.onNodeWithText("Follow the computer").performClick()
        assertEquals(null, chosen)
    }

    @Test
    fun choosePair() {
        var choice by mutableStateOf<PaletteChoice>(PaletteChoice.Follow)
        var side: Pair<Boolean, String>? = null
        rule.setContent {
            PaletteList(
                listOf("catppuccin-latte", "nord", "tokyo-night"), choice, onClose = {}, onChoose = {},
                onPair = { choice = PaletteChoice.Pair("catppuccin-latte", "tokyo-night") },
                onPairSide = { light, name -> side = light to name },
            )
        }
        rule.onNodeWithText("Light and dark with the phone").performClick()
        rule.onNode(hasText("catppuccin-latte") and hasAnyAncestor(hasTestTag("pair-light")), useUnmergedTree = true).assertIsDisplayed()
        rule.onNodeWithTag("pair-dark").performClick()
        rule.onNode(hasText("nord") and hasAnyAncestor(isDialog())).performClick()
        assertEquals(false to "nord", side)
    }

    @Test
    fun listsCarryTheirGlyphs() {
        val w = worker()
        showHome(w)
        rule.onNode(hasTestTag("glyph-today") and hasAnyAncestor(hasTestTag("place-today")), useUnmergedTree = true).assertExists()
        rule.onNode(hasTestTag("glyph-inbox") and hasAnyAncestor(hasTestTag("place-inbox")), useUnmergedTree = true).assertExists()
    }
}
