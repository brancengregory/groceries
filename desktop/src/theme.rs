//! Native mirror of `design-system/tokens.css` for the GPUI desktop shell.
//!
//! `tokens.css` remains the single source of truth. Groceries picks green as
//! its primary hue and derives every accent from green + ink/paper. The dark
//! table is the design-system default; light follows the system appearance
//! unless the user overrides the theme in-app.

#![allow(dead_code)]

use gpui::{BoxShadow, Window, WindowAppearance, hsla, px};

/// Display typeface bundled under `desktop/assets/fonts/`.
pub const DISPLAY_FONT: &str = "League Spartan";
/// Body typeface bundled under `desktop/assets/fonts/`.
pub const BODY_FONT: &str = "IBM Plex Sans";

/// Tight spacing tokens (`--ds-space-1..8`).
pub const SPACE_1: f32 = 3.4;
pub const SPACE_2: f32 = 6.8;
pub const SPACE_3: f32 = 10.2;
pub const SPACE_4: f32 = 13.6;
pub const SPACE_5: f32 = 20.4;
pub const SPACE_6: f32 = 27.2;
pub const SPACE_7: f32 = 40.8;
pub const SPACE_8: f32 = 54.4;

/// Sharp radii (`--ds-radius-sm..xl`).
pub const RADIUS_SM: f32 = 1.0;
pub const RADIUS_MD: f32 = 2.0;
pub const RADIUS_LG: f32 = 3.0;
pub const RADIUS_XL: f32 = 4.0;
pub const RADIUS_FULL: f32 = 9999.0;

/// Type scale (`--ds-font-size-*`).
pub const FONT_SIZE_XS: f32 = 10.24;
pub const FONT_SIZE_SM: f32 = 12.8;
pub const FONT_SIZE_MD: f32 = 16.0;
pub const FONT_SIZE_LG: f32 = 20.0;
pub const FONT_SIZE_XL: f32 = 25.0;
pub const FONT_SIZE_2XL: f32 = 31.25;

/// Motion durations (`--ds-duration-fast/base/slow`).
pub const DURATION_FAST_MS: u64 = 96;
pub const DURATION_BASE_MS: u64 = 160;
pub const DURATION_SLOW_MS: u64 = 240;

/// Explicit appearance override, matching `tokens.css`'s system + override strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl ThemeMode {
    #[must_use]
    pub fn cycle(self) -> Self {
        match self {
            Self::System => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::System,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

/// Resolved palette values for the current appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub bg: u32,
    pub surface: u32,
    pub raised: u32,
    pub overlay: u32,
    pub border: u32,
    pub text: u32,
    pub text_muted: u32,
    pub disabled: u32,
    pub primary: u32,
    pub primary_hover: u32,
    pub primary_active: u32,
    pub primary_soft: u32,
    pub on_primary: u32,
    pub button_bg: u32,
    pub button_hover: u32,
    pub danger: u32,
    pub danger_bg: u32,
    pub success: u32,
    pub warning: u32,
    pub info: u32,
}

impl Theme {
    /// Dark table from `design-system/docs/using-in-groceries.md`.
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            bg: 0x0014_1312,
            surface: 0x001f_1d1a,
            raised: 0x002d_2a27,
            overlay: 0x0040_3c37,
            border: 0x0049_453f,
            text: 0x00f6_f1e9,
            text_muted: 0x00b4_aea4,
            disabled: 0x008b_857b,
            primary: 0x002f_7d5b,
            primary_hover: 0x0045_8969,
            primary_active: 0x002c_7052,
            primary_soft: 0x002a_664b,
            on_primary: 0x00f6_f1e9,
            button_bg: 0x002d_2a27,
            button_hover: 0x0040_3c37,
            danger: 0x00e8_564b,
            danger_bg: 0x0033_2523,
            success: 0x005d_b890,
            warning: 0x00e3_b45e,
            info: 0x005b_93c2,
        }
    }

    /// Light table from `design-system/docs/using-in-groceries.md`.
    #[must_use]
    pub const fn light() -> Self {
        Self {
            bg: 0x00eb_e6dd,
            surface: 0x00f3_efe9,
            raised: 0x00f9_f6f1,
            overlay: 0x00ff_fdf7,
            border: 0x00d4_cdc3,
            text: 0x0014_1312,
            text_muted: 0x005f_5b55,
            disabled: 0x008b_857b,
            primary: 0x002c_7052,
            primary_hover: 0x0045_8969,
            primary_active: 0x002a_664b,
            primary_soft: 0x00d3_dbd1,
            on_primary: 0x00f6_f1e9,
            button_bg: 0x00f9_f6f1,
            button_hover: 0x00ff_fdf7,
            danger: 0x00c1_121f,
            danger_bg: 0x00eb_ccc9,
            success: 0x0028_6e50,
            warning: 0x008a_6414,
            info: 0x002c_5f8a,
        }
    }

    #[must_use]
    pub const fn is_dark(self) -> bool {
        self.bg == Self::dark().bg
    }
}

/// Resolves the active palette from an explicit mode and the window appearance.
#[must_use]
pub fn resolve(mode: ThemeMode, window: &Window) -> Theme {
    match mode {
        ThemeMode::Dark => Theme::dark(),
        ThemeMode::Light => Theme::light(),
        ThemeMode::System => match window.appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Theme::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Theme::light(),
        },
    }
}

/// Subtle shadows (`--ds-shadow-*`: 35% black).
#[must_use]
pub fn shadow_sm() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(0.95), hsla(0.0, 0.0, 0.0, 0.35)).blur_radius(px(1.9))]
}

#[must_use]
pub fn shadow_md() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(3.8), hsla(0.0, 0.0, 0.0, 0.35)).blur_radius(px(11.4))]
}

#[allow(dead_code)]
#[must_use]
pub fn shadow_lg() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(11.4), hsla(0.0, 0.0, 0.0, 0.35)).blur_radius(px(30.4))]
}

#[allow(dead_code)]
#[must_use]
pub fn shadow_xl() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(19.0), hsla(0.0, 0.0, 0.0, 0.35)).blur_radius(px(45.6))]
}

/// `cubic-bezier(0.2, 0, 0, 1)` — the design system's standard easing.
#[must_use]
pub fn ease_standard(progress: f32) -> f32 {
    let target = progress.clamp(0.0, 1.0);
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..14 {
        let mid = (low + high) / 2.0;
        if bezier_axis(mid, 0.2, 0.0) < target {
            low = mid;
        } else {
            high = mid;
        }
    }
    bezier_axis((low + high) / 2.0, 0.0, 1.0)
}

fn bezier_axis(parameter: f32, control_1: f32, control_2: f32) -> f32 {
    let inverse = 1.0 - parameter;
    3.0 * inverse * inverse * parameter * control_1
        + 3.0 * inverse * parameter * parameter * control_2
        + parameter * parameter * parameter
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_palette_matches_design_system_table() {
        let theme = Theme::dark();
        assert_eq!(theme.bg, 0x0014_1312);
        assert_eq!(theme.surface, 0x001f_1d1a);
        assert_eq!(theme.raised, 0x002d_2a27);
        assert_eq!(theme.overlay, 0x0040_3c37);
        assert_eq!(theme.border, 0x0049_453f);
        assert_eq!(theme.text, 0x00f6_f1e9);
        assert_eq!(theme.text_muted, 0x00b4_aea4);
        assert_eq!(theme.disabled, 0x008b_857b);
        assert_eq!(theme.primary, 0x002f_7d5b);
        assert_eq!(theme.primary_hover, 0x0045_8969);
        assert_eq!(theme.primary_active, 0x002c_7052);
        assert_eq!(theme.primary_soft, 0x002a_664b);
        assert_eq!(theme.danger, 0x00e8_564b);
        assert_eq!(theme.danger_bg, 0x0033_2523);
        assert_eq!(theme.success, 0x005d_b890);
        assert_eq!(theme.warning, 0x00e3_b45e);
        assert_eq!(theme.info, 0x005b_93c2);
    }

    #[test]
    fn light_palette_matches_design_system_table() {
        let theme = Theme::light();
        assert_eq!(theme.bg, 0x00eb_e6dd);
        assert_eq!(theme.surface, 0x00f3_efe9);
        assert_eq!(theme.raised, 0x00f9_f6f1);
        assert_eq!(theme.overlay, 0x00ff_fdf7);
        assert_eq!(theme.border, 0x00d4_cdc3);
        assert_eq!(theme.text, 0x0014_1312);
        assert_eq!(theme.text_muted, 0x005f_5b55);
        assert_eq!(theme.success, 0x0028_6e50);
        assert_eq!(theme.warning, 0x008a_6414);
        assert_eq!(theme.danger, 0x00c1_121f);
        assert_eq!(theme.info, 0x002c_5f8a);
    }

    #[test]
    fn theme_mode_cycles_through_system_dark_light() {
        assert_eq!(ThemeMode::System.cycle(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.cycle(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.cycle(), ThemeMode::System);
    }

    #[test]
    fn easing_tracks_cubic_bezier_endpoints() {
        assert!((ease_standard(0.0)).abs() < 0.001);
        assert!(ease_standard(0.5) > 0.8);
        assert!((ease_standard(1.0) - 1.0).abs() < 0.001);
    }
}
