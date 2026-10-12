package io.github.bttglc.omagtd

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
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
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uniffi.omagtd_ffi.Insert
import uniffi.omagtd_ffi.PlaceRow

/** Home: the lists with their counts, then each area with its projects. Tap one to open it. */
@Composable
fun HomeScreen(worker: CoreWorker, onSync: () -> Unit, onTheme: () -> Unit) {
    val colors = LocalColors.current
    val places by worker.places.collectAsState()
    val problem by worker.problem.collectAsState()
    var menu by remember { mutableStateOf(false) }

    Box(Modifier.fillMaxSize().systemBarsPadding()) {
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.fillMaxWidth().padding(start = 20.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("omagtd", color = colors.bright, fontWeight = FontWeight.Bold, fontSize = 22.sp, modifier = Modifier.weight(1f))
                Box {
                    Box(
                        Modifier.size(48.dp).clickable { menu = true }.semantics { contentDescription = "Menu" },
                        contentAlignment = Alignment.Center,
                    ) { Text("⋮", color = colors.accent, fontSize = 22.sp) }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(text = { Text("Search") }, onClick = { menu = false; worker.searching.value = true })
                        DropdownMenuItem(text = { Text("Sync") }, onClick = { menu = false; onSync() })
                        DropdownMenuItem(text = { Text("Theme") }, onClick = { menu = false; onTheme() })
                    }
                }
            }
            problem?.let { Text(it, color = colors.yellow, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 20.dp)) }
            val density = LocalDensity.current
            val pull = remember(worker) { PullToSearch(density) { worker.searching.value = true } }
            LazyColumn(Modifier.weight(1f).fillMaxWidth().nestedScroll(pull).testTag("home")) {
                items(places, key = { it.id }) { place ->
                    if (place.groupStart) Spacer(Modifier.height(16.dp))
                    HomeRow(place) { worker.open(place.id) }
                }
                item { Spacer(Modifier.height(96.dp)) }
            }
        }
        // Tap: a new to-do in the Inbox.
        PlusButton(
            Modifier.align(Alignment.BottomEnd).padding(20.dp),
            dropAt = { null },
            onTap = {
                worker.open("inbox")
                worker.typing.value = Typing("inbox", Insert.End)
            },
            onDrag = {},
            onDrop = {},
        )
    }
}

@Composable
private fun HomeRow(place: PlaceRow, onOpen: () -> Unit) {
    val colors = LocalColors.current
    val project = place.id.startsWith("project:")
    val area = place.id.startsWith("area:")
    Row(
        Modifier.fillMaxWidth().height(48.dp).clickable(onClick = onOpen)
            .padding(start = (20 + 24 * place.depth.toInt()).dp, end = 20.dp).testTag("place-${place.id}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (project) {
            Progress(place.done.toInt(), place.done.toInt() + place.count.toInt())
            Spacer(Modifier.width(12.dp))
        }
        Text(
            place.title,
            color = if (area) colors.bright else colors.foreground,
            fontWeight = if (area) FontWeight.Bold else FontWeight.Normal,
            modifier = Modifier.weight(1f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (place.count > 0u) Text(place.count.toString(), color = colors.dim)
    }
}

/** How far along a project is: a ring filling as its to-dos are done. */
@Composable
private fun Progress(done: Int, total: Int) {
    val colors = LocalColors.current
    Box(
        Modifier.size(18.dp).border(1.5.dp, colors.accent, CircleShape).padding(3.dp)
            .semantics { contentDescription = "$done of $total done" },
    ) {
        Canvas(Modifier.fillMaxSize()) {
            if (total > 0 && done > 0) drawArc(colors.accent, -90f, 360f * done / total, useCenter = true)
        }
    }
}

/** Settings › Theme: the computer's palettes, or follow the computer's own choice. */
@Composable
fun ThemeSettings(worker: CoreWorker, onClose: () -> Unit) {
    val palette by worker.palette.collectAsState()
    var names by remember { mutableStateOf<List<String>>(emptyList()) }
    LaunchedEffect(worker) { worker.run({ core -> core.paletteNames() }) { names = it } }
    PaletteList(names, current = palette?.name, onClose = onClose) { name ->
        worker.run({ core -> core.choosePalette(name) }) { worker.refresh() }
    }
}

/** The palettes to choose from (`null`: follow the computer), the one in use ticked. */
@Composable
fun PaletteList(names: List<String>, current: String?, onClose: () -> Unit, onChoose: (String?) -> Unit) {
    val colors = LocalColors.current
    Column(Modifier.fillMaxSize().systemBarsPadding().padding(horizontal = 24.dp).testTag("theme")) {
        Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Theme", color = colors.bright, fontWeight = FontWeight.Bold, fontSize = 22.sp, modifier = Modifier.weight(1f))
            TextButton(onClick = onClose) { Text("Close") }
        }
        LazyColumn {
            item { Choice("Follow the computer", chosen = false) { onChoose(null) } }
            if (names.isEmpty()) {
                item {
                    Text(
                        "The computer's palettes arrive here once this phone syncs with it.",
                        color = colors.dim, fontSize = 13.sp, modifier = Modifier.padding(vertical = 8.dp),
                    )
                }
            }
            items(names) { name -> Choice(name, chosen = current == name) { onChoose(name) } }
        }
    }
}

@Composable
private fun Choice(title: String, chosen: Boolean, onChoose: () -> Unit) {
    val colors = LocalColors.current
    Row(Modifier.fillMaxWidth().height(48.dp).clickable(onClick = onChoose), verticalAlignment = Alignment.CenterVertically) {
        Text(title, color = colors.foreground, fontWeight = if (chosen) FontWeight.Bold else FontWeight.Normal, modifier = Modifier.weight(1f))
        if (chosen) Text("✓", color = colors.accent)
    }
}
