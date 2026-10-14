package io.github.bttglc.omatodo

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo

@RunWith(AndroidJUnit4::class)
class ChecklistTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val clock = Clock { Moment(1_791_788_400_000, 120) }

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("checklist-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, clock)
    }

    /** A to-do in the Inbox with these items, shown opened. */
    private fun opened(vararg items: String): Pair<CoreWorker, Long> {
        val w = worker()
        val id = (w.core.add("Pack", "inbox", true, clock.now()) as AddResult.Added).id
        items.forEach { w.core.addCheck(id, it, null, clock.now()) }
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = w.isIdle
        })
        w.open("inbox")
        rule.setContent { OmatodoApp(w) }
        rule.waitForIdle()
        rule.onNodeWithText("Pack").performClick()
        rule.waitForIdle()
        return w to id
    }

    private fun CoreWorker.items(id: Long) = core.detail(id, clock.now()).checklist.map { it.title to it.done }

    private fun idOf(w: CoreWorker, id: Long, title: String) = w.core.detail(id, clock.now()).checklist.first { it.title == title }.id

    @Test
    fun addTickAndRenameItems() {
        val (w, id) = opened()
        rule.onNodeWithText("Checklist").performClick()
        for (item in listOf("Passport", "Charger")) {
            rule.onNodeWithTag("new-check").performTextInput(item)
            rule.onNodeWithTag("new-check").performImeAction()
            rule.waitForIdle()
        }
        assertEquals(listOf("Passport" to false, "Charger" to false), w.items(id))
        rule.onNodeWithContentDescription("Tick Passport").performClick()
        rule.waitForIdle()
        val charger = idOf(w, id, "Charger")
        rule.onNodeWithTag("check-$charger").performTextReplacement("Cable")
        rule.onNodeWithTag("check-$charger").performImeAction()
        rule.waitForIdle()
        assertEquals(listOf("Passport" to true, "Cable" to false), w.items(id))
    }

    @Test
    fun swipeAwayAnItem() {
        val (w, id) = opened("Socks", "Charger", "Passport")
        rule.onNodeWithTag("check-row-${idOf(w, id, "Socks")}").performTouchInput { swipeLeft() }
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Remove Charger").performClick()
        rule.waitForIdle()
        assertEquals(listOf("Passport" to false), w.items(id))
    }

    @Test
    fun dragReordersItems() {
        val (w, id) = opened("Alpha", "Beta", "Gamma")
        val handle = rule.onNodeWithContentDescription("Move Gamma")
        val from = handle.fetchSemanticsNode().boundsInRoot
        val alphaTop = rule.onNodeWithTag("check-row-${idOf(w, id, "Alpha")}").fetchSemanticsNode().boundsInRoot.top
        handle.performTouchInput {
            down(center)
            val end = androidx.compose.ui.geometry.Offset(center.x, alphaTop + 4f - from.top)
            repeat(12) { step -> moveTo(center + (end - center) * ((step + 1) / 12f)) }
            up()
        }
        rule.waitForIdle()
        assertEquals(listOf("Gamma", "Alpha", "Beta"), w.items(id).map { it.first })
    }
}
