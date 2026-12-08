package io.github.bttglc.omatodo

import android.view.HapticFeedbackConstants
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LocalPinnableContainer
import androidx.compose.ui.layout.PinnableContainer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/**
 * A to-do row that can be swiped (right for When, left to select) and, after a long press, dragged
 * up or down: [onDragTo] follows the finger (a y in root coordinates) and [onLetGo] says whether it
 * was dropped. What shows under a swipe says which; the row's own id is captured by its caller, so
 * a gesture never acts on another row.
 */
@Composable
fun SwipeRow(
    modifier: Modifier = Modifier,
    onRight: (() -> Unit)?,
    onLeft: (() -> Unit)?,
    onLift: () -> Unit = {},
    onDragTo: (Float) -> Unit = {},
    onLetGo: (Boolean) -> Unit = {},
    draggable: Boolean = true,
    content: @Composable () -> Unit,
) {
    val colors = LocalColors.current
    val view = LocalView.current
    val far = with(LocalDensity.current) { 72.dp.toPx() }
    var moved by remember { mutableFloatStateOf(0f) }
    var crossed by remember { mutableStateOf(false) }
    var lifted by remember { mutableFloatStateOf(0f) }
    var holding by remember { mutableStateOf(false) }
    var top by remember { mutableFloatStateOf(0f) }
    var from by remember { mutableFloatStateOf(0f) }
    var grabbed by remember { mutableFloatStateOf(0f) }
    var pin by remember { mutableStateOf<PinnableContainer.PinnedHandle?>(null) }
    val pinnable = LocalPinnableContainer.current
    DisposableEffect(Unit) {
        onDispose {
            pin?.release()
            pin = null
        }
    }
    val right by rememberUpdatedState(onRight)
    val left by rememberUpdatedState(onLeft)
    val lift by rememberUpdatedState(onLift)
    val dragTo by rememberUpdatedState(onDragTo)
    val letGo by rememberUpdatedState(onLetGo)
    Box(
        modifier
            // TalkBack can't swipe a row: the same actions, offered as its actions.
            .semantics {
                customActions = listOfNotNull(
                    right?.let { act -> CustomAccessibilityAction("When") { act(); true } },
                    left?.let { act -> CustomAccessibilityAction("Select") { act(); true } },
                )
            }
            .onGloballyPositioned { top = it.positionInRoot().y }
            .pointerInput(onRight != null || onLeft != null) {
                if (onRight == null && onLeft == null) return@pointerInput
                detectHorizontalDragGestures(
                    onDragEnd = {
                        when {
                            moved > far -> right?.invoke()
                            moved < -far -> left?.invoke()
                        }
                        moved = 0f
                        crossed = false
                    },
                    onDragCancel = { moved = 0f; crossed = false },
                ) { change, amount ->
                    change.consume()
                    moved += amount
                    val over = (moved > far && right != null) || (moved < -far && left != null)
                    if (over && !crossed) view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                    crossed = over
                }
            }
            // Inside the swipe, so a long press claims the gesture before it.
            .pointerInput(draggable) {
                if (!draggable) return@pointerInput
                detectDragGesturesAfterLongPress(
                    onDragStart = { at ->
                        view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                        from = top + at.y
                        grabbed = at.y
                        lifted = 0f
                        holding = true
                        // Kept composed while the list scrolls under it.
                        pin = pinnable?.pin()
                        lift()
                        dragTo(from)
                    },
                    onDragEnd = { holding = false; lifted = 0f; pin?.release(); pin = null; letGo(true) },
                    onDragCancel = { holding = false; lifted = 0f; pin?.release(); pin = null; letGo(false) },
                ) { change, amount ->
                    change.consume()
                    lifted += amount.y
                    dragTo(from + lifted)
                }
            },
    ) {
        if (moved != 0f) {
            Box(Modifier.matchParentSize().background(colors.selection).padding(horizontal = 24.dp), contentAlignment = if (moved > 0) Alignment.CenterStart else Alignment.CenterEnd) {
                Text(if (moved > 0) "When" else "Select", color = colors.accent, fontWeight = FontWeight.Bold)
            }
        }
        Box(
            Modifier.graphicsLayer {
                translationX = moved
                // Under the finger, also when the list scrolls (its own top moves).
                translationY = if (holding) from + lifted - (top + grabbed) else 0f
                shadowElevation = if (holding) 8.dp.toPx() else 0f
            }.background(if (holding) colors.raised else colors.background),
        ) { content() }
    }
}

/** The bar shown while selecting: how many, and what can be done to all of them. */
@Composable
fun SelectionBar(
    count: Int,
    onWhen: () -> Unit,
    onMove: () -> Unit,
    onTags: () -> Unit,
    onComplete: () -> Unit,
    onTrash: () -> Unit,
    onDone: () -> Unit,
    onPutBack: (() -> Unit)? = null,
) {
    val colors = LocalColors.current
    Column(Modifier.fillMaxWidth().background(colors.raised).padding(horizontal = 8.dp, vertical = 4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(if (count == 0) "Tap to-dos to select them" else "$count selected", color = colors.bright, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 12.dp))
            Spacer(Modifier.weight(1f))
            TextButton(onClick = onDone) { Text("Done") }
        }
        if (count > 0) {
            Row {
                val actions = if (onPutBack != null) listOf("Put back" to onPutBack)
                else listOf("When" to onWhen, "Move" to onMove, "Tags" to onTags, "Complete" to onComplete, "Trash" to onTrash)
                for ((label, action) in actions) {
                    TextButton(onClick = action, modifier = Modifier.weight(1f), contentPadding = PaddingValues(horizontal = 2.dp)) {
                        Text(label, maxLines = 1, softWrap = false)
                    }
                }
            }
        }
    }
}
