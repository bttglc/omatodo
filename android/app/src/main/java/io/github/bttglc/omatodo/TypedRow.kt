package io.github.bttglc.omatodo

import uniffi.omatodo_ffi.LineChoice
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Insert
import uniffi.omatodo_ffi.SpanView

/** Connects an active to-do line field to the sigil bar docked above the keyboard. */
data class SigilTarget(val active: Char? = null, val onInsert: (Char) -> Unit)

private val markerSigils = setOf('+', '%', '#')

/** Whether the cursor sits right after a bare marker (`+`, `%`, `#`) with nothing typed after it yet. */
fun activeBareSigil(value: TextFieldValue): Char? {
    if (!value.selection.collapsed) return null
    val text = value.text
    val cursor = value.selection.start.coerceIn(0, text.length)
    if (cursor < 1) return null
    val prev = text[cursor - 1]
    if (prev !in markerSigils) return null
    val wordStart = cursor == 1 || text[cursor - 2].isWhitespace()
    val wordEnd = cursor == text.length || text[cursor].isWhitespace()
    return if (wordStart && wordEnd) prev else null
}

/** Whether the text before the cursor has an unclosed quote (as `core::domain::title::split_words` reads them). */
private fun inQuotes(before: String): Boolean {
    var open = false
    for (c in before) {
        if (!open && (c == '"' || c == '“')) open = true
        else if (open && (c == '"' || c == '”')) open = false
    }
    return open
}

/**
 * Inserts `+`, `%`, `#` or `"` into a typed to-do line at the cursor:
 * - auto-spaces after a word;
 * - tapping another marker right after a bare `+`, `%` or `#` switches it in place, and tapping
 *   the same one toggles it off;
 * - `"` wraps a selection, closes an open quote without a leading space, or opens a new quote.
 */
fun insertSigil(value: TextFieldValue, sigil: Char): TextFieldValue {
    val text = value.text
    val start = value.selection.min.coerceIn(0, text.length)
    val end = value.selection.max.coerceIn(0, text.length)
    val before = text.substring(0, start)
    val selected = text.substring(start, end)
    val after = text.substring(end)

    if (sigil == '"') {
        if (start < end) {
            val changed = "$before\"$selected\"$after"
            return TextFieldValue(changed, TextRange(start + selected.length + 2))
        }
        val lead = if (!inQuotes(before) && before.isNotEmpty() && !before.last().isWhitespace()) " " else ""
        val inserted = "$lead\""
        return TextFieldValue(before + inserted + after, TextRange(start + inserted.length))
    }

    val bare = activeBareSigil(value)
    if (bare != null) {
        if (bare == sigil) {
            val without = text.substring(0, start - 1)
            val collapse = without.isNotEmpty() && without.last().isWhitespace() && after.isNotEmpty() && after.first().isWhitespace()
            val changed = without + if (collapse) after.substring(1) else after
            return TextFieldValue(changed, TextRange(start - 1))
        }
        val changed = text.substring(0, start - 1) + sigil + after
        return TextFieldValue(changed, TextRange(start))
    }

    val lead = if (before.isNotEmpty() && !before.last().isWhitespace()) " " else ""
    val inserted = "$lead$sigil"
    return TextFieldValue(before + inserted + after, TextRange(start + inserted.length))
}

/**
 * Quick-insert sigil bar docked above the keyboard while typing a to-do line: `+` (project),
 * `%` (area), `#` (tag) and `"` (quotes), each in its own palette color.
 */
@Composable
fun SigilBar(active: Char?, onInsert: (Char) -> Unit, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    val items = listOf(
        Triple('+', colors.blue, "Insert project marker" to "insert-project"),
        Triple('%', colors.yellow, "Insert area marker" to "insert-area"),
        Triple('#', colors.magenta, "Insert tag marker" to "insert-tag"),
        Triple('"', colors.green, "Insert quotes" to "insert-quote"),
    )
    Column(modifier.fillMaxWidth().background(colors.raised).testTag("sigil-bar")) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(colors.muted))
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            for ((sigil, color, meta) in items) {
                val (description, tag) = meta
                Box(
                    Modifier
                        .weight(1f)
                        .heightIn(min = Sizes.touch)
                        .background(if (active == sigil) colors.selection else colors.raised)
                        .clickable { onInsert(sigil) }
                        .semantics {
                            role = Role.Button
                            contentDescription = description
                        }
                        .testTag(tag),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(sigil.toString(), color = color, fontWeight = FontWeight.Bold)
                }
            }
        }
    }
}

/**
 * A new to-do typed as a row where it will go: the parser colors what it recognizes and the line
 * under it says what it means. Done adds it and opens a fresh row just after it; an empty Done,
 * Back or ✕ closes it.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TypedRow(worker: CoreWorker, typing: Typing, hint: String, onSigils: (SigilTarget?) -> Unit = {}) {
    val colors = LocalColors.current
    var field by remember { mutableStateOf(TextFieldValue(typing.text, TextRange(typing.text.length))) }
    var question by remember { mutableStateOf<String?>(null) }
    val preview by worker.preview.collectAsState()
    val focus = remember { FocusRequester() }
    val currentTyping by rememberUpdatedState(typing)
    val typed = field.text
    LaunchedEffect(Unit) {
        focus.requestFocus()
        if (typing.text.isNotEmpty()) worker.preview(typing.text, typing.text.length, typing.place)
    }

    fun close() {
        worker.typing.value = null
        worker.preview.value = null
    }

    /** Inserts a sigil from the bar above the keyboard and refreshes completions right away. */
    fun insert(sigil: Char) {
        val next = insertSigil(field, sigil)
        field = next
        question = null
        worker.preview(next.text, next.selection.end, currentTyping.place)
        focus.requestFocus()
    }

    val activeSigil = activeBareSigil(field)
    LaunchedEffect(activeSigil) { onSigils(SigilTarget(activeSigil, ::insert)) }
    DisposableEffect(Unit) { onDispose { onSigils(null) } }

    /** A tapped choice goes into the line in place of the words it completes or corrects. */
    fun take(choice: LineChoice) {
        val text = field.text
        val (start, end) = choice.start.toInt().coerceIn(0, text.length) to choice.end.toInt().coerceIn(0, text.length)
        val changed = text.substring(0, start) + choice.text + text.substring(end)
        val cursor = start + choice.text.length
        field = TextFieldValue(changed, TextRange(cursor))
        question = null
        worker.preview(changed, cursor, typing.place)
        focus.requestFocus()
    }

    fun submit(createNew: Boolean?) {
        val line = field.text
        if (line.isBlank()) return close()
        worker.insert(line, typing.place, typing.position, createNew) { result ->
            when (result) {
                is AddResult.Ask -> question = result.question
                is AddResult.Added -> {
                    question = null
                    field = TextFieldValue("")
                    worker.preview.value = null
                    // The next one goes just after it, when it was added to the list shown.
                    val shown = typing.place == worker.place.value
                    worker.typing.value = typing.copy(position = if (shown) Insert.After(result.id) else typing.position, text = "")
                }
                AddResult.Nothing -> question = null
            }
        }
    }

    Column(Modifier.fillMaxWidth().background(colors.raised).padding(end = 4.dp, top = 4.dp, bottom = 8.dp).testTag("typed-row")) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            CheckCell(Glyphs.CHECK_OPEN, colors.accent, description = null, onClick = null)
            Box(Modifier.weight(1f).padding(vertical = 8.dp)) {
                if (typed.isEmpty()) Text(hint, color = colors.dim)
                BasicTextField(
                    value = field,
                    // Wrap long lines so the whole typed to-do stays visible; Done submits, never a second line.
                    onValueChange = {
                        val clean = if ('\n' in it.text) it.copy(text = it.text.replace("\n", " ")) else it
                        field = clean
                        question = null
                        worker.preview(clean.text, clean.selection.end, typing.place)
                    },
                    singleLine = false,
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = colors.bright),
                    cursorBrush = SolidColor(colors.accent),
                    visualTransformation = Spans(if (typed.isEmpty()) emptyList() else preview?.spans ?: emptyList(), colors),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { submit(null) }),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
            }
            Box(
                Modifier.size(48.dp).clickable { close() }.semantics { contentDescription = "Close the new to-do" },
                contentAlignment = Alignment.Center,
            ) { Text("✕", color = colors.dim) }
        }
        // What a tap can put in the line: names to complete the word to, or what a typo meant.
        val choices = if (typed.isEmpty()) emptyList() else preview?.choices ?: emptyList()
        if (choices.isNotEmpty()) {
            FlowRow(Modifier.padding(start = lead() - 12.dp, end = Sizes.edge).testTag("choices")) {
                for (choice in choices) FrameButton(choice.label, onClick = { take(choice) })
            }
        }
        val help = if (typed.isEmpty()) null else preview?.help
        if (!help.isNullOrEmpty()) {
            Text(help, color = colors.dim, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(start = lead(), end = Sizes.edge).testTag("meaning"))
        }
        question?.let { q ->
            // The question on its own line, its answers under it, the main one last and bold, as in a dialog.
            Column(Modifier.padding(start = lead(), top = 4.dp)) {
                Text(q, color = colors.bright, fontWeight = FontWeight.Bold)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    FrameButton("Keep as text", onClick = { submit(false) })
                    FrameButton("Create", onClick = { submit(true) }, main = true)
                }
            }
        }
    }
}

/**
 * The line's recognized words in their colors (the core's spans, in UTF-16 positions). Equal while
 * the spans are: a new transform on every keystroke made the field redo its work each time, and
 * fast typing lost letters.
 */
data class Spans(private val spans: List<SpanView>, private val colors: OmatodoColors) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val styled = AnnotatedString.Builder(text).apply {
            for (span in spans) {
                val (start, end) = span.start.toInt() to span.end.toInt()
                if (start < end && end <= text.length) {
                    val color = when (span.kind) {
                        // As the terminal colors the typed line.
                        "project", "area" -> colors.accent
                        "tag" -> colors.magenta
                        else -> colors.green
                    }
                    addStyle(SpanStyle(color = color), start, end)
                }
            }
        }.toAnnotatedString()
        return TransformedText(styled, OffsetMapping.Identity)
    }
}
