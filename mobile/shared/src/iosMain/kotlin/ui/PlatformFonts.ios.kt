package ui

import androidx.compose.ui.text.font.FontFamily

// The native iOS bundle registers League Spartan and IBM Plex Sans via
// Info.plist; Compose uses the system family until the platform Font loader
// is wired for those resources.
actual fun platformDisplayFontFamily(): FontFamily = FontFamily.SansSerif

actual fun platformBodyFontFamily(): FontFamily = FontFamily.SansSerif
