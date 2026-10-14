package io.github.bttglc.omatodo

import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import android.content.Intent
import androidx.compose.ui.platform.LocalContext
import uniffi.omatodo_ffi.ExportFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.zIndex
import androidx.compose.foundation.clickable
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import uniffi.omatodo_ffi.Insert
import uniffi.omatodo_ffi.PaletteChoice
import uniffi.omatodo_ffi.PlaceRow

/** What a + dropped on home makes, or what the menu asked for: a project (in an area) or an area. */
private sealed interface Making {
    data class Project(val area: Long?, val areaName: String?) : Making
    data object Area : Making
}

/**
 * Home: the lists with their counts, then each area with its projects. Tap one to open it; drag
 * the + to make a project where it is dropped (in that area); long-press a project to move it.
 */
@Composable
fun HomeScreen(worker: CoreWorker, onSync: () -> Unit, onTheme: () -> Unit, onSettings: () -> Unit, share: (Intent) -> Unit) {
    val colors = LocalColors.current
    val places by worker.places.collectAsState()
    val problem by worker.problem.collectAsState()
    var menu by remember { mutableStateOf(false) }
    var making by remember { mutableStateOf<Making?>(null) }
    var exporting by remember { mutableStateOf(false) }
    val context = LocalContext.current.applicationContext
    var gap by remember { mutableStateOf<Int?>(null) }
    var lifting by remember { mutableStateOf<String?>(null) }
    val list = rememberLazyListState()
    var listTop by remember { mutableFloatStateOf(0f) }
    val gapLine = { at: Int ->
        Modifier.drawWithContent {
            drawContent()
            if (gap == at) drawRect(colors.accent, size = Size(size.width, 2.dp.toPx()))
        }
    }
    /** The area a project dropped in gap `k` goes to, and the project it follows. */
    fun dropIn(k: Int): Pair<Long?, Long?> {
        val above = places.getOrNull(k - 1) ?: return null to null
        val after = above.id.takeIf { it.startsWith("project:") }?.removePrefix("project:")?.toLongOrNull()
        return above.area to after
    }

    Box(Modifier.fillMaxSize().systemBarsPadding()) {
        Column(Modifier.fillMaxSize()) {
            TitleLine("omatodo", menu = {
                Box {
                    TitleButton("⋮", "Menu") { menu = true }
                    FrameMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        MenuItem("Search") { menu = false; worker.searching.value = true }
                        MenuRule()
                        MenuItem("New project") { menu = false; making = Making.Project(null, null) }
                        MenuItem("New area") { menu = false; making = Making.Area }
                        MenuRule()
                        MenuItem("Sync") { menu = false; onSync() }
                        MenuItem("Theme") { menu = false; onTheme() }
                        MenuItem("Export") { menu = false; exporting = true }
                        MenuItem("Settings") { menu = false; onSettings() }
                    }
                }
            })
            problem?.let { Text(it, color = colors.yellow, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = Sizes.edge)) }
            val density = LocalDensity.current
            val pull = remember(worker) { PullToSearch(density) { worker.searching.value = true } }
            LazyColumn(
                Modifier.weight(1f).fillMaxWidth().nestedScroll(pull).onGloballyPositioned { listTop = it.positionInRoot().y }.testTag("home"),
                state = list,
            ) {
                itemsIndexed(places, key = { _, place -> place.id }) { index, place ->
                    Column(gapLine(index).zIndex(if (lifting == place.id) 1f else 0f)) {
                        if (place.groupStart) Spacer(Modifier.height(16.dp))
                        val project = place.id.removePrefix("project:").toLongOrNull()?.takeIf { place.id.startsWith("project:") }
                        if (project == null) {
                            HomeRow(place) { worker.open(place.id) }
                        } else {
                            SwipeRow(
                                onRight = null,
                                onLeft = null,
                                onLift = { lifting = place.id },
                                onDragTo = { y -> gap = gapAt(list, listTop, places.size, y) },
                                onLetGo = { dropped ->
                                    val k = gap
                                    lifting = null
                                    gap = null
                                    if (dropped && k != null && places.getOrNull(k - 1)?.id != place.id) {
                                        val (area, after) = dropIn(k)
                                        worker.change { core, at -> core.placeProject(project, area, after, at) }
                                    }
                                },
                            ) { HomeRow(place) { worker.open(place.id) } }
                        }
                    }
                }
                item { Spacer(gapLine(places.size).fillMaxWidth().height(96.dp)) }
            }
        }
        UndoBar(worker, Modifier.align(Alignment.BottomStart).padding(end = 88.dp, bottom = 8.dp))
        // Tap: a new to-do in the Inbox. Drag: a new project where it is dropped.
        PlusButton(
            Modifier.align(Alignment.BottomEnd).padding(Sizes.edge),
            dropAt = { at -> Drop.Gap(gapAt(list, listTop, places.size, at.y)) },
            onTap = {
                worker.open("inbox")
                worker.typing.value = Typing("inbox", Insert.End)
            },
            onDrag = { over -> gap = (over as? Drop.Gap)?.index },
            onDrop = { over ->
                gap = null
                val k = (over as? Drop.Gap)?.index ?: return@PlusButton
                val area = dropIn(k).first
                making = Making.Project(area, places.firstOrNull { it.id == "area:$area" }?.title)
            },
        )
    }

    if (exporting) {
        fun offer(make: (uniffi.omatodo_ffi.Omatodo) -> Intent) {
            exporting = false
            worker.run(make, share)
        }
        FrameDialog(
            onDismissRequest = { exporting = false },
            title = "Export",
            text = {
                Column {
                    Text("Shared with the app you pick.", color = colors.dim, style = MaterialTheme.typography.bodySmall)
                    TextButton(onClick = { offer { core -> Share.export(context, core, ExportFormat.MARKDOWN, worker.clock.now()) } }) { Text("Markdown") }
                    TextButton(onClick = { offer { core -> Share.export(context, core, ExportFormat.JSON, worker.clock.now()) } }) { Text("JSON (for import on a computer)") }
                    TextButton(onClick = { offer { core -> Share.backup(context, core, worker.clock.now()) } }) { Text("Backup (the whole database)") }
                }
            },
            confirmButton = {},
            dismissButton = { TextButton(onClick = { exporting = false }) { Text("Cancel") } },
        )
    }

    when (val m = making) {
        is Making.Project -> NameDialog(if (m.areaName != null) "New project in ${m.areaName}" else "New project", "Create") { name ->
            making = null
            if (name != null) worker.run({ core -> core.addProject(name, m.area, worker.clock.now()) }) { id -> worker.open("project:$id") }
        }
        Making.Area -> NameDialog("New area", "Create") { name ->
            making = null
            if (name != null) worker.change { core, at -> core.addArea(name, at) }
        }
        null -> {}
    }
}

@Composable
private fun HomeRow(place: PlaceRow, onOpen: () -> Unit) {
    val colors = LocalColors.current
    val project = place.id.startsWith("project:")
    val area = place.id.startsWith("area:")
    Row(
        Modifier.fillMaxWidth().heightIn(min = Sizes.placeHeight).background(colors.background).clickable(onClick = onOpen)
            .padding(start = (24 * place.depth.toInt()).dp, end = Sizes.edge).testTag("place-${place.id}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when {
            project -> {
                val done = place.done.toInt()
                val total = done + place.count.toInt()
                LeadGlyph(Glyphs.progress(done, total), colors.accent, Modifier.semantics { contentDescription = "$done of $total done" }, fontSize = Sizes.placeGlyph)
            }
            area -> LeadGlyph(Glyphs.AREA, colors.dim, name = "area", fontSize = Sizes.placeGlyph)
            else -> LeadGlyph(Glyphs.list(place.id), colors.listColor(place.id), name = place.id, fontSize = Sizes.placeGlyph)
        }
        Text(
            place.title,
            style = placeStyle(),
            color = if (area) colors.bright else colors.foreground,
            fontWeight = if (area) FontWeight.Bold else FontWeight.Normal,
            modifier = Modifier.weight(1f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (place.count > 0u) Text(place.count.toString(), color = colors.dim, style = placeStyle())
    }
}

/** Settings › Theme: follow the computer, a light and a dark palette with the phone, or one palette. */
@Composable
fun ThemeSettings(worker: CoreWorker, onClose: () -> Unit) {
    var names by remember { mutableStateOf<List<String>>(emptyList()) }
    var choice by remember { mutableStateOf<PaletteChoice>(PaletteChoice.Follow) }
    LaunchedEffect(worker) {
        worker.run({ core -> core.paletteNames() to core.paletteChoice() }) { (n, c) -> names = n; choice = c }
    }
    fun change(act: (uniffi.omatodo_ffi.Omatodo) -> Unit) {
        worker.run({ core -> act(core); core.paletteChoice() }) { choice = it; worker.refresh() }
    }
    PaletteList(
        names, choice, onClose = onClose,
        onChoose = { name -> change { core -> core.choosePalette(name) } },
        onPair = { change { core -> core.startPalettePair() } },
        onPairSide = { light, name ->
            val pair = choice as? PaletteChoice.Pair ?: return@PaletteList
            change { core -> core.choosePalettePair(if (light) name else pair.light, if (light) pair.dark else name) }
        },
    )
}

/**
 * The theme choices: follow the computer (`onChoose(null)`), the light and dark pair with its two
 * rows, or one of the computer's palettes; the one in use ticked.
 */
@Composable
fun PaletteList(
    names: List<String>,
    choice: PaletteChoice,
    onClose: () -> Unit,
    onChoose: (String?) -> Unit,
    onPair: () -> Unit = {},
    onPairSide: (light: Boolean, name: String) -> Unit = { _, _ -> },
) {
    val colors = LocalColors.current
    var side by remember { mutableStateOf<Boolean?>(null) }
    Column(Modifier.fillMaxSize().systemBarsPadding().testTag("theme")) {
        TitleLine("Theme", onBack = onClose)
        // Following the computer, the pair and each palette are one choice.
        LazyColumn(Modifier.selectableGroup()) {
            item { Choice("Follow the computer", chosen = choice == PaletteChoice.Follow) { onChoose(null) } }
            item { Choice("Light and dark with the phone", chosen = choice is PaletteChoice.Pair) { onPair() } }
            (choice as? PaletteChoice.Pair)?.let { pair ->
                item { PairSide("Light", pair.light, Modifier.testTag("pair-light")) { side = true } }
                item { PairSide("Dark", pair.dark, Modifier.testTag("pair-dark")) { side = false } }
            }
            if (names.isEmpty()) {
                item {
                    Text(
                        "The computer's palettes arrive here once this phone syncs with it.",
                        color = colors.dim, style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(start = lead(), end = Sizes.edge, top = 8.dp, bottom = 8.dp),
                    )
                }
            }
            // Each palette is another choice in the same list: no subhead splits it.
            items(names) { name -> Choice(name, chosen = choice == PaletteChoice.One(name)) { onChoose(name) } }
        }
    }
    side?.let { light ->
        FrameDialog(
            onDismissRequest = { side = null },
            title = if (light) "Light" else "Dark",
            text = {
                Column(Modifier.selectableGroup()) {
                    val pair = choice as? PaletteChoice.Pair
                    val now = if (light) pair?.light else pair?.dark
                    for (name in names) Choice(name, chosen = name == now, inset = Sizes.edge) { side = null; onPairSide(light, name) }
                }
            },
            confirmButton = {},
            dismissButton = { TextButton(onClick = { side = null }) { Text("Cancel") } },
        )
    }
}

/** One side of the pair: its name, a tap to choose another. */
@Composable
private fun PairSide(label: String, name: String, modifier: Modifier, onTap: () -> Unit) {
    val colors = LocalColors.current
    Row(
        modifier.fillMaxWidth().heightIn(min = Sizes.touch).clickable(onClick = onTap).padding(start = lead() + 24.dp, end = Sizes.edge),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = colors.foreground, modifier = Modifier.weight(1f))
        Text(name.ifEmpty { "None yet" }, color = if (name.isEmpty()) colors.dim else colors.accent)
    }
}

@Composable
private fun Choice(title: String, chosen: Boolean, inset: Dp = 0.dp, onChoose: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().heightIn(min = Sizes.touch).selectable(selected = chosen, role = Role.RadioButton, onClick = onChoose).padding(end = Sizes.edge),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioMark(chosen, inset)
        Text(title, color = colors.foreground, modifier = Modifier.weight(1f))
    }
}
