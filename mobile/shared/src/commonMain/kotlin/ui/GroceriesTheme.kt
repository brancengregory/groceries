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
 * the desktop and web mirrors when the design system changes.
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
    val overlay: Color,
    val border: Color,
    val text: Color,
    val textMuted: Color,
    val disabled: Color,
    val primary: Color,
    val primaryHover: Color,
    val primaryActive: Color,
    val primarySoft: Color,
    val onPrimary: Color,
    val danger: Color,
    val dangerBg: Color,
    val success: Color,
    val warning: Color,
    val info: Color,
)

val DarkGroceriesColors =
    GroceriesColors(
        bg = Color(0xFF141312),
        surface = Color(0xFF1F1D1A),
        raised = Color(0xFF2D2A27),
        overlay = Color(0xFF403C37),
        border = Color(0xFF49453F),
        text = Color(0xFFF6F1E9),
        textMuted = Color(0xFFB4AEA4),
        disabled = Color(0xFF8B857B),
        primary = Color(0xFF2F7D5B),
        primaryHover = Color(0xFF458969),
        primaryActive = Color(0xFF2C7052),
        primarySoft = Color(0xFF2A664B),
        onPrimary = Color(0xFFF6F1E9),
        danger = Color(0xFFE8564B),
        dangerBg = Color(0xFF332523),
        success = Color(0xFF5DB890),
        warning = Color(0xFFE3B45E),
        info = Color(0xFF5B93C2),
    )

val LightGroceriesColors =
    GroceriesColors(
        bg = Color(0xFFEBE6DD),
        surface = Color(0xFFF3EFE9),
        raised = Color(0xFFF9F6F1),
        overlay = Color(0xFFFFFDF7),
        border = Color(0xFFD4CDC3),
        text = Color(0xFF141312),
        textMuted = Color(0xFF5F5B55),
        disabled = Color(0xFF8B857B),
        primary = Color(0xFF2C7052),
        primaryHover = Color(0xFF458969),
        primaryActive = Color(0xFF2A664B),
        primarySoft = Color(0xFFD3DBD1),
        onPrimary = Color(0xFFF6F1E9),
        danger = Color(0xFFC1121F),
        dangerBg = Color(0xFFEBCCC9),
        success = Color(0xFF286E50),
        warning = Color(0xFF8A6414),
        info = Color(0xFF2C5F8A),
    )

val LocalGroceriesColors = staticCompositionLocalOf { DarkGroceriesColors }

object GroceriesTokens {
    // Spacing — tight 4px unit × 0.85.
    val Space1 = 3.4.dp
    val Space2 = 6.8.dp
    val Space3 = 10.2.dp
    val Space4 = 13.6.dp
    val Space5 = 20.4.dp
    val Space6 = 27.2.dp
    val Space7 = 40.8.dp
    val Space8 = 54.4.dp

    // Sharp radii.
    val RadiusSm = 1.dp
    val RadiusMd = 2.dp
    val RadiusLg = 3.dp
    val RadiusXl = 4.dp
    val RadiusFull = 9999.dp

    // Type scale.
    val FontSize2xs = 8.19
    val FontSizeXs = 10.24
    val FontSizeSm = 12.8
    val FontSizeMd = 16.0
    val FontSizeLg = 20.0
    val FontSizeXl = 25.0
    val FontSize2xl = 31.25
    val FontSize3xl = 39.06

    // Motion — snappy.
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
