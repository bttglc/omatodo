package io.github.bttglc.omatodo

import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyChild
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.DayOrder
import uniffi.omatodo_ffi.LogbookChoice
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.PhoneSettings

@RunWith(AndroidJUnit4::class)
class SettingsTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun settingsChangeLogbookAndNotices() {
        val dir = Folders.context.cacheDir.resolve("settings-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        val w = CoreWorker(core, Clock { Moment(1_791_788_400_000, 120) })
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = w.isIdle
        })
        w.home()
        rule.setContent { OmatodoApp(w) }
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Settings").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("settings").assertIsDisplayed()

        rule.onNodeWithText("At the end of the day").performClick()
        rule.onNodeWithText("DD-MM-YYYY").performClick()
        rule.onNodeWithText("Reminders").performClick()
        rule.onNodeWithText("Deadline notice at", substring = true).performClick()
        rule.onNodeWithTag("time-field").performTextReplacement("08:30")
        rule.onNodeWithText("Set").performClick()
        rule.waitForIdle()
        assertEquals(
            PhoneSettings(LogbookChoice.DAILY, DayOrder.DAY_MONTH_YEAR, reminders = false, deadlines = true, deadlineTime = "08:30"),
            core.settings(),
        )
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onNodeWithTag("home").assertIsDisplayed()
    }

    @Test
    fun remindersIsASwitch() {
        val dir = Folders.context.cacheDir.resolve("settings-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        val w = CoreWorker(core, Clock { Moment(1_791_788_400_000, 120) })
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = w.isIdle
        })
        w.home()
        rule.setContent { OmatodoApp(w) }
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Settings").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Reminders").assertIsOn().performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Reminders").assertIsOff()
    }

    @Test
    fun anOpenSettingsScreenSurvivesRotationAndALightDarkSwitch() {
        val dir = Folders.context.cacheDir.resolve("settings-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        val w = CoreWorker(core, Clock { Moment(1_791_788_400_000, 120) })
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = w.isIdle
        })
        w.home()
        // Both recreate the activity: what is open comes back from its saved state.
        val restoring = androidx.compose.ui.test.junit4.StateRestorationTester(rule)
        restoring.setContent { OmatodoApp(w) }
        rule.waitForIdle()
        for ((item, tag) in listOf("Settings" to "settings", "Theme" to "theme", "Sync" to "sync")) {
            rule.onNodeWithContentDescription("Menu").performClick()
            rule.onNodeWithText(item).performClick()
            rule.waitForIdle()
            restoring.emulateSavedInstanceStateRestore()
            rule.waitForIdle()
            rule.onNodeWithTag(tag).assertIsDisplayed()
            rule.onNodeWithContentDescription("Back").performClick()
            rule.waitForIdle()
        }
    }
}
