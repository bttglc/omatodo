package io.github.bttglc.omatodo

import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File
import uniffi.omatodo_ffi.ExportFormat
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo

/**
 * Export and backups leave the phone only through the share sheet: the person picks where (a
 * file manager, a message, another app). Files are written under `share/` in the app's own
 * storage, the only folder the share sheet may read.
 */
object Share {
    /** Everything as the computer's `omatodo export` writes it, offered to the share sheet. */
    fun export(context: Context, core: Omatodo, format: ExportFormat, at: Moment): Intent {
        val (name, type) = when (format) {
            ExportFormat.MARKDOWN -> "omatodo.md" to "text/markdown"
            ExportFormat.JSON -> "omatodo.json" to "application/json"
        }
        val dir = folder(context)
        cleanExports(dir)
        val file = dir.resolve(name)
        file.writeText(core.export(format, at))
        return file(context, file, type, "omatodo export")
    }

    /** A whole copy of the database (restore it by copying it over omatodo's database on a computer). */
    fun backup(context: Context, core: Omatodo, at: Moment): Intent {
        cleanExports(folder(context))
        return file(context, File(core.backup(at)), "application/vnd.sqlite3", "omatodo backup")
    }

    private fun folder(context: Context) = context.filesDir.resolve("share").apply { mkdirs() }

    /** Removes previous export/backup copies while keeping any set-aside damaged databases. */
    private fun cleanExports(dir: File) {
        dir.listFiles()?.forEach { f ->
            if (f.isFile && !f.name.startsWith("omatodo-damaged")) {
                f.delete()
            }
        }
    }

    /** Files under `share/`, offered to the share sheet together (one is sent as one). */
    fun files(context: Context, files: List<File>, type: String, subject: String): Intent {
        if (files.size == 1) return file(context, files.single(), type, subject)
        val uris = ArrayList(files.map { FileProvider.getUriForFile(context, "${context.packageName}.files", it) })
        val clip = uris.firstOrNull()?.let { first ->
            ClipData.newUri(context.contentResolver, subject, first).apply {
                uris.drop(1).forEach { addItem(ClipData.Item(it)) }
            }
        }
        val send = Intent(Intent.ACTION_SEND_MULTIPLE)
            .setType(type)
            .putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
            .putExtra(Intent.EXTRA_SUBJECT, subject)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            .apply { clipData = clip }
        return Intent.createChooser(send, null)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            .apply { clipData = clip }
    }

    /** A file under `share/`, offered to the share sheet. */
    fun file(context: Context, file: File, type: String, subject: String): Intent {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        val clip = ClipData.newUri(context.contentResolver, subject, uri)
        val send = Intent(Intent.ACTION_SEND)
            .setType(type)
            .putExtra(Intent.EXTRA_STREAM, uri)
            .putExtra(Intent.EXTRA_SUBJECT, subject)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            .apply { clipData = clip }
        return Intent.createChooser(send, null)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            .apply { clipData = clip }
    }
}
