package io.github.bttglc.omatodo

import android.content.Context
import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.io.File
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

/**
 * When omatodo's own database can't be opened (damaged): it is never deleted. It can be shared (to
 * look at on a computer, or keep), or set aside so omatodo starts with an empty list; sync, set up
 * again, brings the list back from the computer.
 */
object Damage {
    /** Moves the database (and its journal files) under `share/` as `omatodo-damaged-…`; returns it. */
    fun setAside(context: Context, db: File): File {
        val stamp = LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss"))
        val dir = context.filesDir.resolve("share").apply { mkdirs() }
        val kept = dir.resolve("omatodo-damaged-$stamp.db")
        for (suffix in listOf("", "-wal", "-shm")) {
            val from = File(db.path + suffix)
            if (from.exists()) {
                val to = File(kept.path + suffix)
                if (!from.renameTo(to)) {
                    from.copyTo(to, overwrite = true)
                    from.delete()
                }
            }
        }
        return kept
    }

    /**
     * The damaged file offered to the share sheet (copied under `share/` when it isn't there), with
     * its write-ahead log when it has one: the latest changes may still be there.
     */
    fun share(context: Context, db: File): Intent {
        val dir = context.filesDir.resolve("share").apply { mkdirs() }
        val parts = listOf("", "-wal").map { File(db.path + it) }.filter { it.exists() && it.length() > 0 }
            .ifEmpty { listOfNotNull(db.takeIf { it.exists() }) }
        require(parts.isNotEmpty()) { "No database file to share" }
        val shared = if (db.parentFile == dir) parts else parts.map { part ->
            part.copyTo(dir.resolve("omatodo-damaged.db" + part.name.removePrefix(db.name)), overwrite = true)
        }
        return Share.files(context, shared, "application/vnd.sqlite3", "omatodo damaged database")
    }
}

/** omatodo's database can't be opened: what happened, and the two ways on. */
/** The damaged-list screen in omatodo's look (the phone's own colors: no palette can be read). */
@Composable
fun DamagedApp(reason: String, onShare: () -> Unit, onStartOver: () -> Unit) {
    OmatodoTheme(colorsFrom(null, isSystemInDarkTheme())) { DamagedScreen(reason, onShare, onStartOver) }
}

@Composable
fun DamagedScreen(reason: String, onShare: () -> Unit, onStartOver: () -> Unit) {
    val colors = LocalColors.current
    var asking by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().background(colors.background).systemBarsPadding().padding(24.dp)) {
        Text("omatodo can't open its list", style = MaterialTheme.typography.titleLarge, color = colors.bright)
        Spacer(Modifier.height(12.dp))
        Text("Its file on this phone is damaged. Nothing has been deleted.", color = colors.foreground)
        Text(reason, color = colors.dim, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(vertical = 8.dp))
        Text(
            "Share the file to keep it or look at it on a computer, or start with an empty list (the damaged " +
                "file is kept and can still be shared). If this phone synced with a computer, set sync up again " +
                "afterwards and your list comes back.",
            color = colors.foreground,
        )
        Spacer(Modifier.height(20.dp))
        MainButton(onClick = onShare, modifier = Modifier.fillMaxWidth()) { Text("Share the damaged file") }
        TextButton(onClick = { asking = true }, modifier = Modifier.fillMaxWidth()) { Text("Start with an empty list") }
    }
    if (asking) {
        FrameDialog(
            onDismissRequest = { asking = false },
            text = { Text("Start with an empty list? The damaged file is kept beside it.") },
            confirmButton = { TextButton(onClick = { asking = false; onStartOver() }) { Text("Start over") } },
            dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
        )
    }
}
