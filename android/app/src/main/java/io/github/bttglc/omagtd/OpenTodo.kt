package io.github.bttglc.omagtd

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uniffi.omagtd_ffi.MoveRow
import uniffi.omagtd_ffi.TaskDetail

/** Which of the card's choosers is open. */
private enum class Chooser { Deadline, Tags, Move }

/**
 * A to-do opened in place: its title and notes (saved when it closes), its details with buttons to
 * add the missing ones, and Move and Trash. [onWhen] opens the When chooser.
 */
@Composable
fun OpenTodo(worker: CoreWorker, detail: TaskDetail, onWhen: () -> Unit) {
    val colors = LocalColors.current
    val id = detail.id
    var title by remember(id) { mutableStateOf(detail.title) }
    var notes by remember(id) { mutableStateOf(detail.notes) }
    var chooser by remember(id) { mutableStateOf<Chooser?>(null) }
    val typedTitle by rememberUpdatedState(title)
    val typedNotes by rememberUpdatedState(notes)
    val saved by rememberUpdatedState(detail)
    DisposableEffect(id) {
        onDispose {
            val (t, n) = typedTitle.trim() to typedNotes
            val newTitle = t.isNotEmpty() && t != saved.title
            if (newTitle || n != saved.notes) {
                worker.change { core, at ->
                    if (newTitle) core.setTitle(id, t, at)
                    if (n != saved.notes) core.setNotes(id, n, at)
                }
            }
        }
    }
    val field = TextStyle(color = colors.foreground, fontSize = 16.sp)

    Column(
        Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp)
            .background(colors.raised, RoundedCornerShape(10.dp)).padding(start = 4.dp, end = 12.dp, top = 4.dp, bottom = 8.dp)
            .testTag("open-todo"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
                Box(Modifier.size(20.dp).border(1.5.dp, if (detail.isProject) colors.accent else colors.dim, CircleShape))
            }
            BasicTextField(
                value = title,
                onValueChange = { title = it.replace("\n", " ") },
                singleLine = true,
                textStyle = field.copy(fontWeight = FontWeight.Bold),
                cursorBrush = SolidColor(colors.accent),
                modifier = Modifier.weight(1f).testTag("open-title"),
            )
        }
        Box(Modifier.padding(start = 48.dp, bottom = 8.dp)) {
            if (notes.isEmpty()) Text("Notes", color = colors.dim)
            BasicTextField(
                value = notes,
                onValueChange = { notes = it },
                textStyle = field,
                cursorBrush = SolidColor(colors.accent),
                modifier = Modifier.fillMaxWidth().heightIn(min = 24.dp).testTag("open-notes"),
            )
        }
        Column(Modifier.padding(start = 48.dp)) {
            if (detail.`when`.isNotEmpty()) Detail(detail.`when`, colors.accent, onTap = onWhen)
            detail.deadline?.let { Detail("Deadline: $it", colors.red, Modifier.testTag("open-deadline")) { chooser = Chooser.Deadline } }
            if (detail.tags.isNotEmpty()) {
                Row(Modifier.clickable { chooser = Chooser.Tags }.padding(vertical = 6.dp)) {
                    for (tag in detail.tags) Text("#$tag", color = colors.cyan, modifier = Modifier.padding(end = 10.dp))
                }
            }
            for (item in detail.checklist) {
                Text((if (item.done) "✓ " else "○ ") + item.title, color = if (item.done) colors.dim else colors.foreground, modifier = Modifier.padding(vertical = 3.dp))
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (detail.`when`.isEmpty()) Action("When", onWhen)
                if (detail.deadline == null) Action("Deadline") { chooser = Chooser.Deadline }
                if (detail.tags.isEmpty()) Action("Tags") { chooser = Chooser.Tags }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Action("Move") { chooser = Chooser.Move }
                Spacer(Modifier.weight(1f))
                Action("Trash") {
                    worker.openTodo(null)
                    worker.change("Trashed") { core, at -> core.trash(listOf(id), at) }
                }
            }
        }
    }

    when (chooser) {
        Chooser.Deadline -> DeadlineChooser(worker, detail) { chooser = null }
        Chooser.Tags -> TagsChooser(worker, detail) { chooser = null }
        Chooser.Move -> MoveChooser(worker, detail) { destination ->
            chooser = null
            if (destination != null) {
                worker.openTodo(null)
                worker.change { core, at -> core.moveTo(listOf(id), destination.destination, at) }
            }
        }
        null -> {}
    }
}

@Composable
private fun Detail(text: String, color: androidx.compose.ui.graphics.Color, modifier: Modifier = Modifier, onTap: () -> Unit) {
    Text(text, color = color, modifier = modifier.fillMaxWidth().clickable(onClick = onTap).padding(vertical = 6.dp))
}

@Composable
private fun Action(label: String, onTap: () -> Unit) {
    TextButton(onClick = onTap) { Text(label, color = LocalColors.current.accent) }
}

/** A deadline typed as on the computer ("fri", "oct 20"), its meaning shown as it is typed. */
@Composable
private fun DeadlineChooser(worker: CoreWorker, detail: TaskDetail, onDone: () -> Unit) {
    val colors = LocalColors.current
    var typed by remember { mutableStateOf("") }
    var meaning by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(typed) { worker.run({ core -> core.whenPreview(typed, worker.clock.now()) }) { meaning = it } }
    fun set(text: String?) {
        onDone()
        worker.change { core, at -> core.setDeadline(listOf(detail.id), text, at) }
    }
    AlertDialog(
        onDismissRequest = onDone,
        title = { Text("Deadline") },
        text = {
            Column {
                TextField(typed, { typed = it }, singleLine = true, placeholder = { Text("fri, oct 20, in 2 weeks") }, modifier = Modifier.testTag("deadline-field"))
                Text(if (typed.isBlank()) "" else meaning ?: "Not a day omagtd reads", color = colors.dim, fontSize = 13.sp, modifier = Modifier.padding(top = 6.dp))
            }
        },
        confirmButton = { TextButton(onClick = { if (typed.isNotBlank()) set(typed) }) { Text("Set") } },
        dismissButton = {
            Row {
                if (detail.deadline != null) TextButton(onClick = { set(null) }) { Text("Clear") }
                TextButton(onClick = onDone) { Text("Cancel") }
            }
        },
    )
}

/** Every tag, ticked as the to-do has them, and a new one typed. */
@Composable
private fun TagsChooser(worker: CoreWorker, detail: TaskDetail, onDone: () -> Unit) {
    val colors = LocalColors.current
    var all by remember { mutableStateOf<List<String>>(emptyList()) }
    var chosen by remember { mutableStateOf(detail.tags.toSet()) }
    var typed by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { worker.run({ core -> core.tags() }) { all = it } }
    AlertDialog(
        onDismissRequest = onDone,
        title = { Text("Tags") },
        text = {
            Column {
                LazyColumn(Modifier.heightIn(max = 280.dp)) {
                    items(all) { tag ->
                        val on = tag in chosen
                        Row(
                            Modifier.fillMaxWidth().clickable { chosen = if (on) chosen - tag else chosen + tag }.padding(vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(if (on) "✓" else "", color = colors.accent, modifier = Modifier.width(24.dp))
                            Text("#$tag", color = colors.cyan)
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
                worker.change { core, at -> core.setTags(listOf(detail.id), tags, at) }
            }) { Text("Set") }
        },
        dismissButton = { TextButton(onClick = onDone) { Text("Cancel") } },
    )
}

/** Where the to-do can go: the Inbox, areas, projects and their headings. */
@Composable
private fun MoveChooser(worker: CoreWorker, detail: TaskDetail, onChosen: (MoveRow?) -> Unit) {
    val colors = LocalColors.current
    var targets by remember { mutableStateOf<List<MoveRow>>(emptyList()) }
    LaunchedEffect(Unit) { worker.run({ core -> core.moveTargets(detail.isProject, worker.clock.now()) }) { targets = it } }
    AlertDialog(
        onDismissRequest = { onChosen(null) },
        title = { Text("Move") },
        text = {
            LazyColumn(Modifier.heightIn(max = 400.dp)) {
                items(targets) { target ->
                    Row(Modifier.fillMaxWidth().clickable { onChosen(target) }.padding(vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(target.label, color = colors.foreground, modifier = Modifier.weight(1f))
                        Text(target.hint, color = colors.dim, fontSize = 13.sp)
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = { onChosen(null) }) { Text("Cancel") } },
    )
}
