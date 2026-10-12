package io.github.bttglc.omagtd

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
import uniffi.omagtd_ffi.Omagtd
import uniffi.omagtd_ffi.StorageException

@RunWith(AndroidJUnit4::class)
class DocumentFolderTest {
    private fun folder(path: String): Pair<Uri, DocumentFolder> {
        val tree = Folders.grant(path)
        return tree to DocumentFolder(Folders.context, tree)
    }

    @Test
    fun newFileAppearsWhole() {
        val (_, f) = folder("Sync/whole")
        f.write("omagtd-sync/devices/A/changes-000001.age", byteArrayOf(1, 2, 3))
        assertArrayEquals(byteArrayOf(1, 2, 3), f.read("omagtd-sync/devices/A/changes-000001.age"))
        assertEquals(listOf("changes-000001.age"), f.list("omagtd-sync/devices/A").map { it.name })
        assertTrue(f.isDir("omagtd-sync/devices"))
        assertTrue(f.list("omagtd-sync/devices").single().isDir)
    }

    /** Files say when they were written, so a device can tell a write cut off long ago. */
    @Test
    fun filesSayWhenTheyWereWritten() {
        val (_, f) = folder("Sync/times")
        val before = System.currentTimeMillis() - 60_000
        f.write("omagtd-sync/devices/A/changes-000001.age", byteArrayOf(1))
        val written = f.list("omagtd-sync/devices/A").single().modifiedMs ?: error("no time")
        assertTrue("written just now: $written", written in before..System.currentTimeMillis() + 60_000)
    }

    @Test
    fun replaceLeavesNoStrayNames() {
        val (tree, f) = folder("Sync/replace")
        f.write("omagtd-sync/devices/A/device.age", "old".toByteArray())
        f.write("omagtd-sync/devices/A/device.age", "new".toByteArray())
        assertEquals("new", String(f.read("omagtd-sync/devices/A/device.age")))
        assertEquals(listOf("device.age"), f.list("omagtd-sync/devices/A").map { it.name })
        // The evidence for the design: renaming onto an existing name doesn't replace it.
        f.write("omagtd-sync/probe/a", "a".toByteArray())
        f.write("omagtd-sync/probe/b", "b".toByteArray())
        val id = DocumentsContract.getTreeDocumentId(tree) + "/omagtd-sync/probe/b"
        val renamed = runCatching {
            DocumentsContract.renameDocument(Folders.context.contentResolver, DocumentsContract.buildDocumentUriUsingTree(tree, id), "a")
        }
        Log.i("omagtd", "renaming onto an existing name: $renamed; folder now ${f.list("omagtd-sync/probe").map { it.name }}")
    }

    @Test
    fun listsWhatSyncthingWrote() {
        val (_, f) = folder("Sync/shell")
        Folders.shell("mkdir -p /sdcard/Sync/shell/omagtd-sync")
        // Written by another app (the shell, as a sync app would): listed and read through the grant.
        Folders.shell("touch /sdcard/Sync/shell/omagtd-sync/from-the-sync-app.txt")
        assertTrue(f.list("omagtd-sync").any { it.name == "from-the-sync-app.txt" })
        assertEquals(0, f.read("omagtd-sync/from-the-sync-app.txt").size)
        try {
            f.read("omagtd-sync/missing.age")
            fail("a missing file is NotFound")
        } catch (e: StorageException.NotFound) {
        }
        f.remove("omagtd-sync/missing.age")
        assertTrue(f.list("omagtd-sync/nothing-here").isEmpty())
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
        val core = Omagtd.open(dir.resolve("omagtd.db").path, dir.path, "fingerprint", f, MemoryKeySafe())
        core.syncStart("correct horse battery", "Phone", moment())
        assertEquals(null, core.syncRound(moment()).problem)
        Folders.release(tree)
        val report = core.syncRound(moment())
        assertTrue("the round says so instead of failing: $report", report.problem?.contains("Folder not found") == true)
    }
}
