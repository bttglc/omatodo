package io.github.bttglc.omagtd

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import uniffi.omagtd_ffi.AddResult
import uniffi.omagtd_ffi.DoneResult
import uniffi.omagtd_ffi.RowKind
import uniffi.omagtd_ffi.RowView
import uniffi.omagtd_ffi.SpanView

/** The whole phone app: a list, its Places, and the capture bar. */
@Composable
fun OmagtdApp(worker: CoreWorker) {
    val palette by worker.palette.collectAsState()
    val colors = colorsFrom(palette, isSystemInDarkTheme())
    val setUp by worker.setUp.collectAsState()
    val question by worker.question.collectAsState()
    var settings by remember { mutableStateOf(false) }
    var settingUp by remember { mutableStateOf(false) }
    LaunchedEffect(worker) {
        worker.refresh()
        worker.sync()
        while (true) {
            delay(30_000)
            worker.refresh()
            worker.sync()
        }
    }
    CompositionLocalProvider(LocalColors provides colors) {
        MaterialTheme(colorScheme = colors.scheme) {
            Box(Modifier.fillMaxSize().background(colors.background)) {
                when {
                    !setUp -> SetupScreen(worker)
                    settingUp -> SetupScreen(worker, startAt = true)
                    settings -> SyncSettings(worker, onClose = { settings = false }, onSetUp = { settingUp = true })
                    else -> Screen(worker, onSync = { settings = true })
                }
                question?.let { q -> QuestionDialog(q) { key -> worker.answer(key) } }
            }
        }
    }
    LaunchedEffect(worker.sync.collectAsState().value) {
        if (worker.sync.value is uniffi.omagtd_ffi.SyncSetup.On) settingUp = false
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Screen(worker: CoreWorker, onSync: () -> Unit) {
    val colors = LocalColors.current
    val screen by worker.screen.collectAsState()
    val places by worker.places.collectAsState()
    val offer by worker.offer.collectAsState()
    val problem by worker.problem.collectAsState()
    var showPlaces by remember { mutableStateOf(false) }
    var closing by remember { mutableStateOf<Pair<Long, String>?>(null) }
    val snackbar = remember { SnackbarHostState() }

    LaunchedEffect(offer) {
        val message = offer ?: return@LaunchedEffect
        val result = snackbar.showSnackbar(message, actionLabel = "Undo", duration = SnackbarDuration.Short)
        if (result == SnackbarResult.ActionPerformed) worker.undo()
        worker.offer.value = null
    }

    Column(Modifier.fillMaxSize().systemBarsPadding().imePadding()) {
        Text(
            screen?.title ?: "",
            color = colors.bright,
            fontWeight = FontWeight.Bold,
            fontSize = 22.sp,
            modifier = Modifier.fillMaxWidth().clickable { showPlaces = true }.padding(horizontal = 20.dp, vertical = 16.dp).testTag("list-title"),
        )
        problem?.let { Text(it, color = colors.yellow, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 20.dp)) }
        LazyColumn(Modifier.weight(1f).fillMaxWidth()) {
            items(screen?.rows ?: emptyList()) { row ->
                ListRow(row) { done ->
                    worker.setDone(row.id, done, confirmed = false) { result ->
                        if (result is DoneResult.Ask) closing = row.id to result.question
                    }
                }
            }
        }
        screen?.addHint?.let { hint -> CaptureBar(worker, hint) }
        SnackbarHost(snackbar)
    }

    if (showPlaces) {
        ModalBottomSheet(onDismissRequest = { showPlaces = false }, containerColor = colors.raised) {
            LazyColumn(Modifier.padding(bottom = 24.dp)) {
                items(places) { place ->
                    if (place.groupStart) Spacer(Modifier.height(12.dp))
                    Row(
                        Modifier.fillMaxWidth().height(48.dp).clickable {
                            showPlaces = false
                            worker.open(place.id)
                        }.padding(start = (20 + 20 * place.depth.toInt()).dp, end = 20.dp).testTag("place-${place.id}"),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(place.title, color = colors.foreground, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (place.count > 0u) Text(place.count.toString(), color = colors.dim)
                    }
                }
                item {
                    Spacer(Modifier.height(12.dp))
                    Row(
                        Modifier.fillMaxWidth().height(48.dp).clickable {
                            showPlaces = false
                            onSync()
                        }.padding(horizontal = 20.dp).testTag("place-sync"),
                        verticalAlignment = Alignment.CenterVertically,
                    ) { Text("Sync", color = colors.dim) }
                }
            }
        }
    }

    closing?.let { (id, question) ->
        AlertDialog(
            onDismissRequest = { closing = null },
            text = { Text(question) },
            confirmButton = {
                TextButton(onClick = {
                    closing = null
                    worker.setDone(id, done = true, confirmed = true)
                }) { Text("Complete all") }
            },
            dismissButton = { TextButton(onClick = { closing = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun ListRow(row: RowView, onToggle: (Boolean) -> Unit) {
    val colors = LocalColors.current
    when (row.kind) {
        RowKind.HEADER -> Text(
            row.title, color = colors.accent, fontWeight = FontWeight.Bold,
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 6.dp),
        )
        RowKind.EMPTY -> Text(row.title, color = colors.dim, modifier = Modifier.fillMaxWidth().padding(32.dp))
        RowKind.INFO -> Text(row.title, color = colors.dim, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp))
        RowKind.TASK -> Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val verb = if (row.done) "Reopen" else "Complete"
            Box(
                Modifier.size(48.dp).clickable { onToggle(!row.done) }.semantics { contentDescription = "$verb ${row.title}" },
                contentAlignment = Alignment.Center,
            ) {
                val ring = if (row.isProject) colors.accent else colors.dim
                Box(
                    Modifier.size(20.dp).border(1.5.dp, ring, CircleShape)
                        .background(if (row.done) colors.dim else colors.background, CircleShape),
                )
            }
            Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
                Row {
                    row.timed?.let { Text("$it ", color = colors.accent) }
                    Text(
                        row.title,
                        color = if (row.done) colors.dim else colors.foreground,
                        fontWeight = if (row.isProject) FontWeight.Bold else FontWeight.Normal,
                    )
                }
                if (row.detail.isNotEmpty()) Text(row.detail, color = colors.dim, fontSize = 13.sp)
            }
        }
    }
}

/** The line's recognized words in their colors (the core's spans, in UTF-16 positions). */
private class Spans(val spans: List<SpanView>, val colors: OmagtdColors) : VisualTransformation {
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

@Composable
private fun CaptureBar(worker: CoreWorker, hint: String) {
    val colors = LocalColors.current
    var field by remember { mutableStateOf(TextFieldValue("")) }
    var question by remember { mutableStateOf<String?>(null) }
    val preview by worker.preview.collectAsState()
    val typed = field.text

    fun submit(createNew: Boolean?) {
        val line = field.text
        if (line.isBlank()) return
        worker.add(line, createNew) { result ->
            when (result) {
                is AddResult.Ask -> question = result.question
                is AddResult.Added -> {
                    question = null
                    field = TextFieldValue("")
                    worker.preview.value = null
                }
                AddResult.Nothing -> question = null
            }
        }
    }

    Column(Modifier.fillMaxWidth().background(colors.raised).padding(horizontal = 12.dp, vertical = 8.dp)) {
        question?.let { q ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(q, color = colors.bright, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
                TextButton(onClick = { submit(true) }) { Text("Create") }
                TextButton(onClick = { submit(false) }) { Text("Keep as text") }
            }
        }
        TextField(
            value = field,
            onValueChange = {
                field = it
                question = null
                worker.preview(it.text, it.selection.end)
            },
            placeholder = { Text(hint, color = colors.dim) },
            singleLine = true,
            visualTransformation = Spans(if (typed.isEmpty()) emptyList() else preview?.spans ?: emptyList(), colors),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { submit(null) }),
            colors = TextFieldDefaults.colors(
                focusedContainerColor = colors.raised, unfocusedContainerColor = colors.raised,
                focusedTextColor = colors.foreground, unfocusedTextColor = colors.foreground,
                cursorColor = colors.accent, focusedIndicatorColor = colors.accent, unfocusedIndicatorColor = colors.muted,
            ),
            modifier = Modifier.fillMaxWidth(),
        )
        val help = if (typed.isEmpty()) null else preview?.help
        if (!help.isNullOrEmpty()) {
            Text(help, color = colors.dim, fontSize = 13.sp, modifier = Modifier.padding(top = 4.dp, start = 4.dp).testTag("meaning"))
        } else {
            Spacer(Modifier.width(1.dp).height(4.dp))
        }
    }
}
