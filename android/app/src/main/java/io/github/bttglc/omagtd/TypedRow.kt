package io.github.bttglc.omagtd

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uniffi.omagtd_ffi.AddResult
import uniffi.omagtd_ffi.Insert
import uniffi.omagtd_ffi.SpanView

/**
 * A new to-do typed as a row where it will go: the parser colors what it recognizes and the line
 * under it says what it means. Done adds it and opens a fresh row just after it; an empty Done,
 * Back or ✕ closes it.
 */
@Composable
fun TypedRow(worker: CoreWorker, typing: Typing, hint: String) {
    val colors = LocalColors.current
    var field by remember { mutableStateOf(TextFieldValue(typing.text, TextRange(typing.text.length))) }
    var question by remember { mutableStateOf<String?>(null) }
    val preview by worker.preview.collectAsState()
    val focus = remember { FocusRequester() }
    val typed = field.text
    LaunchedEffect(Unit) {
        focus.requestFocus()
        if (typing.text.isNotEmpty()) worker.preview(typing.text, typing.text.length, typing.place)
    }

    fun close() {
        worker.typing.value = null
        worker.preview.value = null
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

    Column(Modifier.fillMaxWidth().background(colors.raised).padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 8.dp).testTag("typed-row")) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
                Box(Modifier.size(20.dp).border(1.5.dp, colors.dim, CircleShape))
            }
            Box(Modifier.weight(1f).padding(vertical = 8.dp)) {
                if (typed.isEmpty()) Text(hint, color = colors.dim)
                BasicTextField(
                    value = field,
                    onValueChange = {
                        field = it
                        question = null
                        worker.preview(it.text, it.selection.end, typing.place)
                    },
                    singleLine = true,
                    textStyle = TextStyle(color = colors.foreground, fontSize = 16.sp),
                    cursorBrush = SolidColor(colors.accent),
                    visualTransformation = Spans(if (typed.isEmpty()) emptyList() else preview?.spans ?: emptyList(), colors),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { submit(null) }),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
            }
            Box(
                Modifier.size(48.dp).clickable { close() }.semantics { contentDescription = "Close the new to-do" },
                contentAlignment = Alignment.Center,
            ) { Text("✕", color = colors.dim) }
        }
        val help = if (typed.isEmpty()) null else preview?.help
        if (!help.isNullOrEmpty()) {
            Text(help, color = colors.dim, fontSize = 13.sp, modifier = Modifier.padding(start = 48.dp, end = 12.dp).testTag("meaning"))
        }
        question?.let { q ->
            Row(Modifier.padding(start = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(q, color = colors.bright, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
                TextButton(onClick = { submit(true) }) { Text("Create") }
                TextButton(onClick = { submit(false) }) { Text("Keep as text") }
            }
        }
    }
}

/** The line's recognized words in their colors (the core's spans, in UTF-16 positions). */
class Spans(private val spans: List<SpanView>, private val colors: OmagtdColors) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val styled = AnnotatedString.Builder(text).apply {
            for (span in spans) {
                val (start, end) = span.start.toInt() to span.end.toInt()
                if (start < end && end <= text.length) {
                    val color = when (span.kind) {
                        "project" -> colors.accent
                        "area" -> colors.magenta
                        "tag" -> colors.cyan
                        else -> colors.yellow
                    }
                    addStyle(SpanStyle(color = color), start, end)
                }
            }
        }.toAnnotatedString()
        return TransformedText(styled, OffsetMapping.Identity)
    }
}
