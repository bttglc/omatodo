package io.github.bttglc.omatodo

import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Switch
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.material3.DropdownMenuItem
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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.BorderStroke
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.window.Dialog
import kotlinx.coroutines.launch

/** Omarchy's font (JetBrains Mono Nerd Font Mono), the terminal's letters and glyphs. */
val MonoFamily = FontFamily(
    Font(R.font.omatodo_mono, FontWeight.Normal),
    Font(R.font.omatodo_mono_bold, FontWeight.Bold),
)

/**
 * omatodo's sizes, for every screen: three sizes of type, glyphs a little larger than the words they
 * sit beside (the font's icons are small in their cell), spacing on 4dp steps. In sp and dp, so the
 * phone's own Font size and Display size scale them; nothing scales with the screen's width.
 */
object Sizes {
    val title = 23.sp
    val row = 17.sp
    val small = 14.sp

    val titleGlyph = 23.sp
    val glyph = 20.sp
    val smallGlyph = 16.sp

    /** Home's places (the lists, areas and projects): where every visit starts. */
    val place = 20.sp
    val placeGlyph = 26.sp
    val placeHeight = 56.dp

    /** The screen's side margin. */
    val edge = 16.dp
    /** Above and below a row's words. */
    val rowPadding = 12.dp
    /** Above a section's header. */
    val section = 24.dp
    val touch = 48.dp
    /** Content stops this wide on a tablet or a phone on its side. */
    val widest = 640.dp
}

/** One family for every style: titles bold, rows, and details, hints and meaning lines. */
fun omatodoTypography(): Typography {
    val row = TextStyle(fontFamily = MonoFamily, fontSize = Sizes.row, lineHeight = 24.sp)
    val small = TextStyle(fontFamily = MonoFamily, fontSize = Sizes.small, lineHeight = 20.sp)
    val title = TextStyle(fontFamily = MonoFamily, fontSize = Sizes.title, lineHeight = 30.sp, fontWeight = FontWeight.Bold)
    return Typography(
        displayLarge = title, displayMedium = title, displaySmall = title,
        headlineLarge = title, headlineMedium = title, headlineSmall = title,
        titleLarge = title, titleMedium = row.copy(fontWeight = FontWeight.Bold), titleSmall = row.copy(fontWeight = FontWeight.Bold),
        bodyLarge = row, bodyMedium = row, bodySmall = small,
        labelLarge = row, labelMedium = small, labelSmall = small,
    )
}

/** Square, but the terminal's pop-up frame and the + button have small round corners. */
val omatodoShapes = Shapes(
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
fun OmatodoColors.listColor(id: String): Color = when (id) {
    "inbox" -> blue
    "today" -> yellow
    "upcoming" -> red
    "anytime" -> cyan
    "someday" -> brown
    "logbook" -> green
    else -> dim
}

/** A checkbox's color: open in the foreground, completed in the accent, canceled dim. */
fun OmatodoColors.checkColor(done: Boolean, canceled: Boolean): Color = when {
    canceled -> dim
    done -> accent
    else -> foreground
}

/**
 * A glyph in its color, in a cell wide enough that the words after it line up; the cell is in sp,
 * so it grows with the phone's font size. Not read aloud; tests find it as `glyph-<name>`.
 */
@Composable
fun Glyph(glyph: String, color: Color, modifier: Modifier = Modifier, name: String? = null, fontSize: TextUnit = Sizes.glyph) {
    val tagged = if (name != null) modifier.testTag("glyph-$name") else modifier
    Text(
        glyph,
        color = color,
        fontFamily = MonoFamily,
        fontSize = fontSize,
        textAlign = TextAlign.Start,
        maxLines = 1,
        modifier = tagged.width(glyphCell(fontSize)).semantics { hideFromAccessibility() },
    )
}

/** The width of a glyph's cell at [fontSize]: 1.6 of it, so a glyph and a space. */
@Composable
fun glyphCell(fontSize: TextUnit = Sizes.glyph): Dp = with(LocalDensity.current) { (fontSize * 1.6f).toDp() }

/** Where a row's words start: after its checkbox or glyph (of [fontSize]), which sits on the screen's edge. */
@Composable
fun lead(fontSize: TextUnit = Sizes.glyph): Dp = maxOf(56.dp, Sizes.edge + glyphCell(fontSize))

/** A row's glyph on the screen's edge, in a cell as wide as the [lead] (less [inset], when drawn inside a frame). */
@Composable
fun LeadGlyph(glyph: String, color: Color, modifier: Modifier = Modifier, name: String? = null, inset: Dp = 0.dp, fontSize: TextUnit = Sizes.glyph) {
    Box(modifier.width(lead(fontSize) - inset).padding(start = Sizes.edge - inset), contentAlignment = Alignment.CenterStart) {
        Glyph(glyph, color, name = name, fontSize = fontSize)
    }
}

/** The words of home's places: larger than a list's rows. */
@Composable
fun placeStyle(): TextStyle = MaterialTheme.typography.bodyLarge.copy(fontSize = Sizes.place, lineHeight = 28.sp)

/**
 * One of several choices that exclude each other: a radio button (a ring, and a dot in it when
 * chosen) on the screen's edge (less [inset] in a frame). The accent when chosen, the foreground
 * when not; as large as a glyph, so it grows with the phone's font size. A checkbox is for picking
 * several, a switch for one setting turned on or off.
 */
@Composable
fun RadioMark(chosen: Boolean, inset: Dp = 0.dp) {
    val colors = LocalColors.current
    val size = with(LocalDensity.current) { Sizes.glyph.toDp() }
    Box(Modifier.width(lead() - inset).padding(start = Sizes.edge - inset), contentAlignment = Alignment.CenterStart) {
        Canvas(Modifier.size(size).testTag(if (chosen) "radio-chosen" else "radio-not-chosen").semantics { hideFromAccessibility() }) {
            val ring = 2.dp.toPx()
            val color = if (chosen) colors.accent else colors.foreground
            drawCircle(color, radius = (this.size.minDimension - ring) / 2, style = Stroke(ring))
            if (chosen) drawCircle(color, radius = this.size.minDimension / 4)
        }
    }
}

/** A setting turned on or off at once: a switch in the palette's colors (the accent when on). */
@Composable
fun OnOffSwitch(on: Boolean) {
    val colors = LocalColors.current
    // The row is the control (label and all), so the switch itself takes no taps.
    Switch(
        checked = on, onCheckedChange = null, modifier = Modifier.testTag("switch"),
        colors = SwitchDefaults.colors(
            checkedThumbColor = colors.background, checkedTrackColor = colors.accent, checkedBorderColor = colors.accent,
            uncheckedThumbColor = colors.dim, uncheckedTrackColor = colors.background, uncheckedBorderColor = colors.dim,
        ),
    )
}

/**
 * A row's checkbox (or a project's pie) on the screen's edge; its whole cell, at least 48dp, is the
 * target. Tests find its glyph as `glyph-check` unless it is [name]d.
 */
@Composable
fun CheckCell(glyph: String, color: Color, description: String?, onClick: (() -> Unit)?, name: String? = null, inset: Dp = 0.dp) {
    var cell = Modifier.heightIn(min = Sizes.touch)
    if (onClick != null) cell = cell.clickable(onClick = onClick)
    if (description != null) cell = cell.semantics { contentDescription = description }
    LeadGlyph(glyph, color, cell, name = name ?: "check", inset = inset)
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

/**
 * The terminal's pop-up frame: the palette's background, small round corners, an accent border with
 * the title (bold, bright) set into its top edge.
 */
@Composable
fun Frame(title: String?, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val colors = LocalColors.current
    val shape = MaterialTheme.shapes.small
    Box(modifier) {
        Column(
            Modifier.padding(top = if (title != null) 10.dp else 0.dp).fillMaxWidth()
                .background(colors.background, shape).border(1.dp, colors.accent, shape).padding(16.dp),
        ) {
            if (title != null) Spacer(Modifier.height(4.dp))
            CompositionLocalProvider(LocalContentColor provides colors.foreground) { content() }
        }
        if (title != null) {
            Text(
                title, color = colors.bright, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(start = 12.dp, end = 12.dp).background(colors.background).padding(horizontal = 4.dp),
            )
        }
    }
}

/** A dialog in the frame. Same slots as Material's alert dialog; the confirming button is bold. */
@Composable
fun FrameDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    dismissButton: (@Composable () -> Unit)? = null,
    title: String? = null,
    text: (@Composable () -> Unit)? = null,
) {
    Dialog(onDismissRequest = onDismissRequest) {
        Frame(title, modifier) {
            text?.let { ProvideTextStyle(MaterialTheme.typography.bodyLarge) { it() } }
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
                dismissButton?.invoke()
                Bold { confirmButton() }
            }
        }
    }
}

/** Buttons inside are bold (Material's buttons take their text style from `labelLarge`). */
@Composable
fun Bold(content: @Composable () -> Unit) {
    val type = MaterialTheme.typography
    MaterialTheme(typography = type.copy(labelLarge = type.labelLarge.copy(fontWeight = FontWeight.Bold)), content = content)
}

/** A menu in the frame. */
@Composable
fun FrameMenu(expanded: Boolean, onDismissRequest: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val colors = LocalColors.current
    DropdownMenu(
        expanded = expanded,
        onDismissRequest = onDismissRequest,
        shape = MaterialTheme.shapes.small,
        containerColor = colors.background,
        tonalElevation = 0.dp,
        shadowElevation = 0.dp,
        border = BorderStroke(1.dp, colors.accent),
        // Drawn from the ⋮ (4dp in from the edge) toward the middle, ending on the screen's 16dp edge.
        offset = DpOffset(-(Sizes.edge - 4.dp), 0.dp),
        modifier = Modifier.testTag("menu"),
        content = content,
    )
}

/** A muted rule between a menu's groups. */
@Composable
fun MenuRule() {
    Box(Modifier.padding(vertical = 4.dp).fillMaxWidth().height(1.dp).background(LocalColors.current.muted).testTag("menu-rule"))
}

/** A menu's item; one that deletes or empties is in the palette's red. */
@Composable
fun MenuItem(label: String, destructive: Boolean = false, onClick: () -> Unit) {
    val colors = LocalColors.current
    DropdownMenuItem(
        text = { Text(label, color = if (destructive) colors.red else colors.foreground) },
        onClick = onClick,
        contentPadding = PaddingValues(horizontal = Sizes.edge),
    )
}

/** A button as the terminal would write it: accent text, bold when it is the main one. */
@Composable
fun FrameButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, main: Boolean = false) {
    val colors = LocalColors.current
    Box(
        modifier.heightIn(min = 48.dp).clickable(onClick = onClick).semantics { role = Role.Button }.padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = colors.accent, fontWeight = if (main) FontWeight.Bold else FontWeight.Normal)
    }
}

/** The one filled button on a screen: the accent, the frame's small corners. */
@Composable
fun MainButton(onClick: () -> Unit, modifier: Modifier = Modifier, content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) {
    androidx.compose.material3.Button(onClick = onClick, modifier = modifier, shape = MaterialTheme.shapes.small, content = content)
}

/**
 * A screen's first line, as the terminal's list title: Back, the place's glyph in its color, the
 * title bold and bright, a dim or accent remark after it, and the menu at the right.
 */
@Composable
fun TitleLine(
    title: String,
    modifier: Modifier = Modifier,
    titleModifier: Modifier = Modifier,
    glyph: String? = null,
    glyphColor: Color = Color.Unspecified,
    glyphName: String? = null,
    suffix: String? = null,
    suffixColor: Color = Color.Unspecified,
    onBack: (() -> Unit)? = null,
    menu: (@Composable () -> Unit)? = null,
) {
    val colors = LocalColors.current
    Row(modifier.fillMaxWidth().heightIn(min = 56.dp).padding(end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        if (onBack != null) {
            TitleButton(Glyphs.BACK, "Back", onClick = onBack)
        } else {
            Spacer(Modifier.size(width = Sizes.edge, height = Sizes.touch))
        }
        if (!glyph.isNullOrEmpty()) Glyph(glyph, glyphColor, name = glyphName, fontSize = Sizes.titleGlyph)
        Text(
            title, style = MaterialTheme.typography.titleLarge, color = colors.bright, maxLines = 1, overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = suffix == null).then(titleModifier),
        )
        if (suffix != null) {
            Text(
                "  $suffix", color = suffixColor, maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
        menu?.invoke()
    }
}

/** A button on the title line (Back, the menu): an accent glyph at the title's size, 48dp to touch. */
@Composable
fun TitleButton(glyph: String, description: String, onClick: () -> Unit) {
    Box(
        Modifier.size(Sizes.touch).clickable(onClick = onClick).semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) { Text(glyph, color = LocalColors.current.accent, fontFamily = MonoFamily, fontSize = Sizes.titleGlyph) }
}

/** A section's header: its title (bold), then a muted rule to the end of the line. */
@Composable
fun SectionHeader(
    title: String,
    titleColor: Color,
    modifier: Modifier = Modifier,
    glyph: String? = null,
    glyphColor: Color = Color.Unspecified,
    glyphName: String? = null,
) {
    val colors = LocalColors.current
    // The rule spans the line; the title sits over its start on the background, as `Title ────`.
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.CenterStart) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(colors.muted).testTag("section-rule"))
        Row(Modifier.background(colors.background).padding(end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            if (!glyph.isNullOrEmpty()) Glyph(glyph, glyphColor, name = glyphName)
            Text(title, color = titleColor, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}
