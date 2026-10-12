package io.github.bttglc.omagtd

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
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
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
import androidx.compose.ui.unit.sp
import java.io.File
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

/**
 * When omagtd's own database can't be opened (damaged): it is never deleted. It can be shared (to
 * look at on a computer, or keep), or set aside so omagtd starts with an empty list; sync, set up
 * again, brings the list back from the computer.
 */
object Damage {
    /** Moves the database (and its journal files) under `share/` as `omagtd-damaged-…`; returns it. */
    fun setAside(context: Context, db: File): File {
        val stamp = LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss"))
        val dir = context.filesDir.resolve("share").apply { mkdirs() }
        val kept = dir.resolve("omagtd-damaged-$stamp.db")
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
        val shared = if (db.parentFile == dir) parts else parts.map { part ->
            part.copyTo(dir.resolve("omagtd-damaged.db" + part.name.removePrefix(db.name)), overwrite = true)
        }
        return Share.files(context, shared, "application/vnd.sqlite3", "omagtd damaged database")
    }
}

/** omagtd's database can't be opened: what happened, and the two ways on. */
@Composable
fun DamagedScreen(reason: String, onShare: () -> Unit, onStartOver: () -> Unit) {
    val colors = LocalColors.current
    var asking by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().background(colors.background).systemBarsPadding().padding(24.dp)) {
        Text("omagtd can't open its list", color = colors.bright, fontWeight = FontWeight.Bold, fontSize = 22.sp)
        Spacer(Modifier.height(12.dp))
        Text("Its file on this phone is damaged. Nothing has been deleted.", color = colors.foreground)
        Text(reason, color = colors.dim, fontSize = 13.sp, modifier = Modifier.padding(vertical = 8.dp))
        Text(
            "Share the file to keep it or look at it on a computer, or start with an empty list (the damaged " +
                "file is kept and can still be shared). If this phone synced with a computer, set sync up again " +
                "afterwards and your list comes back.",
            color = colors.foreground,
        )
        Spacer(Modifier.height(20.dp))
        Button(onClick = onShare, modifier = Modifier.fillMaxWidth()) { Text("Share the damaged file") }
        TextButton(onClick = { asking = true }, modifier = Modifier.fillMaxWidth()) { Text("Start with an empty list") }
    }
    if (asking) {
        AlertDialog(
            onDismissRequest = { asking = false },
            text = { Text("Start with an empty list? The damaged file is kept beside it.") },
            confirmButton = { TextButton(onClick = { asking = false; onStartOver() }) { Text("Start over") } },
            dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
        )
    }
}
