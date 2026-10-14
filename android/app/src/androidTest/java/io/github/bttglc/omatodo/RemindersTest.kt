package io.github.bttglc.omatodo

import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import android.Manifest
import android.app.NotificationManager
import android.os.Build
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import java.time.LocalDateTime
import java.util.regex.Pattern
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo

@RunWith(AndroidJUnit4::class)
class RemindersTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val context get() = Folders.context
    private val notifications get() = context.getSystemService(NotificationManager::class.java)

    @Before
    fun allowNotifications() {
        if (Build.VERSION.SDK_INT >= 33) {
            InstrumentationRegistry.getInstrumentation().uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    /** The app's own list (the one alarms read), with a to-do reminding at `time` today. */
    private fun remindAt(title: String, time: LocalDateTime): Long {
        val core = Core.get(context)
        val line = "$title today %02d:%02d".format(time.hour, time.minute)
        return (core.add(line, "inbox", true, moment()) as AddResult.Added).id
    }

    private fun posted(title: String, within: Long): android.app.Notification? {
        val until = System.currentTimeMillis() + within
        while (System.currentTimeMillis() < until) {
            notifications.activeNotifications.firstOrNull { it.notification.extras.getString("android.title") == title }?.let { return it.notification }
            Thread.sleep(500)
        }
        return null
    }

    /** A reminder at 9:00 after the spring clock change rings at 9:00, not an hour off. */
    @Test
    fun anAlarmAfterAClockChangeKeepsItsHour() {
        val rome = java.time.ZoneId.of("Europe/Rome")
        // Europe moves its clocks on 29 March 2026: 9:00 that day is 07:00 UTC (it was 08:00 the day before).
        assertEquals(java.time.Instant.parse("2026-03-29T07:00:00Z").toEpochMilli(), Reminders.alarmMs("2026-03-29T09:00", rome))
        assertEquals(java.time.Instant.parse("2026-03-28T08:00:00Z").toEpochMilli(), Reminders.alarmMs("2026-03-28T09:00", rome))
    }

    @Test
    fun reminderRingsAtItsTime() {
        val soon = LocalDateTime.now().plusMinutes(1)
        assumeTrue("not across midnight", soon.toLocalDate() == LocalDateTime.now().toLocalDate())
        val title = "Ring ${System.nanoTime()}"
        remindAt(title, soon)
        Reminders.schedule(context)
        assertNotNull("the alarm rang and posted it", posted(title, within = 100_000))
    }

    /** A reminder whose time passed while the phone was off rings when it starts again (late, as the computer would). */
    @Test
    fun missedWhileOffRingsAtStart() {
        val title = "Missed ${System.nanoTime()}"
        remindAt(title, LocalDateTime.now())
        Reminders.catchUp(context)
        assertNotNull("rang at start", posted(title, within = 5_000))
    }

    @Test
    fun doneFromTheNotification() {
        val title = "Done ${System.nanoTime()}"
        val id = remindAt(title, LocalDateTime.now())
        Reminders.ring(context, Core.get(context), moment())
        val notice = posted(title, within = 5_000) ?: error("not posted")
        val done = notice.actions.single { it.title == "Done" }
        done.actionIntent.send()
        val until = System.currentTimeMillis() + 10_000
        while (!Core.get(context).detail(id, moment()).done && System.currentTimeMillis() < until) Thread.sleep(200)
        assertTrue("Done completed it", Core.get(context).detail(id, moment()).done)
        assertTrue("and the notification went", posted(title, within = 2_000) == null)
    }

    @Test
    fun permissionAskedWithReason() {
        val dir = context.cacheDir.resolve("remind-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        val clock = Clock { Moment(1_791_788_400_000, 120) }
        core.add("Call mom today 18:00", "inbox", true, clock.now())
        val worker = CoreWorker(core, clock)
        val permission = object : NoticePermission {
            var asked = false
            override fun granted() = false
            override fun asked() = asked
            override fun markAsked() { asked = true }
        }
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.open("today")
        rule.setContent { OmatodoApp(worker, permission) }
        rule.waitForIdle()
        rule.onNodeWithText("reminder", substring = true).assertIsDisplayed()
        rule.onNodeWithText("Allow").performClick()
        // The system asks too, unless it was granted already.
        Folders.device.wait(Until.findObject(By.text(Pattern.compile("(?i)allow"))), 3_000)?.click()
        rule.waitForIdle()
        assertTrue(permission.asked)
        rule.onNodeWithText("reminder", substring = true).assertDoesNotExist()
    }

    /** Asking never interrupts typing: the next to-do's words go into its row, then omatodo asks. */
    @Test
    fun permissionWaitsUntilTypingIsDone() {
        val dir = context.cacheDir.resolve("remind-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        val clock = Clock { Moment(1_791_788_400_000, 120) }
        val worker = CoreWorker(core, clock)
        val permission = object : NoticePermission {
            var asked = false
            override fun granted() = false
            override fun asked() = asked
            override fun markAsked() { asked = true }
        }
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.open("inbox")
        rule.setContent { OmatodoApp(worker, permission) }
        rule.runOnIdle { worker.typing.value = Typing("inbox", uniffi.omatodo_ffi.Insert.End) }
        rule.waitForIdle()
        // The first reminder arrives while the next to-do is being typed.
        rule.onNode(androidx.compose.ui.test.hasSetTextAction()).performTextInput("Call mom today 18:00")
        rule.onNode(androidx.compose.ui.test.hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        rule.onNode(androidx.compose.ui.test.hasSetTextAction()).performTextInput("Dentist")
        rule.waitForIdle()
        rule.onNodeWithText("reminder", substring = true).assertDoesNotExist()
        rule.onNode(androidx.compose.ui.test.hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        assertTrue("Dentist was added", core.view("inbox", clock.now()).rows.any { it.title == "Dentist" })
        rule.runOnIdle { worker.typing.value = null }
        rule.waitForIdle()
        rule.onNodeWithText("reminder", substring = true).assertIsDisplayed()
    }
}
