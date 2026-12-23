package ui

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

/**
 * Design tokens mirrored from `design-system/tokens.css`.
 *
 * `tokens.css` is the single source of truth; keep these tables in sync with
 * the desktop and web mirrors when the design system changes. Light (Paper) is
 * the default; dark (Lamplight) follows the system or an explicit override.
 */
enum class ThemeMode(
    val label: String,
) {
    System("Auto"),
    Dark("Dark"),
    Light("Light"),
    ;

    fun next(): ThemeMode =
        when (this) {
            System -> Dark
            Dark -> Light
            Light -> System
        }
}

data class GroceriesColors(
    val bg: Color,
    val surface: Color,
    val raised: Color,
    val surfaceHover: Color,
    val surfacePressed: Color,
    val overlay: Color,
    val border: Color,
    val hairline: Color,
    val control: Color,
    val rule: Color,
    val text: Color,
    val textMuted: Color,
    val disabled: Color,
    val primary: Color,
    val primaryHover: Color,
    val primaryActive: Color,
    val primarySoft: Color,
    val onPrimary: Color,
    val accent: Color,
    val accentText: Color,
    val onAccent: Color,
    val danger: Color,
    val success: Color,
    val warning: Color,
    val info: Color,
    val focus: Color,
)

val DarkGroceriesColors =
    GroceriesColors(
        bg = Color(0xFF1B1510),
        surface = Color(0xFF241B14),
        raised = Color(0xFF31261C),
        surfaceHover = Color(0xFF31261C),
        surfacePressed = Color(0xFF1B1510),
        overlay = Color(0xFF4B4238),
        border = Color(0xFF4B4238),
        hairline = Color(0xFF474039),
        control = Color(0xFF928D83),
        rule = Color(0xFFD7D1C3),
        text = Color(0xFFF5EEE0),
        textMuted = Color(0xFFB5ACA4),
        disabled = Color(0xFFB5ACA4),
        primary = Color(0xFF2D6F4F),
        primaryHover = Color(0xFF2A674A),
        primaryActive = Color(0xFF265D43),
        primarySoft = Color(0xFF273829),
        onPrimary = Color(0xFFF5EEE0),
        accent = Color(0xFFD3162C),
        accentText = Color(0xFFF82B34),
        onAccent = Color(0xFFF5EEE0),
        danger = Color(0xFFF82B34),
        success = Color(0xFF7CC7A1),
        warning = Color(0xFFE3B45E),
        info = Color(0xFF7AA7D1),
        focus = Color(0xFFF82B34),
    )

val LightGroceriesColors =
    GroceriesColors(
        bg = Color(0xFFEFE5D0),
        surface = Color(0xFFFAF6ED),
        raised = Color(0xFFFFFDF7),
        surfaceHover = Color(0xFFF5EEE0),
        surfacePressed = Color(0xFFEFE5D0),
        overlay = Color(0xFFFFFFFF),
        border = Color(0xFFD7D1C3),
        hairline = Color(0xFFB4AB9A),
        control = Color(0xFF31261C),
        rule = Color(0xFF31261C),
        text = Color(0xFF1B1510),
        textMuted = Color(0xFF6B6259),
        disabled = Color(0xFF6B6259),
        primary = Color(0xFF2D6F4F),
        primaryHover = Color(0xFF2A674A),
        primaryActive = Color(0xFF265D43),
        primarySoft = Color(0xFFD9E0D4),
        onPrimary = Color(0xFFF5EEE0),
        accent = Color(0xFFD3162C),
        accentText = Color(0xFFC80024),
        onAccent = Color(0xFFF5EEE0),
        danger = Color(0xFFC80024),
        success = Color(0xFF2D6F4F),
        warning = Color(0xFF825C00),
        info = Color(0xFF1B6394),
        focus = Color(0xFFC80024),
    )

val LocalGroceriesColors = staticCompositionLocalOf { LightGroceriesColors }

object GroceriesTokens {
    // Spacing — clean 4px grid.
    val Space1 = 4.dp
    val Space2 = 8.dp
    val Space3 = 12.dp
    val Space4 = 16.dp
    val Space5 = 24.dp
    val Space6 = 32.dp
    val Space7 = 48.dp
    val Space8 = 64.dp

    // Sharp radii (0dp everywhere; full is for status dots only).
    val RadiusSm = 0.dp
    val RadiusMd = 0.dp
    val RadiusLg = 0.dp
    val RadiusXl = 0.dp
    val RadiusFull = 9999.dp

    // Type scale (15px base).
    val FontSize2xs = 11.0
    val FontSizeXs = 13.0
    val FontSizeSm = 15.0
    val FontSizeMd = 17.0
    val FontSizeLg = 21.0
    val FontSizeXl = 28.0
    val FontSize2xl = 42.0
    val FontSize3xl = 56.0
    val FontSize4xl = 72.0

    // Motion — 96 / 160 / 240 ms, overlays/menus/layout only.
    const val DurationFastMs = 96
    const val DurationBaseMs = 160
    const val DurationSlowMs = 240
    val EaseStandard = CubicBezierEasing(0.2f, 0f, 0f, 1f)
}

@Composable
fun GroceriesTheme(
    mode: ThemeMode = ThemeMode.System,
    content: @Composable () -> Unit,
) {
    val dark =
        when (mode) {
            ThemeMode.System -> isSystemInDarkTheme()
            ThemeMode.Dark -> true
            ThemeMode.Light -> false
        }
    val colors = if (dark) DarkGroceriesColors else LightGroceriesColors
    CompositionLocalProvider(LocalGroceriesColors provides colors, content = content)
}
