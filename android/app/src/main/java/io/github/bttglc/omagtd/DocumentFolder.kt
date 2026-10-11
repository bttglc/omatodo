package io.github.bttglc.omagtd

import android.content.Context
import android.net.Uri
import uniffi.omagtd_ffi.FolderEntry
import uniffi.omagtd_ffi.FolderStorage

/** The sync folder the person picked (not written yet: its tests come first). */
class DocumentFolder(context: Context, private val tree: Uri) : FolderStorage {
    override fun list(dir: String): List<FolderEntry> = TODO()
    override fun read(path: String): ByteArray = TODO()
    override fun write(path: String, bytes: ByteArray): Unit = TODO()
    override fun makeDir(dir: String): Unit = TODO()
    override fun remove(path: String): Unit = TODO()
    override fun removeDir(dir: String): Unit = TODO()
    override fun isDir(path: String): Boolean = TODO()

    companion object {
        const val PHONE_STORAGE = "com.android.externalstorage.documents"
        const val REFUSED = "Pick a folder on this phone's storage that your sync app keeps"

        fun accepts(tree: Uri): Boolean = TODO()
    }
}
