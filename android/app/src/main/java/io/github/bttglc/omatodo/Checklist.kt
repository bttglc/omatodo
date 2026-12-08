package io.github.bttglc.omatodo

import android.view.HapticFeedbackConstants
import androidx.compose.material3.MaterialTheme
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import uniffi.omatodo_ffi.ChecklistRow

/**
 * A to-do's checklist in its opened card: tick an item's circle, edit its words in place, swipe it
 * away (or ✕), drag its ≡ to reorder; the field at the end adds the next one.
 */
@Composable
fun Checklist(worker: CoreWorker, task: Long, items: List<ChecklistRow>, adding: Boolean, onAdding: (Boolean) -> Unit) {
    val colors = LocalColors.current
    val view = LocalView.current
    val tops = remember { mutableStateMapOf<Long, Pair<Float, Float>>() }
    var lifting by remember { mutableStateOf<Long?>(null) }
    var lifted by remember { mutableFloatStateOf(0f) }
    var gap by remember { mutableStateOf<Int?>(null) }

    /** The gap a finger at `y` (root) is over: before the first item whose middle is below it. */
    fun gapAt(y: Float): Int = items.indexOfFirst { item -> tops[item.id]?.let { (top, height) -> y < top + height / 2 } ?: false }
        .let { if (it < 0) items.size else it }

    Column {
        items.forEachIndexed { index, item ->
            val line = Modifier.drawWithContent {
                drawContent()
                if (gap == index) drawRect(colors.accent, size = Size(size.width, 2.dp.toPx()))
            }
            SwipeRow(
                line.zIndex(if (lifting == item.id) 1f else 0f)
                    .onGloballyPositioned { tops[item.id] = it.positionInRoot().y to it.size.height.toFloat() }
                    .graphicsLayer { translationY = if (lifting == item.id) lifted else 0f }
                    .testTag("check-row-${item.id}"),
                onRight = { remove(worker, item) },
                onLeft = { remove(worker, item) },
            ) {
                Item(worker, item) {
                    // The handle: drag it to reorder.
                    var from by remember { mutableFloatStateOf(0f) }
                    Modifier.pointerInput(item.id) {
                        detectDragGestures(
                            onDragStart = { at ->
                                view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                                from = (tops[item.id]?.first ?: 0f) + at.y
                                lifting = item.id
                                lifted = 0f
                                gap = gapAt(from)
                            },
                            onDragEnd = {
                                val k = gap
                                lifting = null
                                gap = null
                                lifted = 0f
                                if (k != null) {
                                    val others = items.map { it.id }.filter { it != item.id }.toMutableList()
                                    others.add((if (k > index) k - 1 else k).coerceIn(0, others.size), item.id)
                                    if (others != items.map { it.id }) worker.change { core, now -> core.reorderChecks(task, others, now) }
                                }
                            },
                            onDragCancel = { lifting = null; gap = null; lifted = 0f },
                        ) { change, amount ->
                            change.consume()
                            lifted += amount.y
                            gap = gapAt(from + lifted)
                        }
                    }
                }
            }
        }
        if (adding || items.isNotEmpty()) NewItem(worker, task, focusNow = adding) { onAdding(false) }
    }
}

private fun remove(worker: CoreWorker, item: ChecklistRow) = worker.change("Item removed") { core, at -> core.removeCheck(item.id, at) }

@Composable
private fun Item(worker: CoreWorker, item: ChecklistRow, handle: @Composable () -> Modifier) {
    val colors = LocalColors.current
    var words by remember(item.id, item.title) { mutableStateOf(item.title) }
    fun save() {
        val typed = words.trim()
        if (typed.isNotEmpty() && typed != item.title) worker.change { core, at -> core.renameCheck(item.id, typed, at) }
    }
    Row(Modifier.fillMaxWidth().background(colors.background), verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier.size(Sizes.touch).clickable { worker.change { core, at -> core.setCheck(item.id, !item.done, at) } }
                .semantics { contentDescription = (if (item.done) "Untick " else "Tick ") + item.title },
            // Its box under the glyphs of the details above it.
            contentAlignment = Alignment.CenterStart,
        ) {
            Glyph(Glyphs.check(item.done, canceled = false), colors.checkColor(item.done, canceled = false), fontSize = Sizes.glyph)
        }
        BasicTextField(
            value = words,
            // Enter from a keyboard saves, as Done does; a long item wraps instead of being cut off.
            onValueChange = { typed ->
                words = typed.replace("\n", " ")
                if ('\n' in typed) save()
            },
            singleLine = false,
            textStyle = MaterialTheme.typography.bodyLarge.copy(
                color = if (item.done) colors.dim else colors.foreground,
                textDecoration = if (item.done) TextDecoration.LineThrough else TextDecoration.None,
            ),
            cursorBrush = SolidColor(colors.accent),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { save() }),
            modifier = Modifier.weight(1f).testTag("check-${item.id}"),
        )
        Box(
            Modifier.size(Sizes.touch).then(handle()).semantics { contentDescription = "Move ${item.title}" },
            contentAlignment = Alignment.Center,
        ) { Text("≡", color = colors.dim) }
        Box(
            Modifier.size(Sizes.touch).clickable { remove(worker, item) }.semantics { contentDescription = "Remove ${item.title}" },
            contentAlignment = Alignment.Center,
        ) { Text("✕", color = colors.dim) }
    }
}

/** The field for the next item: Done adds it and keeps the field for another; empty Done closes. */
@Composable
private fun NewItem(worker: CoreWorker, task: Long, focusNow: Boolean, onClose: () -> Unit) {
    val colors = LocalColors.current
    var words by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(focusNow) { if (focusNow) focus.requestFocus() }
    Box(Modifier.fillMaxWidth().padding(start = Sizes.touch, top = 12.dp, bottom = 12.dp)) {
        if (words.isEmpty()) Text("New item", color = colors.dim)
        BasicTextField(
            value = words,
            onValueChange = { words = it.replace("\n", " ") },
            singleLine = true,
            textStyle = MaterialTheme.typography.bodyLarge.copy(color = colors.foreground),
            cursorBrush = SolidColor(colors.accent),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = {
                val typed = words.trim()
                if (typed.isEmpty()) onClose() else {
                    words = ""
                    worker.change { core, at -> core.addCheck(task, typed, null, at) }
                }
            }),
            modifier = Modifier.fillMaxWidth().focusRequester(focus).testTag("new-check"),
        )
    }
}
