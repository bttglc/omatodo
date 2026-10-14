package io.github.bttglc.omatodo

import android.content.Context
import android.database.Cursor
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.FileNotFoundException
import java.io.FileOutputStream
import uniffi.omatodo_ffi.FolderEntry
import uniffi.omatodo_ffi.FolderStorage
import uniffi.omatodo_ffi.StorageException

/**
 * The sync folder the person picked, reached through Android's document API (no storage
 * permission: only this folder). Only the phone's own storage is accepted: its documents are files,
 * named by their path, and renaming one is atomic, so a new file appears whole.
 */
class DocumentFolder(context: Context, private val tree: Uri) : FolderStorage {
    private val resolver = context.contentResolver
    private val root: String = DocumentsContract.getTreeDocumentId(tree)

    init {
        require(accepts(tree)) { REFUSED }
    }

    private fun id(path: String): String = if (path.isEmpty()) root else "$root/${path.trim('/')}"

    private fun uri(path: String): Uri = DocumentsContract.buildDocumentUriUsingTree(tree, id(path))

    private fun parentOf(path: String): String = path.trim('/').substringBeforeLast('/', "")

    private fun nameOf(path: String): String = path.trim('/').substringAfterLast('/')

    /** The document API reports a missing file in several ways (often wrapped): all are NotFound. */
    private fun missing(e: Throwable): Boolean = generateSequence(e) { it.cause }.any { it is FileNotFoundException }

    private inline fun <T> io(block: () -> T): T = try {
        block()
    } catch (e: StorageException) {
        throw e
    } catch (e: Exception) {
        if (missing(e)) throw StorageException.NotFound()
        throw StorageException.Failed(e.message ?: e.javaClass.simpleName)
    }

    private fun query(uri: Uri, vararg columns: String): Cursor? = try {
        resolver.query(uri, columns, null, null, null)
    } catch (e: Exception) {
        null
    }

    private fun mime(path: String): String? = query(uri(path), Document.COLUMN_MIME_TYPE)?.use { if (it.moveToFirst()) it.getString(0) else null }

    override fun list(dir: String): List<FolderEntry> = io {
        if (mime(dir) != Document.MIME_TYPE_DIR) return@io emptyList()
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id(dir))
        query(children, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_LAST_MODIFIED)?.use { cursor ->
            buildList {
                while (cursor.moveToNext()) {
                    val modified = if (cursor.isNull(2)) null else cursor.getLong(2).takeIf { it > 0 }
                    add(FolderEntry(cursor.getString(0), cursor.getString(1) == Document.MIME_TYPE_DIR, modified))
                }
            }
        } ?: emptyList()
    }

    override fun read(path: String): ByteArray = io {
        if (mime(path) == null) throw StorageException.NotFound()
        resolver.openInputStream(uri(path))?.use { it.readBytes() } ?: throw StorageException.NotFound()
    }

    /** Written under a temporary name, flushed to the disk, then renamed (an old file is removed first). */
    override fun write(path: String, bytes: ByteArray) = io {
        val parent = parentOf(path)
        val name = nameOf(path)
        makeDir(parent)
        val temp = DocumentsContract.createDocument(resolver, uri(parent), "application/octet-stream", ".tmp-$name-${System.nanoTime()}")
            ?: throw StorageException.Failed("Could not write $name")
        try {
            resolver.openFileDescriptor(temp, "w")?.use { fd ->
                FileOutputStream(fd.fileDescriptor).use { out ->
                    out.write(bytes)
                    out.flush()
                    fd.fileDescriptor.sync()
                }
            } ?: throw StorageException.Failed("Could not write $name")
            if (mime(path) != null) DocumentsContract.deleteDocument(resolver, uri(path))
            val renamed = DocumentsContract.renameDocument(resolver, temp, name) ?: temp
            val landed = query(renamed, Document.COLUMN_DISPLAY_NAME)?.use { if (it.moveToFirst()) it.getString(0) else null }
            if (landed != name) throw StorageException.Failed("The folder renamed $name to $landed")
        } catch (e: Exception) {
            runCatching { DocumentsContract.deleteDocument(resolver, temp) }
            throw e
        }
    }

    override fun makeDir(dir: String) = io {
        var made = ""
        for (part in dir.trim('/').split('/').filter { it.isNotEmpty() }) {
            val next = if (made.isEmpty()) part else "$made/$part"
            if (mime(next) == null) {
                DocumentsContract.createDocument(resolver, uri(made), Document.MIME_TYPE_DIR, part)
                    ?: throw StorageException.Failed("Could not make the folder $part")
            }
            made = next
        }
    }

    override fun remove(path: String) = io {
        if (mime(path) != null) DocumentsContract.deleteDocument(resolver, uri(path))
        Unit
    }

    override fun removeDir(dir: String) = remove(dir)

    override fun isDir(path: String): Boolean = mime(path) == Document.MIME_TYPE_DIR

    companion object {
        const val PHONE_STORAGE = "com.android.externalstorage.documents"
        const val REFUSED = "Pick a folder on this phone's storage that your sync app keeps"

        fun accepts(tree: Uri): Boolean = tree.authority == PHONE_STORAGE
    }
}
