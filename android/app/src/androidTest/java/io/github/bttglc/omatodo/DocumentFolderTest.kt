package io.github.bttglc.omatodo

import android.net.Uri
import android.provider.DocumentsContract
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.StorageException

@RunWith(AndroidJUnit4::class)
class DocumentFolderTest {
    private fun folder(path: String): Pair<Uri, DocumentFolder> {
        val tree = Folders.grant(path)
        return tree to DocumentFolder(Folders.context, tree)
    }

    @Test
    fun newFileAppearsWhole() {
        val (_, f) = folder("Sync/whole")
        f.write("omatodo-sync/devices/A/changes-000001.age", byteArrayOf(1, 2, 3))
        assertArrayEquals(byteArrayOf(1, 2, 3), f.read("omatodo-sync/devices/A/changes-000001.age"))
        assertEquals(listOf("changes-000001.age"), f.list("omatodo-sync/devices/A").map { it.name })
        assertTrue(f.isDir("omatodo-sync/devices"))
        assertTrue(f.list("omatodo-sync/devices").single().isDir)
    }

    /** Files say when they were written, so a device can tell a write cut off long ago. */
    @Test
    fun filesSayWhenTheyWereWritten() {
        val (_, f) = folder("Sync/times")
        val before = System.currentTimeMillis() - 60_000
        f.write("omatodo-sync/devices/A/changes-000001.age", byteArrayOf(1))
        val written = f.list("omatodo-sync/devices/A").single().modifiedMs ?: error("no time")
        assertTrue("written just now: $written", written in before..System.currentTimeMillis() + 60_000)
    }

    @Test
    fun replaceLeavesNoStrayNames() {
        val (tree, f) = folder("Sync/replace")
        f.write("omatodo-sync/devices/A/device.age", "old".toByteArray())
        f.write("omatodo-sync/devices/A/device.age", "new".toByteArray())
        assertEquals("new", String(f.read("omatodo-sync/devices/A/device.age")))
        assertEquals(listOf("device.age"), f.list("omatodo-sync/devices/A").map { it.name })
        // The evidence for the design: renaming onto an existing name doesn't replace it.
        f.write("omatodo-sync/probe/a", "a".toByteArray())
        f.write("omatodo-sync/probe/b", "b".toByteArray())
        val id = DocumentsContract.getTreeDocumentId(tree) + "/omatodo-sync/probe/b"
        val renamed = runCatching {
            DocumentsContract.renameDocument(Folders.context.contentResolver, DocumentsContract.buildDocumentUriUsingTree(tree, id), "a")
        }
        Log.i("omatodo", "renaming onto an existing name: $renamed; folder now ${f.list("omatodo-sync/probe").map { it.name }}")
    }

    @Test
    fun listsWhatSyncthingWrote() {
        val (_, f) = folder("Sync/shell")
        Folders.shell("mkdir -p /sdcard/Sync/shell/omatodo-sync")
        // Written by another app (the shell, as a sync app would): listed and read through the grant.
        Folders.shell("touch /sdcard/Sync/shell/omatodo-sync/from-the-sync-app.txt")
        assertTrue(f.list("omatodo-sync").any { it.name == "from-the-sync-app.txt" })
        assertEquals(0, f.read("omatodo-sync/from-the-sync-app.txt").size)
        try {
            f.read("omatodo-sync/missing.age")
            fail("a missing file is NotFound")
        } catch (e: StorageException.NotFound) {
        }
        f.remove("omatodo-sync/missing.age")
        assertTrue(f.list("omatodo-sync/nothing-here").isEmpty())
    }

    @Test
    fun refusesOtherProviders() {
        assertFalse(DocumentFolder.accepts(Uri.parse("content://com.example.cloud.documents/tree/x")))
        assertTrue(DocumentFolder.accepts(DocumentsContract.buildTreeDocumentUri(DocumentFolder.PHONE_STORAGE, "primary:Sync")))
    }

    @Test
    fun revokedFolderPauses() {
        val (tree, f) = folder("Sync/revoked")
        val dir = Folders.context.cacheDir.resolve("revoked-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", f, MemoryKeySafe())
        core.syncStart("correct horse battery", "Phone", moment())
        assertEquals(null, core.syncRound(moment()).problem)
        Folders.release(tree)
        val report = core.syncRound(moment())
        assertTrue("the round says so instead of failing: $report", report.problem?.contains("Folder not found") == true)
    }
}
