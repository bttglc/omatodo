package io.github.bttglc.omatodo

import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class SmokeTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private fun shown(text: String) = runCatching { rule.onNodeWithText(text).assertExists() }.isSuccess

    /** A fresh install opens on the choice; using it alone shows home, and Today opens from it. */
    @Test
    fun opensAndShowsToday() {
        rule.runOnUiThread { Workers.get(Folders.context).home() }
        rule.waitUntil(10_000) { shown("Use omatodo on this phone") || shown("Inbox") }
        if (shown("Use omatodo on this phone")) rule.onNodeWithText("Use omatodo on this phone").performClick()
        rule.waitUntil(10_000) { shown("Inbox") }
        rule.onNodeWithTag("place-today").performClick()
        rule.waitUntil(10_000) { runCatching { rule.onNodeWithTag("list-title").assertExists() }.isSuccess }
    }
}
