package ui

import androidx.compose.ui.text.font.FontFamily

/** Bundled display/body families supplied by each platform source set. */
expect fun platformDisplayFontFamily(): FontFamily

expect fun platformBodyFontFamily(): FontFamily
