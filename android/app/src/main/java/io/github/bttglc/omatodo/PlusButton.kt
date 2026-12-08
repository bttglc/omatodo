package io.github.bttglc.omatodo

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import uniffi.omatodo_ffi.Insert
import uniffi.omatodo_ffi.RowView

/** Where the + button is being dragged: over a gap between rows, or over the Inbox target. */
sealed interface Drop {
    data class Gap(val index: Int) : Drop
    data object Inbox : Drop
    /** At the far left in a project: a new heading. */
    data class Heading(val index: Int) : Drop
}

/**
 * The floating + button. Tap: a new to-do at the end of the list. Drag: [onDrag] follows where it
 * would go (a gap, or the Inbox target that shows while dragging); [onDrop] says where it landed.
 */
@Composable
fun PlusButton(
    modifier: Modifier = Modifier,
    dropAt: (Offset) -> Drop?,
    onTap: () -> Unit,
    onDrag: (Drop?) -> Unit,
    onDrop: (Drop?) -> Unit,
) {
    val colors = LocalColors.current
    val view = LocalView.current
    var origin by remember { mutableStateOf(Offset.Zero) }
    var moved by remember { mutableStateOf(Offset.Zero) }
    var start by remember { mutableStateOf(Offset.Zero) }
    var lastDrop by remember { mutableStateOf<Drop?>(null) }
    // The touch area stays put; the circle follows the finger.
    Box(
        modifier
            .onGloballyPositioned { origin = it.positionInRoot() }
            .size(56.dp)
            .pointerInput(Unit) {
                detectDragGestures(
                    onDragStart = { at ->
                        view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                        start = at
                        moved = Offset.Zero
                        val over = dropAt(origin + start)
                        lastDrop = over
                        onDrag(over)
                    },
                    onDrag = { change, amount ->
                        change.consume()
                        moved += amount
                        val over = dropAt(origin + start + moved)
                        if (over != lastDrop) {
                            when (over) {
                                Drop.Inbox, is Drop.Heading -> view.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK)
                                is Drop.Gap -> view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                                null -> {}
                            }
                            lastDrop = over
                        }
                        onDrag(over)
                    },
                    onDragEnd = { onDrop(dropAt(origin + start + moved)); moved = Offset.Zero; lastDrop = null },
                    onDragCancel = { onDrop(null); moved = Offset.Zero; lastDrop = null },
                )
            }
            .clickable(onClick = onTap)
            .semantics { contentDescription = "New to-do" },
    ) {
        Box(
            Modifier.graphicsLayer { translationX = moved.x; translationY = moved.y }.size(56.dp).background(colors.accent, MaterialTheme.shapes.small),
            contentAlignment = Alignment.Center,
        ) { Text("+", color = colors.background, fontSize = Sizes.title, fontWeight = FontWeight.Bold) }
    }
}

/** Shown at the bottom left while the + button is dragged: dropped here, the new to-do goes to the Inbox. */
@Composable
fun InboxTarget(modifier: Modifier = Modifier, over: Boolean, bounds: (Rect) -> Unit) {
    val colors = LocalColors.current
    Box(
        modifier
            .onGloballyPositioned { bounds(it.boundsInRoot()) }
            .size(64.dp)
            .background(if (over) colors.blue else colors.background, MaterialTheme.shapes.small)
            .border(1.dp, colors.blue, MaterialTheme.shapes.small)
            .semantics { contentDescription = "Inbox target" },
        contentAlignment = Alignment.Center,
    ) { Text(Glyphs.list("inbox"), color = if (over) colors.background else colors.blue, fontSize = Sizes.titleGlyph) }
}

/**
 * The gap a point (in root coordinates) is over: before the first row whose middle is below it;
 * below every row shown, after the last one shown (not the end of a list scrolled past).
 */
fun gapAt(list: LazyListState, listTop: Float, rows: Int, y: Float): Int {
    val inList = y - listTop
    var after = 0
    for (item in list.layoutInfo.visibleItemsInfo) {
        if (item.index >= rows) return rows
        if (inList < item.offset + item.size / 2f) return item.index
        after = item.index + 1
    }
    return after.coerceAtMost(rows)
}

/**
 * While something is dragged over a list and held near its top or bottom edge, the list scrolls
 * that way; [moved] is called after each step so the drop gap follows.
 */
suspend fun scrollAtEdges(list: LazyListState, edge: Float, step: Float, where: () -> Pair<Float, Float>?, moved: () -> Unit) {
    while (true) {
        val (y, top) = where() ?: return
        val bottom = top + list.layoutInfo.viewportSize.height
        val by = when {
            y < top + edge -> -step
            y > bottom - edge -> step
            else -> 0f
        }
        if (by != 0f && list.scrollBy(by) != 0f) moved()
        kotlinx.coroutines.delay(16)
    }
}

/** Where a new to-do dropped in gap `index` goes: what the row above it says (the core's), or the top. */
fun insertAt(rows: List<RowView>, index: Int): Insert = if (index <= 0) Insert.Top else rows[minOf(index, rows.size) - 1].dropBelow

/** The rows with the typed row in its place (`null` marks it). */
fun withTyped(rows: List<RowView>, position: Insert?): List<RowView?> {
    if (position == null) return rows
    val at = when (position) {
        Insert.Top -> 0
        Insert.End -> rows.size
        is Insert.After -> rows.indexOfFirst { it.id == position.id }.let { if (it < 0) rows.size else it + 1 }
        is Insert.Heading, is Insert.Day -> rows.indexOfFirst { it.kind == uniffi.omatodo_ffi.RowKind.HEADER && it.dropBelow == position }.let { if (it < 0) rows.size else it + 1 }
    }
    return rows.toMutableList<RowView?>().apply { add(at, null) }
}
