package io.github.bttglc.omagtd

import android.content.Intent
import androidx.compose.foundation.Canvas
import androidx.compose.material3.AlertDialog
import androidx.compose.ui.platform.LocalContext
import uniffi.omagtd_ffi.ExportFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.zIndex
import androidx.compose.foundation.border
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
            Row(Modifier.fillMaxWidth().padding(start = 20.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("omagtd", color = colors.bright, fontWeight = FontWeight.Bold, fontSize = 22.sp, modifier = Modifier.weight(1f))
                Box {
                    Box(
                        Modifier.size(48.dp).clickable { menu = true }.semantics { contentDescription = "Menu" },
                        contentAlignment = Alignment.Center,
                    ) { Text("⋮", color = colors.accent, fontSize = 22.sp) }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(text = { Text("Search") }, onClick = { menu = false; worker.searching.value = true })
                        DropdownMenuItem(text = { Text("New project") }, onClick = { menu = false; making = Making.Project(null, null) })
                        DropdownMenuItem(text = { Text("New area") }, onClick = { menu = false; making = Making.Area })
                        DropdownMenuItem(text = { Text("Sync") }, onClick = { menu = false; onSync() })
                        DropdownMenuItem(text = { Text("Theme") }, onClick = { menu = false; onTheme() })
                        DropdownMenuItem(text = { Text("Export") }, onClick = { menu = false; exporting = true })
                        DropdownMenuItem(text = { Text("Settings") }, onClick = { menu = false; onSettings() })
                    }
                }
            }
            problem?.let { Text(it, color = colors.yellow, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 20.dp)) }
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
            Modifier.align(Alignment.BottomEnd).padding(20.dp),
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
        fun offer(make: (uniffi.omagtd_ffi.Omagtd) -> Intent) {
            exporting = false
            worker.run(make, share)
        }
        AlertDialog(
            onDismissRequest = { exporting = false },
            title = { Text("Export") },
            text = {
                Column {
                    Text("Shared with the app you pick.", color = colors.dim, fontSize = 13.sp)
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
        Modifier.fillMaxWidth().height(48.dp).background(colors.background).clickable(onClick = onOpen)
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
    Row(
        Modifier.fillMaxWidth().height(48.dp).selectable(selected = chosen, role = Role.RadioButton, onClick = onChoose),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, color = colors.foreground, fontWeight = if (chosen) FontWeight.Bold else FontWeight.Normal, modifier = Modifier.weight(1f))
        if (chosen) Text("✓", color = colors.accent)
    }
}
