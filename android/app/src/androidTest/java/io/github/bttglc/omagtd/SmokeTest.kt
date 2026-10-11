package io.github.bttglc.omagtd

import androidx.compose.ui.test.junit4.createAndroidComposeRule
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

    /** A fresh install opens on the choice; using it alone shows Today with its capture bar. */
    @Test
    fun opensAndShowsToday() {
        rule.waitUntil(10_000) { shown("Use omagtd on this phone") || shown("Add to Today") }
        if (shown("Use omagtd on this phone")) rule.onNodeWithText("Use omagtd on this phone").performClick()
        rule.waitUntil(10_000) { shown("Add to Today") }
    }
}
