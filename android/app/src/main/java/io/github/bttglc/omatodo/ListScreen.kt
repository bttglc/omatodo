package io.github.bttglc.omatodo

import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.zIndex
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.hideFromAccessibility
import uniffi.omatodo_ffi.HeaderKind
import uniffi.omatodo_ffi.RowDetail
import uniffi.omatodo_ffi.DetailKind
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.LiveRegionMode
import kotlinx.coroutines.delay
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import uniffi.omatodo_ffi.DoneResult
import uniffi.omatodo_ffi.Insert
import uniffi.omatodo_ffi.RowKind
import uniffi.omatodo_ffi.RowView

/** One list (or project, or area): its rows, the + button and the typed row, completing with Undo. */
@Composable
fun ListScreen(worker: CoreWorker) {
    val colors = LocalColors.current
    val screen by worker.screen.collectAsState()
    val problem by worker.problem.collectAsState()
    val typing by worker.typing.collectAsState()
    val opened by worker.opened.collectAsState()
    val detail by worker.detail.collectAsState()
    val selecting by worker.selecting.collectAsState()
    val selected by worker.selected.collectAsState()
    var menu by remember { mutableStateOf(false) }
    var whenFor by remember { mutableStateOf<List<Long>?>(null) }
    var moveFor by remember { mutableStateOf<List<Long>?>(null) }
    var tagsFor by remember { mutableStateOf<Pair<List<Long>, List<String>>?>(null) }
    var closing by remember { mutableStateOf<Pair<Long, String>?>(null) }
    var canceling by remember { mutableStateOf<Pair<Long, String>?>(null) }
    val list = rememberLazyListState()
    var listTop by remember { mutableFloatStateOf(0f) }
    var inboxBounds by remember { mutableStateOf<Rect?>(null) }
    var dragging by remember { mutableStateOf(false) }
    var drop by remember { mutableStateOf<Drop?>(null) }
    var lifting by remember { mutableStateOf<Long?>(null) }
    /** Where the finger is (root y) while a row or the + is dragged (kept off Compose state so every pixel doesn't recompose). */
    val dragY = remember { object { var value: Float? = null } }
    var naming by remember { mutableStateOf<Naming?>(null) }
    var headingMenu by remember { mutableStateOf<Long?>(null) }
    var deletingArea by remember { mutableStateOf(false) }
    var emptying by remember { mutableStateOf<Int?>(null) }
    var typedSigils by remember { mutableStateOf<SigilTarget?>(null) }
    var titleSigils by remember { mutableStateOf<SigilTarget?>(null) }

    val closeRequest by worker.closeRequest.collectAsState()
    LaunchedEffect(closeRequest) {
        val id = closeRequest ?: return@LaunchedEffect
        worker.closeRequest.value = null
        closeProject(worker, id, cancel = false) { closing = id to it }
    }
    BackHandler(enabled = typing != null) { worker.typing.value = null }
    BackHandler(enabled = opened != null) { worker.openTodo(null) }
    BackHandler(enabled = selecting) { worker.select(false) }

    val rows = screen?.rows ?: emptyList()
    val place = screen?.place ?: ""
    val here = typing?.takeIf { it.place == place }
    val elsewhere = typing?.takeIf { it.place != place }
    val shown = withTyped(rows, here?.position)
    val typedIndex = when {
        here != null -> shown.indexOf(null)
        elsewhere != null -> shown.size
        else -> -1
    }
    LaunchedEffect(typedIndex) {
        if (typedIndex >= 0 && list.layoutInfo.visibleItemsInfo.none { it.index == typedIndex }) {
            list.scrollToItem(typedIndex)
        }
    }
    val activeTyped = typedSigils.takeIf { typing != null }
    val activeTitle = titleSigils.takeIf { opened != null }
    val sigils = if (selecting) null else activeTyped ?: activeTitle
    val gap = (drop as? Drop.Gap)?.index ?: (drop as? Drop.Heading)?.index
    // The Logbook and the Trash keep their own order and take no When.
    val inTrash = place == "trash"
    val archive = inTrash || place == "logbook"
    val farLeft = with(LocalDensity.current) { 56.dp.toPx() }
    val (edge, step) = with(LocalDensity.current) { 56.dp.toPx() to 8.dp.toPx() }
    LaunchedEffect(lifting != null || dragging) {
        if (lifting == null && !dragging) return@LaunchedEffect
        scrollAtEdges(list, edge, step, where = { dragY.value?.let { it to listTop }?.takeIf { lifting != null || dragging } }) {
            val y = dragY.value ?: return@scrollAtEdges
            val k = gapAt(list, listTop, rows.size, y)
            drop = when (drop) {
                is Drop.Heading -> Drop.Heading(k)
                Drop.Inbox -> Drop.Inbox
                else -> Drop.Gap(k)
            }
        }
    }
    val gapLine = { at: Int ->
        Modifier.drawWithContent {
            drawContent()
            if (gap == at) drawRect(colors.accent, size = Size(size.width, 2.dp.toPx()))
        }
    }

    Box(Modifier.fillMaxSize().systemBarsPadding().imePadding()) {
        Column(Modifier.fillMaxSize()) {
            // The place's glyph and color, as the terminal's title line; a project's area after it.
            val places by worker.places.collectAsState()
            val placeRow = places.firstOrNull { it.id == place }
            val (glyph, glyphColor) = when {
                place.startsWith("project:") -> Glyphs.progress(placeRow?.done?.toInt() ?: 0, (placeRow?.done?.toInt() ?: 0) + (placeRow?.count?.toInt() ?: 0)) to colors.accent
                place.startsWith("area:") -> Glyphs.AREA to colors.dim
                else -> Glyphs.list(place) to colors.listColor(place)
            }
            val areaName = placeRow?.area?.takeIf { place.startsWith("project:") }?.let { a -> places.firstOrNull { it.id == "area:$a" }?.title }
            TitleLine(
                screen?.title ?: "",
                Modifier.testTag("title-line"),
                titleModifier = Modifier.testTag("list-title"),
                glyph = glyph, glyphColor = glyphColor, glyphName = place.takeIf { Glyphs.list(it).isNotEmpty() },
                suffix = areaName, suffixColor = colors.dim,
                onBack = { worker.home() },
                menu = {
                Box {
                    TitleButton("⋮", "List menu") { menu = true }
                    FrameMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        MenuItem("Search") { menu = false; worker.searching.value = true }
                        MenuItem("Select") { menu = false; worker.select(true) }
                        if (inTrash) {
                            MenuRule()
                            MenuItem("Empty Trash", destructive = true) {
                                menu = false
                                worker.run({ core -> core.trashCount(worker.clock.now()) }) { emptying = it.toInt() }
                            }
                        }
                        val project = place.removePrefix("project:").toLongOrNull()?.takeIf { place.startsWith("project:") }
                        val area = place.removePrefix("area:").toLongOrNull()?.takeIf { place.startsWith("area:") }
                        if (project != null) {
                            MenuRule()
                            MenuItem("New heading") { menu = false; naming = Naming.NewHeading(Insert.End) }
                            MenuItem("Rename") { menu = false; naming = Naming.Rename(place, screen?.title ?: "") }
                            MenuRule()
                            MenuItem("Complete project") { menu = false; closeProject(worker, project, cancel = false) { closing = project to it } }
                            MenuItem("Cancel project") { menu = false; closeProject(worker, project, cancel = true) { canceling = project to it } }
                            MenuItem("Delete project", destructive = true) {
                                menu = false
                                worker.home()
                                worker.change("Trashed") { core, at -> core.deletePlace(place, at) }
                            }
                        }
                        if (area != null) {
                            MenuRule()
                            MenuItem("New project") { menu = false; naming = Naming.NewProject(area) }
                            MenuItem("Rename") { menu = false; naming = Naming.Rename(place, screen?.title ?: "") }
                            MenuItem("Delete area", destructive = true) { menu = false; deletingArea = true }
                        }
                    }
                }
                },
            )
            screen?.tag?.let { tag ->
                Row(
                    Modifier.padding(start = Sizes.edge, bottom = 4.dp).clickable { worker.tag.value = null; worker.refresh() }
                        .semantics(mergeDescendants = true) { contentDescription = "Show every tag" }.testTag("tag-filter"),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("#$tag", color = colors.accent, fontWeight = FontWeight.Bold)
                    Text("  ✕", color = colors.dim)
                }
            }
            problem?.let { Text(it, color = colors.yellow, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = Sizes.edge)) }
            val density = LocalDensity.current
            val pull = remember(worker) { PullToSearch(density) { worker.searching.value = true } }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                LazyColumn(
                    Modifier.fillMaxSize().nestedScroll(pull).onGloballyPositioned { listTop = it.positionInRoot().y }.testTag("list"),
                    state = list,
                ) {
                    // Keyed by what each row is, so a row added or gone above an opened to-do (a sync, the
                    // linger) never hands its typing or a swipe to another row.
                    val keys = rowKeys(shown)
                    itemsIndexed(shown, key = { index, _ -> keys[index] }) { index, row ->
                        if (row == null) {
                            TypedRow(worker, here!!, screen?.addHint ?: "New to-do", onSigils = { typedSigils = it })
                        } else if (row.kind == RowKind.TASK && row.id == opened && detail?.id == row.id) {
                            OpenTodo(
                                worker, detail!!, inTrash = inTrash,
                                onToggle = { done ->
                                    worker.setDone(row.id, done, confirmed = false) { result ->
                                        if (result is DoneResult.Ask) closing = row.id to result.question
                                    }
                                },
                                onSigils = { titleSigils = it },
                                onWhen = { whenFor = listOf(row.id) },
                            )
                        } else {
                            val drawn = @Composable {
                                // Selecting, a tap adds or takes out; with a to-do open, a tap anywhere else closes it.
                                val onTap = {
                                    when {
                                        selecting -> if (row.kind == RowKind.TASK) worker.toggle(row.id)
                                        opened == null && row.kind == RowKind.HEADER && row.dropBelow is Insert.Heading ->
                                            headingMenu = (row.dropBelow as Insert.Heading).id
                                        else -> worker.openTodo(if (opened == null && row.kind == RowKind.TASK) row.id else null)
                                    }
                                }
                                ListRow(row, selected = row.id in selected, onTap = onTap) { done ->
                                    worker.setDone(row.id, done, confirmed = false) { result ->
                                        if (result is DoneResult.Ask) closing = row.id to result.question
                                    }
                                }
                            }
                            if (row.kind == RowKind.TASK) {
                                SwipeRow(
                                    gapLine(index).zIndex(if (lifting == row.id) 1f else 0f).testTag("row-${row.id}"),
                                    onRight = if (archive) null else { -> whenFor = listOf(row.id) },
                                    draggable = !archive,
                                    onLeft = { if (selecting) worker.toggle(row.id) else worker.select(true, row.id) },
                                    onLift = {
                                        worker.openTodo(null)
                                        worker.typing.value = null
                                        lifting = row.id
                                    },
                                    onDragTo = { y ->
                                        dragY.value = y
                                        drop = Drop.Gap(gapAt(list, listTop, rows.size, y))
                                    },
                                    onLetGo = { dropped ->
                                        val gapNow = (drop as? Drop.Gap)?.index
                                        dragY.value = null
                                        lifting = null
                                        drop = null
                                        if (dropped && gapNow != null) {
                                            val position = insertAt(rows, gapNow)
                                            worker.change { core, at -> core.moveRow(place, row.id, position, at) }
                                        }
                                    },
                                    content = drawn,
                                )
                            } else {
                                Box(gapLine(index)) { drawn() }
                            }
                        }
                    }
                    elsewhere?.let { item { TypedRow(worker, it, "Add to Inbox", onSigils = { typedSigils = it }) } }
                    item {
                        Spacer(
                            gapLine(rows.size).fillMaxWidth().height(96.dp).testTag("list-end")
                                // Empty space (a tap there closes what is open): nothing for TalkBack to stop on.
                                .clearAndSetSemantics {}
                                .clickable(interactionSource = null, indication = null) {
                                    worker.openTodo(null)
                                    worker.typing.value = null
                                },
                        )
                    }
                }
                // Clear of the + button, so Undo is never under it.
                UndoBar(worker, Modifier.align(Alignment.BottomStart).padding(end = 88.dp, bottom = 8.dp))
                if (dragging) {
                    InboxTarget(Modifier.align(Alignment.BottomStart).padding(Sizes.edge), over = drop == Drop.Inbox) { inboxBounds = it }
                }
                if (screen?.addHint != null && !selecting && typing == null && activeTitle == null) {
                    PlusButton(
                        Modifier.align(Alignment.BottomEnd).padding(Sizes.edge),
                        dropAt = { at ->
                            dragY.value = at.y
                            val k = gapAt(list, listTop, rows.size, at.y)
                            when {
                                inboxBounds?.contains(at) == true -> Drop.Inbox
                                place.startsWith("project:") && at.x < farLeft -> Drop.Heading(k)
                                else -> Drop.Gap(k)
                            }
                        },
                        onTap = {
                            worker.openTodo(null)
                            worker.typing.value = Typing(place, Insert.End)
                        },
                        onDrag = { over ->
                            if (!dragging) {
                                worker.typing.value = null
                                worker.openTodo(null)
                            }
                            dragging = true
                            drop = over
                        },
                        onDrop = { over ->
                            dragY.value = null
                            dragging = false
                            drop = null
                            inboxBounds = null
                            worker.typing.value = when (over) {
                                Drop.Inbox -> Typing("inbox", Insert.End)
                                is Drop.Gap -> Typing(place, insertAt(rows, over.index))
                                is Drop.Heading, null -> null
                            }
                            if (over is Drop.Heading) naming = Naming.NewHeading(insertAt(rows, over.index))
                        },
                    )
                }
            }
            if (selecting) {
                val ids = selected.toList()
                SelectionBar(
                    selected.size,
                    onWhen = { whenFor = ids },
                    onMove = { moveFor = ids },
                    onTags = { worker.run({ core -> core.detail(ids.first(), worker.clock.now()).tags }) { tagsFor = ids to it } },
                    onComplete = {
                        worker.select(false)
                        worker.change("Completed") { core, at -> core.complete(ids, at) }
                        worker.lingerThenRefresh()
                    },
                    onTrash = {
                        worker.select(false)
                        worker.change("Trashed") { core, at -> core.trash(ids, at) }
                    },
                    onDone = { worker.select(false) },
                    onPutBack = if (!inTrash) null else { ->
                        worker.select(false)
                        worker.change { core, at -> core.putBack(ids, at) }
                    },
                )
            } else if (sigils != null) {
                SigilBar(active = sigils.active, onInsert = sigils.onInsert)
            }
        }
    }

    whenFor?.let { ids -> WhenChooser(worker, ids, onSet = { if (selecting) worker.select(false) }) { whenFor = null } }
    moveFor?.let { ids ->
        MoveChooser(worker, ids, projects = false) { moved ->
            moveFor = null
            if (moved) worker.select(false)
        }
    }
    tagsFor?.let { (ids, given) ->
        TagsChooser(worker, ids, given) {
            tagsFor = null
            worker.select(false)
        }
    }

    when (val n = naming) {
        is Naming.NewHeading -> NameDialog("New heading", "Create") { name ->
            naming = null
            if (name != null) worker.change { core, at -> core.addHeadingAt(place, name, n.position, at) }
        }
        is Naming.NewProject -> NameDialog("New project", "Create") { name ->
            naming = null
            if (name != null) worker.run({ core -> core.addProject(name, n.area, worker.clock.now()) }) { id -> worker.open("project:$id") }
        }
        is Naming.Rename -> NameDialog("Rename \"${n.current}\"", "Rename", n.current) { name ->
            naming = null
            if (name != null) worker.change { core, at -> core.rename(n.place, name, at) }
        }
        null -> {}
    }
    headingMenu?.let { heading ->
        val title = rows.firstOrNull { it.kind == RowKind.HEADER && it.dropBelow == Insert.Heading(heading) }?.title ?: ""
        FrameDialog(
            onDismissRequest = { headingMenu = null },
            title = title,
            confirmButton = {
                TextButton(onClick = { headingMenu = null; naming = Naming.Rename("heading:$heading", title) }) { Text("Rename") }
            },
            dismissButton = {
                TextButton(onClick = {
                    headingMenu = null
                    worker.change("Heading deleted") { core, at -> core.deletePlace("heading:$heading", at) }
                }) { Text("Delete heading") }
            },
        )
    }
    emptying?.let { count ->
        FrameDialog(
            onDismissRequest = { emptying = null },
            text = { Text("Delete $count to-do${if (count == 1) "" else "s"} for good? Other devices delete them too.") },
            confirmButton = {
                TextButton(onClick = {
                    emptying = null
                    worker.change("Trash emptied") { core, at -> core.emptyTrash(at) }
                }) { Text("Empty") }
            },
            dismissButton = { TextButton(onClick = { emptying = null }) { Text("Keep them") } },
        )
    }
    if (deletingArea) {
        FrameDialog(
            onDismissRequest = { deletingArea = false },
            text = { Text("Delete \"${screen?.title}\"? Its projects and to-dos go to the Trash.") },
            confirmButton = {
                TextButton(onClick = {
                    deletingArea = false
                    worker.home()
                    worker.change("Area deleted") { core, at -> core.deletePlace(place, at) }
                }) { Text("Delete") }
            },
            dismissButton = { TextButton(onClick = { deletingArea = false }) { Text("Cancel") } },
        )
    }
    canceling?.let { (id, question) ->
        FrameDialog(
            onDismissRequest = { canceling = null },
            text = { Text(question) },
            confirmButton = {
                TextButton(onClick = {
                    canceling = null
                    worker.home()
                    worker.change("Canceled") { core, at -> core.closeProject(id, true, true, at) }
                }) { Text("Cancel all") }
            },
            dismissButton = { TextButton(onClick = { canceling = null }) { Text("Keep it") } },
        )
    }

    closing?.let { (id, question) ->
        FrameDialog(
            onDismissRequest = { closing = null },
            text = { Text(question) },
            confirmButton = {
                TextButton(onClick = {
                    closing = null
                    // A project closed from inside it: back to home.
                    if (place == "project:$id") worker.home()
                    worker.setDone(id, done = true, confirmed = true)
                }) { Text("Complete all") }
            },
            dismissButton = { TextButton(onClick = { closing = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun ListRow(row: RowView, selected: Boolean, onTap: () -> Unit, onToggle: (Boolean) -> Unit) {
    val colors = LocalColors.current
    val tap = Modifier.clickable(interactionSource = null, indication = null, onClick = onTap)
    when (row.kind) {
        RowKind.HEADER -> {
            val header = row.header
            val (glyph, glyphColor) = when (header) {
                is HeaderKind.Project -> Glyphs.progress(header.done.toInt(), header.total.toInt()) to colors.accent
                HeaderKind.Area -> Glyphs.AREA to colors.dim
                else -> null to Color.Unspecified
            }
            SectionHeader(
                row.title,
                titleColor = if (header == HeaderKind.Heading) colors.accent else colors.bright,
                modifier = Modifier.fillMaxWidth().then(tap).padding(start = Sizes.edge, end = Sizes.edge, top = Sizes.section, bottom = 8.dp),
                glyph = glyph, glyphColor = glyphColor,
            )
        }
        RowKind.EMPTY -> Text(
            row.title, color = colors.dim, fontStyle = FontStyle.Italic,
            modifier = Modifier.fillMaxWidth().then(tap).padding(horizontal = Sizes.edge, vertical = 32.dp),
        )
        RowKind.INFO -> Text(
            row.title, color = colors.dim, fontStyle = FontStyle.Italic, style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.fillMaxWidth().then(tap).padding(horizontal = Sizes.edge, vertical = 4.dp),
        )
        RowKind.TASK -> Row(
            Modifier.fillMaxWidth().background(if (selected) colors.selection else colors.background)
                // A selected row carries the terminal's bar in the gutter.
                .drawBehind { if (selected) drawRect(colors.accent, size = Size(3.dp.toPx(), size.height)) },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val verb = if (row.done) "Reopen" else "Complete"
            val pie = row.progress?.takeIf { !row.done }
            val (glyph, color) = when {
                pie != null -> Glyphs.progress(pie.done.toInt(), pie.total.toInt()) to colors.accent
                row.isProject -> Glyphs.check(done = true, canceled = row.canceled) to colors.accent
                else -> Glyphs.check(row.done, row.canceled) to colors.checkColor(row.done, row.canceled)
            }
            val name = when {
                pie != null -> "progress-${pie.done}-${pie.total}"
                row.canceled -> "canceled"
                else -> null
            }
            CheckCell(glyph, color, description = "$verb ${row.title}", onClick = { onToggle(!row.done) }, name = name)
            val spoken = row.parts.filter { it.text.isNotEmpty() }.joinToString(", ") { it.text }
            Column(
                Modifier.weight(1f).clickable(onClick = onTap).padding(end = Sizes.edge, top = Sizes.rowPadding, bottom = Sizes.rowPadding)
                    .semantics(mergeDescendants = true) { contentDescription = if (spoken.isEmpty()) row.title else "${row.title}, $spoken" },
            ) {
                RowTitle(row)
                if (row.parts.isNotEmpty()) RowDetails(row.parts)
            }
        }
    }
}

/** The first line: Today's star, an appointment's time, the title, and the notes glyph. */
@Composable
private fun RowTitle(row: RowView) {
    val colors = LocalColors.current
    val title = buildAnnotatedString {
        if (row.today) withStyle(SpanStyle(color = colors.yellow)) { append(Glyphs.STAR + " ") }
        row.timed?.let { withStyle(SpanStyle(color = colors.yellow)) { append("$it  ") } }
        val style = when {
            row.isProject && !row.done -> SpanStyle(color = colors.bright, fontWeight = FontWeight.Bold)
            row.done -> SpanStyle(color = colors.dim, textDecoration = if (row.canceled) TextDecoration.LineThrough else null)
            else -> SpanStyle(color = colors.foreground)
        }
        withStyle(style) { append(row.title) }
        if (row.notes) withStyle(SpanStyle(color = colors.dim)) { append(" " + Glyphs.NOTES) }
    }
    Text(title)
}

/** The second line: the core's details, each with its glyph and in the terminal's color. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RowDetails(parts: List<RowDetail>) {
    val colors = LocalColors.current
    FlowRow(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        for (part in parts) {
            val (glyph, color, name) = when (part.kind) {
                DetailKind.CHECKLIST -> Triple(Glyphs.CHECKLIST, colors.dim, "checklist")
                DetailKind.REPEAT -> Triple(Glyphs.REPEAT, colors.dim, "repeat")
                DetailKind.REMINDER -> Triple(Glyphs.BELL, colors.yellow, "reminder")
                DetailKind.DEADLINE -> Triple(Glyphs.FLAG, colors.dim, "deadline")
                DetailKind.DUE -> Triple(Glyphs.FLAG, colors.red, "due")
                DetailKind.TAGS, DetailKind.WHERE -> Triple(null, colors.dim, null)
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (glyph != null) {
                    Text(glyph, color = color, fontSize = Sizes.smallGlyph, modifier = Modifier.testTag("glyph-$name").semantics { hideFromAccessibility() })
                    if (part.text.isNotEmpty()) Text(" ", style = MaterialTheme.typography.bodySmall)
                }
                if (part.text.isNotEmpty()) Text(part.text, color = color, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

/** "Completed", "Trashed"…, with Undo, once each: a line like the terminal's bottom line, for 4 seconds. */
@Composable
fun UndoBar(worker: CoreWorker, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    val offer by worker.offer.collectAsState()
    var shown by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(offer) {
        val message = offer ?: return@LaunchedEffect
        shown = message
        delay(4_000)
        shown = null
        worker.offer.value = null
    }
    shown?.let { message ->
        Row(
            modifier.fillMaxWidth().padding(start = 12.dp).background(colors.raised, MaterialTheme.shapes.small)
                .padding(start = 16.dp).semantics { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(message, color = colors.foreground, modifier = Modifier.weight(1f))
            FrameButton("Undo", main = true, onClick = {
                shown = null
                worker.offer.value = null
                worker.undo()
            })
        }
    }
}

/** A name being asked for in a list: a new heading or project, or a new name for this place. */
private sealed interface Naming {
    data class NewHeading(val position: Insert) : Naming
    data class NewProject(val area: Long) : Naming
    data class Rename(val place: String, val current: String) : Naming
}

/** Closes a project: done at once when it has no open to-dos (back to home), else [ask] with the question. */
private fun closeProject(worker: CoreWorker, id: Long, cancel: Boolean, ask: (String) -> Unit) {
    worker.run({ core -> core.closeProject(id, cancel, false, worker.clock.now()) }) { result ->
        when (result) {
            is DoneResult.Ask -> ask(result.question)
            DoneResult.Done -> {
                worker.home()
                worker.offer.value = if (cancel) "Canceled" else "Completed"
            }
        }
    }
}

/** Each row's key: a to-do by its id, the row being typed, a header by its place and words; never twice. */
private fun rowKeys(rows: List<uniffi.omatodo_ffi.RowView?>): List<String> {
    val seen = HashSet<String>()
    return rows.mapIndexed { index, row ->
        val key = when {
            row == null -> "typed"
            row.kind == RowKind.TASK -> "task-${row.id}"
            else -> "row-$index-${row.title}"
        }
        if (seen.add(key)) key else "$key-$index"
    }
}
