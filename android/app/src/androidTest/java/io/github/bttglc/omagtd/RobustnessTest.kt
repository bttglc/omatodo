package io.github.bttglc.omagtd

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
        rule.waitUntil(10_000) { shown("Use omagtd on this phone") || shown("Inbox") }
        if (shown("Use omagtd on this phone")) rule.onNodeWithText("Use omagtd on this phone").performClick()
        rule.waitUntil(10_000) { shown("Inbox") }
        rule.onNodeWithTag("place-today").performClick()
        rule.waitUntil(10_000) { runCatching { rule.onNodeWithTag("list-title").assertExists() }.isSuccess }
        rule.onNodeWithContentDescription("New to-do").performClick()
        rule.waitUntil(10_000) { shown("Add to Today") }
    }

    /** Every to-do title in every list (projects and areas included). */
    private fun everything(): Set<String> {
        val core = Core.get(Folders.context)
        return core.places(moment()).flatMap { core.view(it.id, moment()).rows }.filter { it.id != 0L }.map { it.title }.toSet()
    }

    @Test
    fun rotationAndRecreationKeepEverything() {
        ready()
        for (n in 1..3) {
            rule.onNode(hasSetTextAction()).performTextInput("Robust $n")
            rule.onNode(hasSetTextAction()).performImeAction()
            rule.waitUntil(5_000) { shown("Robust $n") }
        }
        Folders.device.setOrientationLeft()
        rule.waitForIdle()
        rule.activityRule.scenario.recreate()
        rule.waitUntil(10_000) { shown("Robust 3") }
        Folders.device.setOrientationNatural()
        rule.waitUntil(10_000) { shown("Robust 1") && shown("Robust 3") }
    }

    /** After `adb shell monkey` (tools: Task 10): nothing it did removed a to-do. */
    @ScriptOnly
    @Test
    fun stillThereAfterMonkey() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("monkey") == "1")
        val all = everything()
        assertTrue("the to-dos added before the monkey: $all", (1..3).all { "Robust $it" in all })
    }
}
