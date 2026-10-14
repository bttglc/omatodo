package io.github.bttglc.omatodo

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Text
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import uniffi.omatodo_ffi.FindRow

/** Pulling a list down past its top (by about 80dp) opens search. */
class PullToSearch(density: Density, private val onPull: () -> Unit) : NestedScrollConnection {
    private val far = with(density) { 80.dp.toPx() }
    private var pulled = 0f

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (source != NestedScrollSource.UserInput) return Offset.Zero
        pulled = if (available.y > 0f) pulled + available.y else 0f
        if (pulled > far) {
            pulled = 0f
            onPull()
        }
        return Offset.Zero
    }

    override suspend fun onPreFling(available: Velocity): Velocity {
        pulled = 0f
        return Velocity.Zero
    }
}

/**
 * Search everything (lists, to-dos, projects, areas, tags, headings), best first as the computer's
 * Find ranks it, matched letters lit; "Search further" also reads notes and checklists.
 */
@Composable
fun SearchScreen(worker: CoreWorker) {
    val colors = LocalColors.current
    var query by remember { mutableStateOf("") }
    var further by remember { mutableStateOf(false) }
    var found by remember { mutableStateOf<List<FindRow>>(emptyList()) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    LaunchedEffect(query, further) {
        if (query.isBlank()) found = emptyList()
        else worker.run({ core -> core.search(query, further, worker.clock.now()) }) { found = it }
    }

    Column(Modifier.fillMaxSize().systemBarsPadding().imePadding()) {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            // The terminal's prompt, as in quick entry.
            Text(" › ", color = colors.accent, fontWeight = FontWeight.Bold)
            Box(Modifier.weight(1f).padding(vertical = 12.dp)) {
                if (query.isEmpty()) Text("Search", color = colors.dim)
                BasicTextField(
                    value = query,
                    onValueChange = { query = it; further = false },
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = colors.bright),
                    cursorBrush = SolidColor(colors.accent),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus).testTag("search-field"),
                )
            }
            Box(
                Modifier.size(48.dp).clickable { worker.searching.value = false }.semantics { contentDescription = "Close search" },
                contentAlignment = Alignment.Center,
            ) { Text("✕", color = colors.dim) }
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth().testTag("search-results")) {
            items(found) { row ->
                Column(Modifier.fillMaxWidth().clickable { worker.goTo(row) }.padding(horizontal = Sizes.edge, vertical = Sizes.rowPadding)) {
                    Text(lit(row.label, row.lit, colors), color = colors.foreground)
                    if (row.hint.isNotEmpty()) Text(row.hint, color = colors.dim, style = MaterialTheme.typography.bodySmall)
                }
            }
            if (query.isNotBlank() && !further) {
                item {
                    TextButton(onClick = { further = true }, modifier = Modifier.padding(horizontal = 8.dp)) {
                        Text("Search further (notes and checklists)")
                    }
                }
            }
            if (query.isNotBlank() && further && found.isEmpty()) {
                item { Text("Nothing found", color = colors.dim, modifier = Modifier.padding(Sizes.edge)) }
            }
        }
    }
}

/** A label with its matched letters (UTF-16 positions, as the core gives them) bold and in the accent. */
private fun lit(label: String, at: List<UInt>, colors: OmatodoColors): AnnotatedString = buildAnnotatedString {
    append(label)
    for (i in at.map { it.toInt() }.filter { it < label.length }) {
        val end = if (Character.isHighSurrogate(label[i]) && i + 1 < label.length) i + 2 else i + 1
        addStyle(SpanStyle(color = colors.accent, fontWeight = FontWeight.Bold), i, end)
    }
}
