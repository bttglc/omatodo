package io.github.bttglc.omatodo

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import uniffi.omatodo_ffi.PaletteView

/** The colors omatodo draws with: an Omarchy palette's roles, used exactly as the theme has them. */
data class OmatodoColors(
    val background: Color,
    val raised: Color,
    val foreground: Color,
    val bright: Color,
    val dim: Color,
    val muted: Color,
    val accent: Color,
    val selection: Color,
    val red: Color,
    val yellow: Color,
    val green: Color,
    val cyan: Color,
    val blue: Color,
    val magenta: Color,
    /** Someday's color: the palette's brown, else its orange, else its yellow (as the terminal). */
    val brown: Color = yellow,
) {
    val dark: Boolean get() = background.luminance() < 0.5f

    /** Material's roles, filled with these colors (nothing derived or adjusted). */
    val scheme: ColorScheme
        get() {
            val base = if (dark) darkColorScheme() else lightColorScheme()
            return base.copy(
                primary = accent, onPrimary = background, secondary = accent, onSecondary = background,
                background = background, onBackground = foreground, surface = background, onSurface = foreground,
                surfaceVariant = raised, onSurfaceVariant = dim, surfaceContainer = raised,
                surfaceContainerLow = raised, surfaceContainerHigh = raised, surfaceContainerHighest = raised,
                outline = muted, outlineVariant = muted, error = red, onError = background,
                inverseSurface = foreground, inverseOnSurface = background, inversePrimary = accent,
            )
        }
}

private fun hex(text: String?): Color? {
    val digits = text?.removePrefix("#") ?: return null
    if (digits.length != 6) return null
    return digits.toLongOrNull(16)?.let { Color(0xFF000000 or it) }
}

/** The phone's own look before a computer's palette arrives (or without sync). */
private val plainDark = OmatodoColors(
    background = Color(0xFF121212), raised = Color(0xFF1E1E1E), foreground = Color(0xFFE0E0E0), bright = Color.White,
    dim = Color(0xFF8A8A8A), muted = Color(0xFF3A3A3A), accent = Color(0xFF7AA2F7), selection = Color(0xFF2A2A2A),
    red = Color(0xFFE06C75), yellow = Color(0xFFE5C07B), green = Color(0xFF98C379), cyan = Color(0xFF56B6C2),
    blue = Color(0xFF61AFEF), magenta = Color(0xFFC678DD),
)

private val plainLight = OmatodoColors(
    background = Color.White, raised = Color(0xFFF2F2F2), foreground = Color(0xFF202020), bright = Color.Black,
    dim = Color(0xFF707070), muted = Color(0xFFD0D0D0), accent = Color(0xFF1E66F5), selection = Color(0xFFE6E6E6),
    red = Color(0xFFD20F39), yellow = Color(0xFFDF8E1D), green = Color(0xFF40A02B), cyan = Color(0xFF179299),
    blue = Color(0xFF1E66F5), magenta = Color(0xFF8839EF),
)

fun colorsFrom(palette: PaletteView?, dark: Boolean): OmatodoColors {
    val plain = if (dark) plainDark else plainLight
    val c = palette?.colors ?: return plain
    val background = hex(c["background"]) ?: return plain
    val foreground = hex(c["foreground"]) ?: plain.foreground
    return OmatodoColors(
        background = background,
        raised = hex(c["lighter_background"]) ?: hex(c["selection"]) ?: background,
        foreground = foreground,
        bright = hex(c["bright_foreground"]) ?: foreground,
        dim = hex(c["dark_foreground"]) ?: plain.dim,
        muted = hex(c["muted"]) ?: plain.muted,
        accent = hex(c["accent"]) ?: plain.accent,
        selection = hex(c["selection"]) ?: plain.selection,
        red = hex(c["red"]) ?: plain.red,
        yellow = hex(c["yellow"]) ?: plain.yellow,
        green = hex(c["green"]) ?: plain.green,
        cyan = hex(c["cyan"]) ?: plain.cyan,
        blue = hex(c["blue"]) ?: plain.blue,
        magenta = hex(c["magenta"]) ?: plain.magenta,
        brown = hex(c["brown"]) ?: hex(c["orange"]) ?: hex(c["yellow"]) ?: plain.yellow,
    )
}

val LocalColors = staticCompositionLocalOf { plainDark }

/** The palette for a dark (or light) phone. */
fun uniffi.omatodo_ffi.Palettes.pick(dark: Boolean): PaletteView? = if (dark) this.dark else light
