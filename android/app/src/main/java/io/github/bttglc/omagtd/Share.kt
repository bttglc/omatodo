package io.github.bttglc.omagtd

import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File
import uniffi.omagtd_ffi.ExportFormat
import uniffi.omagtd_ffi.Moment
import uniffi.omagtd_ffi.Omagtd

/**
 * Export and backups leave the phone only through the share sheet: the person picks where (a
 * file manager, a message, another app). Files are written under `share/` in the app's own
 * storage, the only folder the share sheet may read.
 */
object Share {
    /** Everything as the computer's `omagtd export` writes it, offered to the share sheet. */
    fun export(context: Context, core: Omagtd, format: ExportFormat, at: Moment): Intent {
        val (name, type) = when (format) {
            ExportFormat.MARKDOWN -> "omagtd.md" to "text/markdown"
            ExportFormat.JSON -> "omagtd.json" to "application/json"
        }
        val file = folder(context).resolve(name)
        file.writeText(core.export(format, at))
        return file(context, file, type, "omagtd export")
    }

    /** A whole copy of the database (restore it by copying it over omagtd's database on a computer). */
    fun backup(context: Context, core: Omagtd, at: Moment): Intent =
        file(context, File(core.backup(at)), "application/vnd.sqlite3", "omagtd backup")

    private fun folder(context: Context) = context.filesDir.resolve("share").apply { mkdirs() }

    /** Files under `share/`, offered to the share sheet together (one is sent as one). */
    fun files(context: Context, files: List<File>, type: String, subject: String): Intent {
        if (files.size == 1) return file(context, files.single(), type, subject)
        val uris = ArrayList(files.map { FileProvider.getUriForFile(context, "${context.packageName}.files", it) })
        val send = Intent(Intent.ACTION_SEND_MULTIPLE)
            .setType(type)
            .putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
            .putExtra(Intent.EXTRA_SUBJECT, subject)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return Intent.createChooser(send, null).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }

    /** A file under `share/`, offered to the share sheet. */
    fun file(context: Context, file: File, type: String, subject: String): Intent {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        val send = Intent(Intent.ACTION_SEND)
            .setType(type)
            .putExtra(Intent.EXTRA_STREAM, uri)
            .putExtra(Intent.EXTRA_SUBJECT, subject)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return Intent.createChooser(send, null).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
}
