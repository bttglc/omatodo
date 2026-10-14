package io.github.bttglc.omatodo

import androidx.compose.material3.Text
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.width
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.PaletteView

@RunWith(AndroidJUnit4::class)
class LookTest {
    @get:Rule
    val rule = createComposeRule()

    private val full = mapOf(
        "background" to "#1a1b26", "foreground" to "#a9b1d6", "accent" to "#7aa2f7", "dim" to "#565f89",
        "dark_foreground" to "#565f89", "muted" to "#3b4261", "selection" to "#283457",
        "red" to "#f7768e", "yellow" to "#e0af68", "green" to "#9ece6a", "cyan" to "#7dcfff",
        "blue" to "#7aa2f7", "magenta" to "#bb9af7", "brown" to "#75493d", "orange" to "#ff9e64",
    )

    private fun colors(map: Map<String, String>) = colorsFrom(PaletteView("test", map), dark = true)

    private fun hex(text: String) = Color(0xFF000000 or text.removePrefix("#").toLong(16))

    @Test
    fun listColorsFollowTheTerminal() {
        val c = colors(full)
        assertEquals(hex("#7aa2f7"), c.listColor("inbox"))
        assertEquals(hex("#e0af68"), c.listColor("today"))
        assertEquals(hex("#f7768e"), c.listColor("upcoming"))
        assertEquals(hex("#7dcfff"), c.listColor("anytime"))
        assertEquals(hex("#75493d"), c.listColor("someday"))
        assertEquals(hex("#9ece6a"), c.listColor("logbook"))
        assertEquals(c.dim, c.listColor("trash"))
    }

    @Test
    fun somedayFallsBackToYellow() {
        assertEquals(hex("#e0af68"), colors(full - "brown" - "orange").listColor("someday"))
        assertEquals(hex("#ff9e64"), colors(full - "brown").listColor("someday"))
    }

    @Test
    fun checkboxColors() {
        val c = colors(full)
        assertEquals(c.foreground, c.checkColor(done = false, canceled = false))
        assertEquals(c.accent, c.checkColor(done = true, canceled = false))
        assertEquals(c.dim, c.checkColor(done = true, canceled = true))
    }

    @Test
    fun typographyIsTheMonoFont() {
        val type = omatodoTypography()
        assertEquals(MonoFamily, type.bodyLarge.fontFamily)
        assertEquals(MonoFamily, type.labelLarge.fontFamily)
        assertEquals(23.sp, type.titleLarge.fontSize)
        assertEquals(FontWeight.Bold, type.titleLarge.fontWeight)
        assertEquals(17.sp, type.bodyLarge.fontSize)
        assertEquals(17.sp, type.labelLarge.fontSize)
        assertEquals(14.sp, type.bodySmall.fontSize)
        assertEquals(14.sp, type.labelSmall.fontSize)
    }

    @Test
    fun aGlyphGrowsWithThePhonesFontSize() {
        var scale by androidx.compose.runtime.mutableFloatStateOf(1f)
        rule.setContent {
            val density = androidx.compose.ui.platform.LocalDensity.current
            androidx.compose.runtime.CompositionLocalProvider(
                androidx.compose.ui.platform.LocalDensity provides androidx.compose.ui.unit.Density(density.density, scale),
            ) { Glyph(Glyphs.FLAG, Color.White, name = "flag") }
        }
        fun width(): Float {
            val bounds = rule.onNodeWithTag("glyph-flag", useUnmergedTree = true).getUnclippedBoundsInRoot()
            return (bounds.right - bounds.left).value
        }
        val widths = mutableListOf(width())
        scale = 2f
        rule.waitForIdle()
        widths += width()
        // Android scales large fonts on a curve; the cell follows the text, not the doubling.
        assertTrue("the cell grows with the font: $widths", widths[1] > widths[0] * 1.2f)
    }

    @Test
    fun fallbackGlyphsDraw() {
        rule.setContent { Text("Привет 日本 🙂", style = omatodoTypography().bodyLarge, modifier = Modifier.testTag("other")) }
        val bounds = rule.onNodeWithTag("other").getUnclippedBoundsInRoot()
        assertTrue("drawn with some width", bounds.right - bounds.left > 40.dp)
    }

    @Test
    fun frameShowsTitleAndButtons() {
        rule.setContent {
            FrameDialog(
                onDismissRequest = {},
                title = "New area",
                text = { Text("A name") },
                confirmButton = { androidx.compose.material3.TextButton(onClick = {}) { Text("Create") } },
                dismissButton = { androidx.compose.material3.TextButton(onClick = {}) { Text("Cancel") } },
            )
        }
        rule.onNodeWithText("New area").assertIsDisplayed()
        rule.onNodeWithText("A name").assertIsDisplayed()
        rule.onNodeWithText("Create").assertIsDisplayed()
        rule.onNodeWithText("Cancel").assertIsDisplayed()
    }

    @Test
    fun titleLineBackIsLabelled() {
        var back = false
        rule.setContent { TitleLine("Today", glyph = Glyphs.list("today"), glyphColor = Color.Yellow, glyphName = "today", onBack = { back = true }) }
        rule.onNodeWithText("Today").assertIsDisplayed()
        rule.onNodeWithTag("glyph-today", useUnmergedTree = true).assertExists()
        rule.onNodeWithContentDescription("Back").performClick()
        assertTrue(back)
    }

    @Test
    fun sectionRuleRunsToTheEdge() {
        rule.setContent {
            androidx.compose.runtime.CompositionLocalProvider(LocalColors provides colors(full)) {
                androidx.compose.foundation.layout.Box(Modifier.width(300.dp).testTag("line")) {
                    SectionHeader("Taxes", titleColor = Color.White)
                }
            }
        }
        val line = rule.onNodeWithTag("line").getUnclippedBoundsInRoot()
        val ruleBounds = rule.onNodeWithTag("section-rule", useUnmergedTree = true).getUnclippedBoundsInRoot()
        assertEquals(line.right.value, ruleBounds.right.value, 1f)
        assertTrue("the rule fills what the title leaves: $ruleBounds", ruleBounds.right - ruleBounds.left > 200.dp)
    }

    @Test
    fun theTypedLinesColorsAreTheSameTransformWhileTheyDontChange() {
        // A new transform on every keystroke made the field redo its work each time, and fast typing lost letters.
        val spans = listOf(uniffi.omatodo_ffi.SpanView(5u, 10u, "tag"))
        assertEquals(Spans(spans, colors(full)), Spans(spans.toList(), colors(full)))
    }
}
