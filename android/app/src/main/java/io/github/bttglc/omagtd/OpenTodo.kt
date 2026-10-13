package io.github.bttglc.omagtd

import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.graphics.Color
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
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import uniffi.omagtd_ffi.MoveRow
import uniffi.omagtd_ffi.TaskDetail

/** How far the opened to-do's frame sits in from the screen's edge. */
private val frame = 4.dp

/** Which of the card's choosers is open. */
private enum class Chooser { Deadline, Tags, Move, Repeat }

/**
 * A to-do opened in place: its title and notes (saved when it closes), its details with buttons to
 * add the missing ones, and Move and Trash. [onWhen] opens the When chooser.
 */
@Composable
fun OpenTodo(worker: CoreWorker, detail: TaskDetail, inTrash: Boolean = false, onToggle: (Boolean) -> Unit = {}, onWhen: () -> Unit) {
    val colors = LocalColors.current
    val id = detail.id
    var title by remember(id) { mutableStateOf(detail.title) }
    var notes by remember(id) { mutableStateOf(detail.notes) }
    var chooser by remember(id) { mutableStateOf<Chooser?>(null) }
    var addingItem by remember(id) { mutableStateOf(false) }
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
    val field = MaterialTheme.typography.bodyLarge.copy(color = colors.foreground)

    Column(
        // In the terminal's pop-up frame.
        // Its checkbox and words in the list's columns: the frame sits [frame] in from the edge.
        Modifier.fillMaxWidth().padding(horizontal = frame, vertical = 6.dp)
            .background(colors.background, MaterialTheme.shapes.small).border(1.dp, colors.accent, MaterialTheme.shapes.small)
            .padding(end = Sizes.edge - frame, top = 4.dp, bottom = 8.dp)
            .testTag("open-todo"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            val verb = if (detail.done) "Reopen" else "Complete"
            val glyph = if (detail.isProject && !detail.done) Glyphs.progress(0, 1) else Glyphs.check(detail.done, canceled = false)
            CheckCell(
                glyph, if (detail.isProject) colors.accent else colors.checkColor(detail.done, canceled = false),
                description = "$verb ${detail.title}", onClick = { onToggle(!detail.done) }, inset = frame,
            )
            BasicTextField(
                value = title,
                // A long title wraps, so all of it shows; Enter still never makes a second line.
                onValueChange = { title = it.replace("\n", " ") },
                singleLine = false,
                textStyle = field.copy(color = colors.bright, fontWeight = FontWeight.Bold),
                cursorBrush = SolidColor(colors.accent),
                modifier = Modifier.weight(1f).testTag("open-title"),
            )
        }
        val words = lead() - frame
        Box(Modifier.padding(start = words, bottom = 8.dp)) {
            if (notes.isEmpty()) Text("Notes", color = colors.dim)
            BasicTextField(
                value = notes,
                onValueChange = { notes = it },
                textStyle = field,
                cursorBrush = SolidColor(colors.accent),
                modifier = Modifier.fillMaxWidth().heightIn(min = 24.dp).testTag("open-notes").semantics { contentDescription = "Notes" },
            )
        }
        Column(Modifier.padding(start = words)) {
            val day = detail.`when`
            if (day.isNotEmpty()) {
                val (glyph, color) = when {
                    day.startsWith("Today") -> Glyphs.STAR to colors.yellow
                    day.startsWith("Someday") -> Glyphs.list("someday") to colors.brown
                    else -> Glyphs.list("upcoming") to colors.red
                }
                Detail(glyph, color, "when", day, colors.accent, onTap = onWhen)
            }
            detail.repeat?.let { Detail(Glyphs.REPEAT, colors.dim, "repeat", it, colors.dim, Modifier.testTag("open-repeat")) { chooser = Chooser.Repeat } }
            detail.deadline?.let { Detail(Glyphs.FLAG, colors.red, "deadline", it, colors.red, Modifier.testTag("open-deadline")) { chooser = Chooser.Deadline } }
            if (detail.tags.isNotEmpty()) {
                Row(Modifier.fillMaxWidth().heightIn(min = Sizes.touch).clickable { chooser = Chooser.Tags }, verticalAlignment = Alignment.CenterVertically) {
                    for (tag in detail.tags) Text("#$tag", color = colors.dim, modifier = Modifier.padding(end = 12.dp))
                }
            }
            Checklist(worker, id, detail.checklist, adding = addingItem) { addingItem = it }
            // What it can still be given, two to a line, each with the glyph its detail shows.
            val missing = buildList {
                if (detail.`when`.isEmpty()) add(Action("when", Glyphs.list("upcoming"), "When", onTap = onWhen))
                if (detail.deadline == null) add(Action("deadline", Glyphs.FLAG, "Deadline") { chooser = Chooser.Deadline })
                if (detail.tags.isEmpty()) add(Action("tags", "#", "Tags") { chooser = Chooser.Tags })
                if (detail.checklist.isEmpty() && !addingItem && !detail.isProject) add(Action("checklist", Glyphs.CHECKLIST, "Checklist") { addingItem = true })
                if (detail.repeat == null && !detail.isProject) add(Action("repeat", Glyphs.REPEAT, "Repeat") { chooser = Chooser.Repeat })
            }
            val last = if (inTrash) {
                Action("put-back", "↩", "Put back") {
                    worker.openTodo(null)
                    worker.change { core, at -> core.putBack(listOf(id), at) }
                }
            } else {
                Action("trash", Glyphs.list("trash"), "Trash", colors.red) {
                    worker.openTodo(null)
                    worker.change("Trashed") { core, at -> core.trash(listOf(id), at) }
                }
            }
            val actions = missing + listOf(Action("move", "→", "Move") { chooser = Chooser.Move }, last)
            // Two to a line while the longest word fits beside its glyph; one under another at a large font size.
            val measurer = rememberTextMeasurer()
            val style = MaterialTheme.typography.bodyLarge
            val cell = glyphCell()
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val widest = actions.maxOf { measurer.measure(it.label, style).size.width }
                val twoFit = with(LocalDensity.current) { cell + widest.toDp() } <= maxWidth / 2
                val lines = if (twoFit) missing.chunked(2) + listOf(actions.takeLast(2)) else actions.map { listOf(it) }
                Column {
                    for (pair in lines) {
                        Row(Modifier.fillMaxWidth()) {
                            for (action in pair) ActionCell(action, Modifier.weight(1f))
                            if (twoFit && pair.size == 1) Spacer(Modifier.weight(1f))
                        }
                    }
                }
            }
        }
    }

    when (chooser) {
        Chooser.Deadline -> DeadlineChooser(worker, id, hasOne = detail.deadline != null) { chooser = null }
        Chooser.Tags -> TagsChooser(worker, listOf(id), detail.tags) { chooser = null }
        Chooser.Repeat -> RepeatChooser(worker, id, repeating = detail.repeat != null) { chooser = null }
        Chooser.Move -> MoveChooser(worker, listOf(id), detail.isProject) { moved ->
            chooser = null
            if (moved) worker.openTodo(null)
        }
        null -> {}
    }
}

/** A detail it has, with its glyph: tap to change it. */
@Composable
private fun Detail(glyph: String, glyphColor: Color, name: String, text: String, color: Color, modifier: Modifier = Modifier, onTap: () -> Unit) {
    Row(modifier.fillMaxWidth().heightIn(min = Sizes.touch).clickable(onClick = onTap), verticalAlignment = Alignment.CenterVertically) {
        Glyph(glyph, glyphColor, name = name)
        Text(text, color = color)
    }
}

/** A button on the opened to-do: its glyph and word, in the accent unless it is [color]ed (Trash, in red). */
private class Action(val name: String, val glyph: String, val label: String, val color: Color? = null, val onTap: () -> Unit)

@Composable
private fun ActionCell(action: Action, modifier: Modifier) {
    val color = action.color ?: LocalColors.current.accent
    Row(
        modifier.heightIn(min = Sizes.touch).clickable(onClick = action.onTap).semantics { role = Role.Button }.testTag("action-${action.name}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(action.glyph, color, name = "action-${action.name}")
        Text(action.label, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
