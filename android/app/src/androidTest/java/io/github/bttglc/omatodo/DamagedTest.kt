package io.github.bttglc.omatodo

import android.content.Intent
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import androidx.compose.ui.test.performSemanticsAction
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.Omatodo

@RunWith(AndroidJUnit4::class)
class DamagedTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val context get() = Folders.context

    /** A database file that isn't one. */
    private fun damaged(): java.io.File {
        val dir = context.cacheDir.resolve("damaged-${System.nanoTime()}").apply { mkdirs() }
        return dir.resolve("omatodo.db").apply { writeBytes(ByteArray(4096) { 7 }) }
    }

    private fun opening(db: java.io.File) = runCatching { Omatodo.open(db.path, db.parent!!, "fingerprint", NoFolder, MemoryKeySafe()) }

    @Test
    fun aDamagedDatabaseSaysSo() {
        val db = damaged()
        val reason = opening(db).exceptionOrNull()?.message ?: error("it opened")
        var startedOver = false
        var shared = false
        rule.setContent { DamagedScreen(reason, onShare = { shared = true }, onStartOver = { startedOver = true }) }
        rule.onNodeWithText("omatodo can't open its list", substring = true).assertIsDisplayed()
        rule.onNodeWithText("Share the damaged file").performClick()
        assertTrue(shared)
        rule.onNodeWithText("Start with an empty list").performClick()
        assertFalse("asks first", startedOver)
        rule.onNodeWithText("Start over").performClick()
        assertTrue(startedOver)
    }

    @Test
    fun drawnInTheTheme() {
        rule.setContent { DamagedApp("disk image is malformed", onShare = {}, onStartOver = {}) }
        val results = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        rule.onNodeWithText("omatodo can't open its list", substring = true)
            .performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult) { it(results) }
        assertEquals(MonoFamily, results.single().layoutInput.style.fontFamily)
    }

    @Test
    fun startingOverKeepsTheDamagedFile() {
        val db = damaged()
        val bytes = db.readBytes()
        val kept = Damage.setAside(context, db)
        assertFalse(db.exists())
        assertArrayEquals("kept as it was", bytes, kept.readBytes())
        assertTrue("an empty list opens", opening(db).isSuccess)

        val share = Damage.share(context, kept)
        @Suppress("DEPRECATION")
        val send = share.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: error("no intent")
        @Suppress("DEPRECATION")
        val uri = send.getParcelableExtra<Uri>(Intent.EXTRA_STREAM) ?: error("no file")
        assertEquals(bytes.size, context.contentResolver.openInputStream(uri)!!.use { it.readBytes() }.size)
    }

    /** The latest changes may still be in the write-ahead log: it goes along with the file. */
    @Test
    fun sharingTakesTheLogAlong() {
        val db = damaged()
        val kept = Damage.setAside(context, db)
        java.io.File(kept.path + "-wal").writeBytes(ByteArray(64) { 7 })
        val share = Damage.share(context, kept)
        @Suppress("DEPRECATION")
        val send = share.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: error("no intent")
        assertEquals(Intent.ACTION_SEND_MULTIPLE, send.action)
        @Suppress("DEPRECATION")
        val uris = send.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM) ?: error("no files")
        assertEquals(2, uris.size)
    }
}
