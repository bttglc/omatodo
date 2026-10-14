package io.github.bttglc.omatodo

import android.content.Intent
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.ExportFormat

@RunWith(AndroidJUnit4::class)
class ShareTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val context get() = Folders.context

    /** The file a share-sheet intent carries, read back through its content URI. */
    private fun carried(chooser: Intent): Pair<Intent, ByteArray> {
        assertEquals(Intent.ACTION_CHOOSER, chooser.action)
        @Suppress("DEPRECATION")
        val send = chooser.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: error("no intent")
        assertEquals(Intent.ACTION_SEND, send.action)
        @Suppress("DEPRECATION")
        val uri = send.getParcelableExtra<Uri>(Intent.EXTRA_STREAM) ?: error("no file")
        assertEquals("content", uri.scheme)
        return send to (context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: error("unreadable"))
    }

    @Test
    fun exportOffersTheShareSheet() {
        val core = Core.get(context)
        core.add("Exported ${System.nanoTime()}", "inbox", true, moment())
        val worker = CoreWorker(core)
        var shared: Intent? = null
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.home()
        rule.setContent { OmatodoApp(worker, share = { shared = it }) }
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Menu").performClick()
        rule.onNodeWithText("Export").performClick()
        rule.onNodeWithText("Markdown").performClick()
        rule.waitForIdle()
        val (send, bytes) = carried(shared ?: error("nothing shared"))
        assertEquals("text/markdown", send.type)
        assertEquals(core.export(ExportFormat.MARKDOWN, moment()), String(bytes))
    }

    @Test
    fun backupIsAWholeDatabase() {
        val (send, bytes) = carried(Share.backup(context, Core.get(context), moment()))
        assertTrue(send.type!!.contains("sqlite"))
        assertTrue("a SQLite database", String(bytes.copyOf(15)) == "SQLite format 3")
    }
}
