package io.github.bttglc.omatodo

import android.content.Intent
import android.net.Uri
import androidx.compose.ui.platform.LocalContext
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
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import uniffi.omatodo_ffi.EditResult
import uniffi.omatodo_ffi.LineChoice
import uniffi.omatodo_ffi.MoveRow
import uniffi.omatodo_ffi.TaskDetail

/**
 * `http://` and `https://` links in [text], in order (deduplicated), without trailing punctuation;
 * balanced closing parentheses/brackets stay (matches desktop `src/links.rs`).
 */
fun findLinks(text: String): List<String> {
    val links = mutableListOf<String>()
    var pos = 0
    while (pos < text.length) {
        val https = text.indexOf("https://", pos)
        val http = text.indexOf("http://", pos)
        val start = listOf(https, http).filter { it >= 0 }.minOrNull() ?: break
        var end = start
        while (end < text.length) {
            val c = text[end]
            if (c.isWhitespace() || c.isISOControl() || c == '<' || c == '>' || c == '"') break
            end++
        }
        var url = text.substring(start, end)
        while (true) {
            var trimmed = url.trimEnd('.', ',', ';', ':', '!', '?', '\'')
            for ((open, close) in listOf('(' to ')', '[' to ']')) {
                if (trimmed.endsWith(close) && trimmed.count { it == open } < trimmed.count { it == close }) {
                    trimmed = trimmed.dropLast(1)
                }
            }
            if (trimmed.length == url.length) break
            url = trimmed
        }
        val host = url.substringAfter("://", "")
        if (host.isNotEmpty() && url !in links) links.add(url)
        pos = end
    }
    return links
}

/** Short display label for a link chip: strips scheme and trailing slash. */
fun linkLabel(url: String): String =
    url.removePrefix("https://").removePrefix("http://").trimEnd('/')

/** How far the opened to-do's frame sits in from the screen's edge. */
private val frame = 4.dp

/** Which of the card's choosers is open. */
private enum class Chooser { Deadline, Tags, Move, Repeat }

/**
 * A to-do opened in place: its title and notes (saved when it closes), its details with buttons to
 * add the missing ones, and Move and Trash. [onWhen] opens the When chooser. The title reads as a
 * new to-do's line does (`+project`, `%area`, `#tag`, a schedule), its meaning shown as it changes;
 * Done applies it, asking first about a new name (closing keeps such words as text).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun OpenTodo(worker: CoreWorker, detail: TaskDetail, inTrash: Boolean = false, onToggle: (Boolean) -> Unit = {}, onSigils: (SigilTarget?) -> Unit = {}, onWhen: () -> Unit) {
    val colors = LocalColors.current
    val id = detail.id
    var title by remember(id) { mutableStateOf(TextFieldValue(detail.title, TextRange(detail.title.length))) }
    var titleDirty by remember(id) { mutableStateOf(false) }
    var titleFocused by remember(id) { mutableStateOf(false) }
    var question by remember(id) { mutableStateOf<String?>(null) }
    val preview by worker.titlePreview.collectAsState()
    val focusManager = LocalFocusManager.current
    var notes by remember(id) { mutableStateOf(detail.notes) }
    var notesDirty by remember(id) { mutableStateOf(false) }
    var chooser by remember(id) { mutableStateOf<Chooser?>(null) }
    var addingItem by remember(id) { mutableStateOf(false) }
    LaunchedEffect(detail.title) {
        if (!titleDirty && title.text != detail.title) {
            title = TextFieldValue(detail.title, TextRange(detail.title.length))
        }
    }
    LaunchedEffect(detail.notes) {
        if (!notesDirty && notes != detail.notes) {
            notes = detail.notes
        }
    }
    val typedTitle by rememberUpdatedState(title)
    val typedNotes by rememberUpdatedState(notes)
    val isTitleDirty by rememberUpdatedState(titleDirty)
    val isNotesDirty by rememberUpdatedState(notesDirty)
    val saved by rememberUpdatedState(detail)
    DisposableEffect(id) {
        onDispose {
            val (t, n) = typedTitle.text.trim() to typedNotes
            val newTitle = isTitleDirty && t.isNotEmpty() && t != saved.title
            val newNotes = isNotesDirty && n != saved.notes
            if (newTitle || newNotes) {
                worker.change { core, at ->
                    // Not asked about: a new name's words stay text.
                    if (newTitle) core.edit(id, t, false, at)
                    if (newNotes) core.setNotes(id, n, at)
                }
            }
            worker.titlePreview.value = null
            onSigils(null)
        }
    }
    val field = MaterialTheme.typography.bodyLarge.copy(color = colors.foreground)
    // The meaning shows once the title changes: an unchanged one is only its words.
    val changed = title.text.trim() != detail.title
    val titleReadsLine = !detail.isProject && !inTrash

    fun typed(value: TextFieldValue) {
        if (value.text != title.text) titleDirty = true
        title = value
        question = null
        worker.previewTitle(id, value.text, value.selection.end)
    }

    val activeSigil = activeBareSigil(title)
    LaunchedEffect(titleReadsLine, titleFocused, activeSigil) {
        onSigils(if (titleReadsLine && titleFocused) SigilTarget(activeSigil) { typed(insertSigil(title, it)) } else null)
    }

    /** A tapped choice goes into the title in place of the words it completes or corrects. */
    fun take(choice: LineChoice) {
        val text = title.text
        val (start, end) = choice.start.toInt().coerceIn(0, text.length) to choice.end.toInt().coerceIn(0, text.length)
        val cursor = start + choice.text.length
        typed(TextFieldValue(text.substring(0, start) + choice.text + text.substring(end), TextRange(cursor)))
    }

    fun submitTitle(createNew: Boolean?) {
        val line = title.text.trim()
        if (line.isEmpty() || line == detail.title) return
        worker.edit(id, line, createNew) { result ->
            when (result) {
                is EditResult.Ask -> question = result.question
                is EditResult.Done -> {
                    question = null
                    titleDirty = false
                    title = TextFieldValue(result.title, TextRange(result.title.length))
                    focusManager.clearFocus()
                }
                EditResult.Nothing -> question = null
            }
        }
    }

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
                // A long title wraps, so all of it shows; Enter is Done, never a second line.
                onValueChange = { typed(it.copy(text = it.text.replace("\n", " "))) },
                singleLine = false,
                textStyle = field.copy(color = colors.bright, fontWeight = FontWeight.Bold),
                cursorBrush = SolidColor(colors.accent),
                visualTransformation = Spans(if (changed) preview?.spans.orEmpty() else emptyList(), colors),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { submitTitle(null) }),
                modifier = Modifier.weight(1f).onFocusChanged { titleFocused = it.isFocused }.testTag("open-title"),
            )
        }
        val words = lead() - frame
        if (changed) {
            // As under a new to-do: names a tap puts in, then what the title will do.
            val choices = preview?.choices.orEmpty()
            if (choices.isNotEmpty()) {
                FlowRow(Modifier.padding(start = words - 12.dp).testTag("open-choices")) {
                    for (choice in choices) FrameButton(choice.label, onClick = { take(choice) })
                }
            }
            val help = preview?.help
            if (!help.isNullOrEmpty()) {
                Text(help, color = colors.dim, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(start = words, bottom = 4.dp).testTag("open-meaning"))
            }
        }
        question?.let { q ->
            Column(Modifier.padding(start = words, top = 4.dp, bottom = 8.dp)) {
                Text(q, color = colors.bright, fontWeight = FontWeight.Bold)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    FrameButton("Keep as text", onClick = { submitTitle(false) })
                    FrameButton("Create", onClick = { submitTitle(true) }, main = true)
                }
            }
        }
        Box(Modifier.padding(start = words, bottom = 8.dp)) {
            if (notes.isEmpty()) Text("Notes", color = colors.dim)
            BasicTextField(
                value = notes,
                onValueChange = {
                    if (it != notes) notesDirty = true
                    notes = it
                },
                textStyle = field,
                cursorBrush = SolidColor(colors.accent),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                modifier = Modifier.fillMaxWidth().heightIn(min = 24.dp).testTag("open-notes").semantics { contentDescription = "Notes" },
            )
        }
        val links = remember(notes) { findLinks(notes) }
        if (links.isNotEmpty()) {
            val context = LocalContext.current
            FlowRow(
                modifier = Modifier.padding(start = words, bottom = 4.dp).testTag("open-links"),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                for (url in links) {
                    Row(
                        Modifier
                            .heightIn(min = Sizes.touch)
                            .clickable {
                                if ((url.startsWith("https://") || url.startsWith("http://")) && url.none { it.isISOControl() }) {
                                    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
                                }
                            }
                            .semantics { role = Role.Button; contentDescription = "Open $url" },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            "↗ ${linkLabel(url)}",
                            color = colors.accent,
                            style = MaterialTheme.typography.bodySmall,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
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
