package io.github.bttglc.omagtd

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
import androidx.compose.ui.test.performImeAction
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omagtd_ffi.RowKind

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
        rule.onNodeWithTag("list-title").assert(hasText("Inbox"))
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
        val (header, lines) = TodayWidget.lines(core, moment())
        assertTrue(header, header.startsWith("Today"))
        assertTrue(lines.toString(), title in lines)
        val providers = AppWidgetManager.getInstance(context).getInstalledProvidersForPackage(context.packageName, null)
        assertTrue("the widget is offered", providers.any { it.provider.className == TodayWidget::class.java.name })
        launch(TodayWidget.openToday(context))
        rule.onNodeWithTag("list-title").assert(hasText("Today"))
    }
}
