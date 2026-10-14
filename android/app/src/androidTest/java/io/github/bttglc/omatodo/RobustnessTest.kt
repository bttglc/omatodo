package io.github.bttglc.omatodo

import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class RobustnessTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private fun shown(text: String) = runCatching { rule.onNodeWithText(text).assertExists() }.isSuccess

    /** Today open, from home (after the choice on a fresh install). */
    private fun ready() {
        rule.runOnUiThread { Workers.get(Folders.context).home() }
        rule.waitUntil(10_000) { shown("Use omatodo on this phone") || shown("Inbox") }
        if (shown("Use omatodo on this phone")) rule.onNodeWithText("Use omatodo on this phone").performClick()
        rule.waitUntil(10_000) { shown("Inbox") }
        rule.onNodeWithTag("place-today").performClick()
        rule.waitUntil(10_000) { runCatching { rule.onNodeWithTag("list-title").assertExists() }.isSuccess }
        rule.onNodeWithContentDescription("New to-do").performClick()
        rule.waitUntil(10_000) { shown("Add to Today") }
    }

    @Test
    fun rotationAndRecreationKeepEverything() {
        // Today starts empty, whatever earlier runs (or a monkey) left there: its rows must fit.
        val core = Core.get(Folders.context)
        val left = core.view("today", moment()).rows.filter { it.kind == uniffi.omatodo_ffi.RowKind.TASK }.map { it.id }
        if (left.isNotEmpty()) core.trash(left, moment())
        ready()
        // Titles of this run only (to-dos from earlier runs may still be there).
        val run = System.currentTimeMillis() % 100_000
        val titles = (1..3).map { "Robust $run-$it" }
        for (title in titles) {
            rule.onNode(hasSetTextAction()).performTextInput(title)
            rule.onNode(hasSetTextAction()).performImeAction()
            rule.waitUntil(5_000) { shown(title) }
        }
        Folders.device.setOrientationLeft()
        rule.waitForIdle()
        rule.activityRule.scenario.recreate()
        rule.waitUntil(10_000) { shown(titles[2]) }
        Folders.device.setOrientationNatural()
        rule.waitUntil(10_000) { shown(titles[0]) && shown(titles[2]) }
        // Kept by id for the check after the monkey (it may edit titles, as a person may).
        val ids = core.view("today", moment()).rows.filter { it.title in titles }.map { it.id }
        robustIds.writeText(ids.joinToString(","))
    }

    private val robustIds get() = Folders.context.filesDir.resolve("robust-ids")

    /** After `adb shell monkey`: every to-do kept before it is still there (even if renamed or trashed). */
    @ScriptOnly
    @Test
    fun stillThereAfterMonkey() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("monkey") == "1")
        val core = Core.get(Folders.context)
        val ids = robustIds.readText().split(",").filter { it.isNotEmpty() }.map { it.toLong() }
        assertTrue("three to-dos were kept before the monkey: $ids", ids.size >= 3)
        val missing = ids.filter { id -> runCatching { core.detail(id, moment()) }.isFailure }
        assertTrue("to-dos gone after the monkey: $missing", missing.isEmpty())
    }
}
