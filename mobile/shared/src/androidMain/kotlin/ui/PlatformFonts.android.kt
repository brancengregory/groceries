package ui

import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import com.example.demokit.shared.R

actual fun platformDisplayFontFamily(): FontFamily = FontFamily(Font(R.font.league_spartan))

actual fun platformBodyFontFamily(): FontFamily = FontFamily(Font(R.font.ibm_plex_sans))
