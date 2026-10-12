package io.github.bttglc.omagtd

import androidx.compose.foundation.background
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/**
 * A to-do row that can be swiped: right for When, left to select. What shows under it says which;
 * the row's own id is captured, so a swipe never acts on another row.
 */
@Composable
fun SwipeRow(modifier: Modifier = Modifier, onRight: () -> Unit, onLeft: () -> Unit, content: @Composable () -> Unit) {
    val colors = LocalColors.current
    val far = with(LocalDensity.current) { 72.dp.toPx() }
    var moved by remember { mutableFloatStateOf(0f) }
    val right by rememberUpdatedState(onRight)
    val left by rememberUpdatedState(onLeft)
    Box(
        modifier.pointerInput(Unit) {
            detectHorizontalDragGestures(
                onDragEnd = {
                    when {
                        moved > far -> right()
                        moved < -far -> left()
                    }
                    moved = 0f
                },
                onDragCancel = { moved = 0f },
            ) { change, amount ->
                change.consume()
                moved += amount
            }
        },
    ) {
        if (moved != 0f) {
            Box(Modifier.matchParentSize().background(colors.selection).padding(horizontal = 24.dp), contentAlignment = if (moved > 0) Alignment.CenterStart else Alignment.CenterEnd) {
                Text(if (moved > 0) "When" else "Select", color = colors.accent, fontWeight = FontWeight.Bold)
            }
        }
        Box(Modifier.graphicsLayer { translationX = moved }.background(colors.background)) { content() }
    }
}

/** The bar shown while selecting: how many, and what can be done to all of them. */
@Composable
fun SelectionBar(count: Int, onWhen: () -> Unit, onMove: () -> Unit, onTags: () -> Unit, onComplete: () -> Unit, onTrash: () -> Unit, onDone: () -> Unit) {
    val colors = LocalColors.current
    Column(Modifier.fillMaxWidth().background(colors.raised).padding(horizontal = 8.dp, vertical = 4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(if (count == 0) "Tap to-dos to select them" else "$count selected", color = colors.bright, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 12.dp))
            Spacer(Modifier.weight(1f))
            TextButton(onClick = onDone) { Text("Done") }
        }
        if (count > 0) {
            Row {
                for ((label, action) in listOf("When" to onWhen, "Move" to onMove, "Tags" to onTags, "Complete" to onComplete, "Trash" to onTrash)) {
                    TextButton(onClick = action, modifier = Modifier.weight(1f), contentPadding = PaddingValues(horizontal = 2.dp)) {
                        Text(label, maxLines = 1, softWrap = false)
                    }
                }
            }
        }
    }
}
