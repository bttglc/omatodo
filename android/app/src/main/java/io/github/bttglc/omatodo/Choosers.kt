package io.github.bttglc.omatodo

import androidx.compose.material3.MaterialTheme
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import java.time.Instant
import java.time.ZoneOffset
import uniffi.omatodo_ffi.MoveRow
import uniffi.omatodo_ffi.WhenChoice

/**
 * When for these to-dos: Today, Tomorrow, a day, Someday or Clear, or anything the computer's When
 * takes typed at the top ("fri 9am", "every monday"), its meaning shown as it is typed.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun WhenChooser(worker: CoreWorker, ids: List<Long>, onSet: () -> Unit = {}, onDone: () -> Unit) {
    val colors = LocalColors.current
    var typed by remember { mutableStateOf("") }
    var meaning by remember { mutableStateOf<String?>(null) }
    var pickingDay by remember { mutableStateOf(false) }
    LaunchedEffect(typed) { worker.run({ core -> core.whenPreview(typed, worker.clock.now()) }) { meaning = it } }
    fun choose(choice: WhenChoice) {
        onDone()
        onSet()
        worker.change { core, at -> core.setWhenChoice(ids, choice, at) }
    }
    fun setTyped() {
        if (typed.isBlank() || meaning == null) return
        onDone()
        onSet()
        worker.change { core, at -> core.setWhen(ids, typed, at) }
    }

    if (pickingDay) {
        val picked = rememberDatePickerState()
        DatePickerDialog(
            onDismissRequest = { pickingDay = false },
            confirmButton = {
                TextButton(onClick = {
                    pickingDay = false
                    picked.selectedDateMillis?.let { ms ->
                        choose(WhenChoice.Date(Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC).toLocalDate().toString()))
                    }
                }) { Text("Set") }
            },
            dismissButton = { TextButton(onClick = { pickingDay = false }) { Text("Cancel") } },
        ) { DatePicker(picked) }
        return
    }

    FrameDialog(
        onDismissRequest = onDone,
        modifier = Modifier.testTag("when-chooser"),
        title = "When",
        text = {
            Column {
                TextField(
                    typed, { typed = it }, singleLine = true,
                    placeholder = { Text("fri 9am, every monday…") },
                    modifier = Modifier.fillMaxWidth().testTag("when-field"),
                )
                if (typed.isNotBlank()) {
                    Text(meaning ?: "Not a When omatodo reads", color = colors.dim, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 6.dp).testTag("when-meaning"))
                }
                for ((label, choice) in listOf("Today" to WhenChoice.Today, "Tomorrow" to WhenChoice.Tomorrow)) {
                    Choice(label) { choose(choice) }
                }
                Choice("Pick a day…") { pickingDay = true }
                Choice("Someday") { choose(WhenChoice.Someday) }
                Choice("Clear") { choose(WhenChoice.Anytime) }
            }
        },
        confirmButton = { if (typed.isNotBlank()) TextButton(onClick = ::setTyped) { Text("Set") } },
        dismissButton = { TextButton(onClick = onDone) { Text("Cancel") } },
    )
}

@Composable
private fun Choice(label: String, onTap: () -> Unit) {
    Text(label, color = LocalColors.current.foreground, modifier = Modifier.fillMaxWidth().clickable(onClick = onTap).padding(vertical = 12.dp))
}

/** A deadline typed as on the computer ("fri", "oct 20"), its meaning shown as it is typed. */
@Composable
fun DeadlineChooser(worker: CoreWorker, id: Long, hasOne: Boolean, onDone: () -> Unit) {
    val colors = LocalColors.current
    var typed by remember { mutableStateOf("") }
    var meaning by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(typed) { worker.run({ core -> core.whenPreview(typed, worker.clock.now()) }) { meaning = it } }
    fun set(text: String?) {
        onDone()
        worker.change { core, at -> core.setDeadline(listOf(id), text, at) }
    }
    FrameDialog(
        onDismissRequest = onDone,
        title = "Deadline",
        text = {
            Column {
                TextField(typed, { typed = it }, singleLine = true, placeholder = { Text("fri, oct 20, in 2 weeks") }, modifier = Modifier.testTag("deadline-field"))
                Text(if (typed.isBlank()) "" else meaning ?: "Not a day omatodo reads", color = colors.dim, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 6.dp))
            }
        },
        confirmButton = { TextButton(onClick = { if (typed.isNotBlank()) set(typed) }) { Text("Set") } },
        dismissButton = {
            Row {
                if (hasOne) TextButton(onClick = { set(null) }) { Text("Clear") }
                TextButton(onClick = onDone) { Text("Cancel") }
            }
        },
    )
}

/** Every tag, ticked as given (the first to-do's, as on the computer), and new ones typed; all get exactly these. */
@Composable
fun TagsChooser(worker: CoreWorker, ids: List<Long>, given: List<String>, onDone: () -> Unit) {
    val colors = LocalColors.current
    var all by remember { mutableStateOf<List<String>>(emptyList()) }
    var chosen by remember { mutableStateOf(given.toSet()) }
    var typed by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { worker.run({ core -> core.tags() }) { all = it } }
    FrameDialog(
        onDismissRequest = onDone,
        title = "Tags",
        text = {
            Column {
                LazyColumn(Modifier.heightIn(max = 280.dp)) {
                    items(all) { tag ->
                        val on = tag in chosen
                        Row(
                            Modifier.fillMaxWidth().clickable { chosen = if (on) chosen - tag else chosen + tag }.padding(vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Glyph(Glyphs.check(on, canceled = false), colors.checkColor(on, canceled = false))
                            Text("#$tag", color = colors.foreground)
                        }
                    }
                }
                TextField(typed, { typed = it }, singleLine = true, placeholder = { Text("New tag") }, modifier = Modifier.testTag("new-tag"))
            }
        },
        confirmButton = {
            TextButton(onClick = {
                val tags = (chosen + typed.split(',').map { it.trim().removePrefix("#") }.filter { it.isNotEmpty() }).toList()
                onDone()
                worker.change { core, at -> core.setTags(ids, tags, at) }
            }) { Text("Set") }
        },
        dismissButton = { TextButton(onClick = onDone) { Text("Cancel") } },
    )
}

/** Where to-dos can go: the Inbox, areas, projects and their headings. [onDone] says whether they moved. */
@Composable
fun MoveChooser(worker: CoreWorker, ids: List<Long>, projects: Boolean, onDone: (Boolean) -> Unit) {
    val colors = LocalColors.current
    var targets by remember { mutableStateOf<List<MoveRow>>(emptyList()) }
    LaunchedEffect(Unit) { worker.run({ core -> core.moveTargets(projects, worker.clock.now()) }) { targets = it } }
    FrameDialog(
        onDismissRequest = { onDone(false) },
        title = "Move",
        text = {
            LazyColumn(Modifier.heightIn(max = 400.dp)) {
                items(targets) { target ->
                    Row(
                        Modifier.fillMaxWidth().clickable {
                            onDone(true)
                            worker.change { core, at -> core.moveTo(ids, target.destination, at) }
                        }.padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(target.label, color = colors.foreground, modifier = Modifier.weight(1f))
                        Text(target.hint, color = colors.dim, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = { onDone(false) }) { Text("Cancel") } },
    )
}

/** A name for a new project, area or heading, or a new name for one (`null`: cancelled). */
@Composable
fun NameDialog(title: String, confirm: String, initial: String = "", onDone: (String?) -> Unit) {
    var typed by remember { mutableStateOf(initial) }
    FrameDialog(
        onDismissRequest = { onDone(null) },
        title = title,
        text = { TextField(typed, { typed = it }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("name-field")) },
        confirmButton = { TextButton(onClick = { if (typed.isNotBlank()) onDone(typed.trim()) }) { Text(confirm) } },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text("Cancel") } },
    )
}

/** How a to-do repeats, typed as on the computer ("every monday", "every 2 weeks", "3 days after"). */
@Composable
fun RepeatChooser(worker: CoreWorker, id: Long, repeating: Boolean, onDone: () -> Unit) {
    val colors = LocalColors.current
    var typed by remember { mutableStateOf("") }
    var meaning by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(typed) { worker.run({ core -> core.repeatPreview(typed) }) { meaning = it } }
    fun set(rule: String) {
        onDone()
        worker.change { core, at -> core.setRepeat(id, rule, at) }
    }
    FrameDialog(
        onDismissRequest = onDone,
        title = "Repeat",
        text = {
            Column {
                TextField(typed, { typed = it }, singleLine = true, placeholder = { Text("every monday, every 2 weeks…") }, modifier = Modifier.testTag("repeat-field"))
                if (typed.isNotBlank()) {
                    Text(meaning ?: "Not a repeat omatodo reads", color = colors.dim, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 6.dp).testTag("repeat-meaning"))
                }
            }
        },
        confirmButton = { TextButton(onClick = { if (meaning != null) set(typed) }) { Text("Set") } },
        dismissButton = {
            Row {
                if (repeating) TextButton(onClick = { set("") }) { Text("Stop repeating") }
                TextButton(onClick = onDone) { Text("Cancel") }
            }
        },
    )
}
