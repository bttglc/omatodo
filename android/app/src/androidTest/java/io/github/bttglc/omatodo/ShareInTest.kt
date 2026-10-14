package io.github.bttglc.omatodo

import android.appwidget.AppWidgetManager
import android.content.Intent
import android.content.pm.ShortcutManager
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import androidx.compose.ui.graphics.toArgb
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.RowKind

@RunWith(AndroidJUnit4::class)
class ShareInTest {
    @get:Rule
    val rule = createEmptyComposeRule()

    private val context get() = Folders.context
    private val core get() = Core.get(context)

    private fun inbox() = core.view("inbox", moment()).rows.filter { it.kind == RowKind.TASK }.map { it.title }

    @Before
    fun setUp() {
        rule.runOnUiThread { Workers.get(context).markSetUp() }
    }

    private fun launch(intent: Intent) {
        ActivityScenario.launch<MainActivity>(intent.setClass(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        rule.waitUntil(10_000) { runCatching { rule.onNodeWithTag("list-title").assertExists() }.isSuccess }
    }

    @Test
    fun sharedTextOpensATypedRow() {
        val title = "Shared ${System.nanoTime()}"
        launch(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "$title\ntomorrow"))
        rule.waitUntil(5_000) { runCatching { rule.onNodeWithTag("list-title").assert(hasText("Inbox")) }.isSuccess }
        rule.waitUntil(5_000) { runCatching { rule.onNode(hasSetTextAction() and hasText("$title tomorrow")).assertExists() }.isSuccess }
        assertFalse("nothing added unseen", inbox().contains(title))
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.waitForIdle()
        assertTrue(core.view("upcoming", moment()).rows.any { it.title == title })
    }

    @Test
    fun shortcutOpensANewToDo() {
        val shortcuts = context.getSystemService(ShortcutManager::class.java).manifestShortcuts
        val shortcut = shortcuts.single { it.id == "new" }
        assertEquals("New to-do", shortcut.shortLabel)
        launch(shortcut.intent!!)
        rule.onNodeWithText("Add to Inbox").assertIsDisplayed()
    }

    @Test
    fun widgetListsToday() {
        val title = "Widget ${System.nanoTime()}"
        core.add(title, "today", true, moment())
        val (header, lines) = TodayWidget.text(core.view("today", moment()), colorsFrom(null, dark = true))
        assertTrue(header.toString(), header.contains("Today"))
        assertTrue(lines.toString(), title in lines.toString())
        val providers = AppWidgetManager.getInstance(context).getInstalledProvidersForPackage(context.packageName, null)
        assertTrue("the widget is offered", providers.any { it.provider.className == TodayWidget::class.java.name })
        launch(TodayWidget.openToday(context))
        rule.onNodeWithTag("list-title").assert(hasText("Today"))
    }

    @Test
    fun widgetDrawsTheTerminalsAsciiGlyphs() {
        val title = "Glyphs ${System.nanoTime()}"
        core.add(title, "today", true, moment())
        val colors = colorsFrom(null, dark = true)
        val (header, lines) = TodayWidget.text(core.view("today", moment()), colors)
        // A home screen draws a widget in its own fonts: the terminal's ASCII forms, not the Nerd glyphs.
        assertTrue(header.toString(), header.startsWith("*  Today"))
        val star = (header as android.text.Spanned).getSpans(0, 1, android.text.style.ForegroundColorSpan::class.java).single()
        assertEquals(colors.yellow.toArgb(), star.foregroundColor)
        assertTrue(lines.toString(), "[ ] $title" in lines.toString())
    }

    /** A project's reminder: Done opens the project and asks there (it has open to-dos). */
    @Test
    fun doneOnAProjectsReminderAsksInTheApp() {
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().uiAutomation
                .grantRuntimePermission(context.packageName, android.Manifest.permission.POST_NOTIFICATIONS)
        }
        val now = java.time.LocalDateTime.now()
        val title = "Project ${System.nanoTime()}"
        val project = core.addProject(title, null, moment())
        core.insert("Still open", "project:$project", uniffi.omatodo_ffi.Insert.End, null, null, moment())
        core.setWhen(listOf(project), "today %02d:%02d".format(now.hour, now.minute), moment())
        Reminders.ring(context, core, moment())
        val notifications = context.getSystemService(android.app.NotificationManager::class.java)
        // Posting reaches the system a moment later.
        var posted: android.app.Notification? = null
        val until = System.currentTimeMillis() + 5_000
        while (posted == null && System.currentTimeMillis() < until) {
            posted = notifications.activeNotifications.firstOrNull { it.notification.extras.getString("android.title") == title }?.notification
            if (posted == null) Thread.sleep(200)
        }
        posted ?: error("not posted")
        val done = posted.actions.single { it.title == "Done" }.actionIntent
        assertTrue("Done opens omatodo for a project", done.isActivity)
        context.startActivity(MainActivity.closeProject(context, project).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        rule.waitUntil(10_000) { runCatching { rule.onNodeWithTag("list-title").assert(hasText(title)) }.isSuccess }
        rule.onNodeWithText("Complete \"$title\"", substring = true).assertIsDisplayed()
        rule.onNodeWithText("Complete all").performClick()
        rule.waitForIdle()
        assertTrue(core.detail(project, moment()).done)
    }

    /** Starts omatodo and waits until it shows something (home or a list). */
    private fun launchAnywhere(intent: Intent) {
        ActivityScenario.launch<MainActivity>(intent.setClass(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        rule.waitUntil(10_000) {
            listOf("list-title", "home").any { tag -> runCatching { rule.onNodeWithTag(tag).assertExists() }.isSuccess }
        }
    }

    /** Another app can't complete anything: the action sent straight to omatodo is ignored. */
    @Test
    fun anotherAppCantCompleteAProject() {
        val title = "Outside ${System.nanoTime()}"
        val project = core.addProject(title, null, moment())
        launchAnywhere(Intent(MainActivity.CLOSE_PROJECT).putExtra(MainActivity.ID, project))
        rule.waitForIdle()
        Thread.sleep(1_000)
        assertFalse("still open", core.detail(project, moment()).done)
        val milk = core.add("Milk ${System.nanoTime()}", "inbox", true, moment())
        val id = (milk as uniffi.omatodo_ffi.AddResult.Added).id
        launchAnywhere(Intent(MainActivity.CLOSE_PROJECT).putExtra(MainActivity.ID, id))
        rule.waitForIdle()
        Thread.sleep(1_000)
        assertFalse("a to-do neither", core.detail(id, moment()).done)
    }
}
