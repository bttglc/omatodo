package io.github.bttglc.omatodo

import android.content.Context
import android.database.Cursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.ByteArrayOutputStream
import java.io.FileNotFoundException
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

    private fun segments(path: String): List<String> {
        val trimmed = path.trim('/')
        if (trimmed.isEmpty()) return emptyList()
        val parts = trimmed.split('/')
        for (part in parts) {
            if (part.isEmpty() || part == "." || part == ".." || '\\' in part || part.any { it.code < 0x20 || it.code == 0x7f }) {
                throw StorageException.Failed("Invalid sync path")
            }
        }
        return parts
    }

    private fun id(path: String): String {
        val parts = segments(path)
        if (parts.isEmpty()) return root
        val rel = parts.joinToString("/")
        return if (root.endsWith(":")) "$root$rel" else "$root/$rel"
    }

    private fun uri(path: String): Uri = DocumentsContract.buildDocumentUriUsingTree(tree, id(path))

    private fun parentOf(path: String): String = segments(path).dropLast(1).joinToString("/")

    private fun nameOf(path: String): String = segments(path).lastOrNull() ?: throw StorageException.Failed("Invalid sync path")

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
    } catch (e: FileNotFoundException) {
        null
    } catch (e: IllegalArgumentException) {
        null
    }

    private fun mime(path: String): String? = query(uri(path), Document.COLUMN_MIME_TYPE)?.use { if (it.moveToFirst()) it.getString(0) else null }

    override fun list(dir: String): List<FolderEntry> = io {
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
        resolver.openInputStream(uri(path))?.use { input ->
            val out = ByteArrayOutputStream()
            val buf = ByteArray(16 * 1024)
            var total = 0
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                total += n
                if (total > MAX_FILE_BYTES) throw StorageException.Failed("Sync file exceeds size limit")
                out.write(buf, 0, n)
            }
            out.toByteArray()
        } ?: throw StorageException.NotFound()
    }

    /** Written under a temporary name, flushed to the disk, then swapped into place safely. */
    override fun write(path: String, bytes: ByteArray): Unit = io {
        val parent = parentOf(path)
        val name = nameOf(path)
        makeDir(parent)
        val nonce = System.nanoTime()
        val temp = DocumentsContract.createDocument(resolver, uri(parent), "application/octet-stream", ".tmp-$name-$nonce")
            ?: throw StorageException.Failed("Could not write $name")
        var backup: Uri? = null
        var renamed: Uri? = null
        try {
            val fd = resolver.openFileDescriptor(temp, "w") ?: throw StorageException.Failed("Could not write $name")
            ParcelFileDescriptor.AutoCloseOutputStream(fd).use { out ->
                out.write(bytes)
                out.flush()
                out.fd.sync()
            }
            if (mime(path) != null) {
                backup = DocumentsContract.renameDocument(resolver, uri(path), ".old-$name-$nonce")
            }
            renamed = DocumentsContract.renameDocument(resolver, temp, name) ?: temp
            val landed = query(renamed, Document.COLUMN_DISPLAY_NAME)?.use { if (it.moveToFirst()) it.getString(0) else null }
            if (landed != name) throw StorageException.Failed("The folder renamed $name to $landed")
            backup?.let { runCatching { DocumentsContract.deleteDocument(resolver, it) } }
            Unit
        } catch (e: Exception) {
            if (renamed != null && renamed != temp) {
                runCatching { DocumentsContract.deleteDocument(resolver, renamed) }
            }
            runCatching { DocumentsContract.deleteDocument(resolver, temp) }
            backup?.let { runCatching { DocumentsContract.renameDocument(resolver, it, name) } }
            throw e
        }
    }

    override fun makeDir(dir: String) = io {
        var made = ""
        for (part in segments(dir)) {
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

    override fun isDir(path: String): Boolean = try {
        mime(path) == Document.MIME_TYPE_DIR
    } catch (_: Exception) {
        false
    }

    companion object {
        const val PHONE_STORAGE = "com.android.externalstorage.documents"
        const val REFUSED = "Pick a folder on this phone's storage that your sync app keeps"
        private const val MAX_FILE_BYTES = 64 * 1024 * 1024

        fun accepts(tree: Uri): Boolean = tree.authority == PHONE_STORAGE
    }
}
