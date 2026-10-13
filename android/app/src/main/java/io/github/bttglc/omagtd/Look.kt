package io.github.bttglc.omagtd

import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Shapes
import androidx.compose.material3.Text
import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch

/** Omarchy's font (JetBrains Mono Nerd Font Mono), the terminal's letters and glyphs. */
val MonoFamily = FontFamily(
    Font(R.font.omagtd_mono, FontWeight.Normal),
    Font(R.font.omagtd_mono_bold, FontWeight.Bold),
)

/** One family for every style: titles 20sp bold, rows 15sp, details and meaning lines 13sp. */
fun omagtdTypography(): Typography {
    val row = TextStyle(fontFamily = MonoFamily, fontSize = 15.sp, lineHeight = 21.sp)
    val small = TextStyle(fontFamily = MonoFamily, fontSize = 13.sp, lineHeight = 18.sp)
    val title = TextStyle(fontFamily = MonoFamily, fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold)
    return Typography(
        displayLarge = title, displayMedium = title, displaySmall = title,
        headlineLarge = title, headlineMedium = title, headlineSmall = title,
        titleLarge = title, titleMedium = row.copy(fontWeight = FontWeight.Bold), titleSmall = row.copy(fontWeight = FontWeight.Bold),
        bodyLarge = row, bodyMedium = row, bodySmall = small,
        labelLarge = row, labelMedium = small, labelSmall = small,
    )
}

/** Square, but the terminal's pop-up frame and the + button have small round corners. */
val omagtdShapes = Shapes(
    extraSmall = RoundedCornerShape(6.dp),
    small = RoundedCornerShape(6.dp),
    medium = RoundedCornerShape(0.dp),
    large = RoundedCornerShape(0.dp),
    extraLarge = RoundedCornerShape(0.dp),
)

/** The terminal's Nerd glyphs (`src/ui/icons.rs`). */
object Glyphs {
    const val CHECK_OPEN = ""
    const val CHECK_DONE = ""
    const val CHECK_CANCELED = ""
    const val AREA = ""
    const val NOTES = ""
    const val FLAG = ""
    const val BELL = ""
    const val REPEAT = ""
    const val CHECKLIST = ""
    const val BACK = ""
    val STAR = list("today")

    /** A list's glyph by its place id (`inbox` … `trash`); none for other places. */
    fun list(id: String): String = when (id) {
        "inbox" -> ""
        "today" -> ""
        "upcoming" -> ""
        "anytime" -> ""
        "someday" -> ""
        "logbook" -> ""
        "trash" -> ""
        else -> ""
    }

    /** A project's pie: empty, partly done, or all done. */
    fun progress(done: Int, total: Int): String = when {
        total > 0 && done >= total -> ""
        done == 0 -> ""
        else -> ""
    }

    fun check(done: Boolean, canceled: Boolean): String = when {
        canceled -> CHECK_CANCELED
        done -> CHECK_DONE
        else -> CHECK_OPEN
    }
}

/** Each list's color, as the terminal's `list_color`. */
fun OmagtdColors.listColor(id: String): Color = when (id) {
    "inbox" -> blue
    "today" -> yellow
    "upcoming" -> red
    "anytime" -> cyan
    "someday" -> brown
    "logbook" -> green
    else -> dim
}

/** A checkbox's color: open in the foreground, completed in the accent, canceled dim. */
fun OmagtdColors.checkColor(done: Boolean, canceled: Boolean): Color = when {
    canceled -> dim
    done -> accent
    else -> foreground
}

/**
 * A glyph in its color, two cells wide so the titles after it line up. Not read aloud; tests find
 * it as `glyph-<name>`.
 */
@Composable
fun Glyph(glyph: String, color: Color, modifier: Modifier = Modifier, name: String? = null, fontSize: TextUnit = 15.sp) {
    val tagged = if (name != null) modifier.testTag("glyph-$name") else modifier
    Text(
        glyph,
        color = color,
        fontFamily = MonoFamily,
        fontSize = fontSize,
        textAlign = TextAlign.Start,
        modifier = tagged.width((fontSize.value * 1.6f).dp).semantics { hideFromAccessibility() },
    )
}

/** A press shows the palette's selection color behind the row, as the terminal's cursor does. */
data class PressIndication(val color: Color) : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = PressNode(interactionSource, color)
}

private class PressNode(private val source: InteractionSource, private val color: Color) : Modifier.Node(), DrawModifierNode {
    private var pressed = false

    override fun onAttach() {
        coroutineScope.launch {
            source.interactions.collect { interaction ->
                pressed = when (interaction) {
                    is PressInteraction.Press -> true
                    is PressInteraction.Release, is PressInteraction.Cancel -> false
                    else -> pressed
                }
                invalidateDraw()
            }
        }
    }

    override fun ContentDrawScope.draw() {
        if (pressed) drawRect(color)
        drawContent()
    }
}
