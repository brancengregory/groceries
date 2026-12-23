//! Native mirror of `design-system/tokens.css` for the GPUI desktop shell.
//!
//! `tokens.css` remains the single source of truth. Groceries picks green as
//! its primary hue and derives every accent from green + ink/paper. Light
//! (Paper) is the design-system default; dark (Lamplight) follows the system
//! appearance unless the user overrides the theme in-app.

#![allow(dead_code)]

use gpui::{BoxShadow, ColorExt, Window, WindowAppearance, px, rgb, rgb_to_hsla};

/// Display typeface bundled under `desktop/assets/fonts/`.
pub const DISPLAY_FONT: &str = "League Spartan";
/// Body typeface bundled under `desktop/assets/fonts/`.
pub const BODY_FONT: &str = "IBM Plex Sans";

/// Spacing tokens (`--ds-space-1..8`, clean 4px grid).
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_5: f32 = 24.0;
pub const SPACE_6: f32 = 32.0;
pub const SPACE_7: f32 = 48.0;
pub const SPACE_8: f32 = 64.0;

/// Sharp radii (`--ds-radius-sm..xl` are 0px aliases; full is for status dots only).
pub const RADIUS_SM: f32 = 0.0;
pub const RADIUS_MD: f32 = 0.0;
pub const RADIUS_LG: f32 = 0.0;
pub const RADIUS_XL: f32 = 0.0;
pub const RADIUS_FULL: f32 = 9999.0;

/// Type scale (`--ds-font-size-*`, 15px base).
pub const FONT_SIZE_2XS: f32 = 11.0;
pub const FONT_SIZE_XS: f32 = 13.0;
pub const FONT_SIZE_SM: f32 = 15.0;
pub const FONT_SIZE_MD: f32 = 17.0;
pub const FONT_SIZE_LG: f32 = 21.0;
pub const FONT_SIZE_XL: f32 = 28.0;
pub const FONT_SIZE_2XL: f32 = 42.0;
pub const FONT_SIZE_3XL: f32 = 56.0;
pub const FONT_SIZE_4XL: f32 = 72.0;

/// Disabled controls use the muted token at 42% opacity.
pub const DISABLED_OPACITY: f32 = 0.42;

/// `--ds-color-ledge` alpha (same in both themes).
pub const LEDGE_ALPHA: f32 = 0.55;

/// `--ds-color-field-inset` alphas: 0.2 on paper, 0.45 on ink.
pub const FIELD_INSET_ALPHA_LIGHT: f32 = 0.2;
pub const FIELD_INSET_ALPHA_DARK: f32 = 0.45;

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
            Self::System => "Auto",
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
    pub surface_hover: u32,
    pub surface_pressed: u32,
    pub overlay: u32,
    pub border: u32,
    pub hairline: u32,
    pub control: u32,
    pub rule: u32,
    pub text: u32,
    pub text_muted: u32,
    pub disabled: u32,
    pub primary: u32,
    pub primary_hover: u32,
    pub primary_active: u32,
    pub primary_soft: u32,
    pub on_primary: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub on_accent: u32,
    pub button_bg: u32,
    pub button_hover: u32,
    pub danger: u32,
    pub success: u32,
    pub warning: u32,
    pub info: u32,
    pub focus: u32,
    pub ledge: u32,
    pub field_inset: u32,
}

impl Theme {
    /// Dark (Lamplight) table from `design-system/docs/using-in-groceries.md`.
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            bg: 0x001b_1510,
            surface: 0x0024_1b14,
            raised: 0x0031_261c,
            surface_hover: 0x0031_261c,
            surface_pressed: 0x001b_1510,
            overlay: 0x004b_4238,
            border: 0x004b_4238,
            hairline: 0x0047_4039,
            control: 0x0092_8d83,
            rule: 0x00d7_d1c3,
            text: 0x00f5_eee0,
            text_muted: 0x00b5_aca4,
            disabled: 0x00b5_aca4,
            primary: 0x002d_6f4f,
            primary_hover: 0x002a_674a,
            primary_active: 0x0026_5d43,
            primary_soft: 0x0027_3829,
            on_primary: 0x00f5_eee0,
            accent: 0x00d3_162c,
            accent_text: 0x00f8_2b34,
            on_accent: 0x00f5_eee0,
            button_bg: 0x0024_1b14,
            button_hover: 0x0031_261c,
            danger: 0x00f8_2b34,
            success: 0x007c_c7a1,
            warning: 0x00e3_b45e,
            info: 0x007a_a7d1,
            focus: 0x00f8_2b34,
            ledge: 0x0000_0000,
            field_inset: 0x0000_0000,
        }
    }

    /// Light (Paper, default) table from `design-system/docs/using-in-groceries.md`.
    #[must_use]
    pub const fn light() -> Self {
        Self {
            bg: 0x00ef_e5d0,
            surface: 0x00fa_f6ed,
            raised: 0x00ff_fdf7,
            surface_hover: 0x00f5_eee0,
            surface_pressed: 0x00ef_e5d0,
            overlay: 0x00ff_ffff,
            border: 0x00d7_d1c3,
            hairline: 0x00b4_ab9a,
            control: 0x0031_261c,
            rule: 0x0031_261c,
            text: 0x001b_1510,
            text_muted: 0x006b_6259,
            disabled: 0x006b_6259,
            primary: 0x002d_6f4f,
            primary_hover: 0x002a_674a,
            primary_active: 0x0026_5d43,
            primary_soft: 0x00d9_e0d4,
            on_primary: 0x00f5_eee0,
            accent: 0x00d3_162c,
            accent_text: 0x00c8_0024,
            on_accent: 0x00f5_eee0,
            button_bg: 0x00fa_f6ed,
            button_hover: 0x00f5_eee0,
            danger: 0x00c8_0024,
            success: 0x002d_6f4f,
            warning: 0x0082_5c00,
            info: 0x001b_6394,
            focus: 0x00c8_0024,
            ledge: 0x0031_261c,
            field_inset: 0x0031_261c,
        }
    }

    #[must_use]
    pub const fn is_dark(self) -> bool {
        self.bg == Self::dark().bg
    }

    #[must_use]
    pub const fn field_inset_alpha(self) -> f32 {
        if self.is_dark() {
            FIELD_INSET_ALPHA_DARK
        } else {
            FIELD_INSET_ALPHA_LIGHT
        }
    }
}

/// Resolves the active palette from an explicit mode and the window appearance.
/// Light is the default; dark follows the OS or an explicit override.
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

fn with_alpha(hex: u32, alpha: f32) -> gpui::Hsla {
    rgb_to_hsla(rgb(hex)).opacity(alpha)
}

/// Hard-edge elevation `--ds-shadow-ledge`: 2px solid bottom ledge, no blur.
#[must_use]
pub fn shadow_ledge(theme: &Theme) -> Vec<BoxShadow> {
    vec![BoxShadow::new(
        px(0.0),
        px(2.0),
        with_alpha(theme.ledge, LEDGE_ALPHA),
    )]
}

/// Hard-edge primary halo `--ds-shadow-halo`: 2px bg gap, 2px text ring.
#[must_use]
pub fn shadow_halo(theme: &Theme) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(0.0), rgb(theme.bg)).spread_radius(px(2.0)),
        BoxShadow::new(px(0.0), px(0.0), rgb(theme.text)).spread_radius(px(4.0)),
    ]
}

/// Pressed primary halo `--ds-shadow-halo-pressed`: 1px gap, 1px ring.
#[must_use]
pub fn shadow_halo_pressed(theme: &Theme) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(0.0), rgb(theme.bg)).spread_radius(px(1.0)),
        BoxShadow::new(px(0.0), px(0.0), rgb(theme.text)).spread_radius(px(3.0)),
    ]
}

/// Input inset edge `--ds-color-field-inset`: 1px hard inset on the top-left.
#[must_use]
pub fn field_inset_shadow(theme: &Theme) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(
            px(1.0),
            px(1.0),
            with_alpha(theme.field_inset, theme.field_inset_alpha()),
        )
        .inset(),
    ]
}

/// No elevation (`--ds-shadow-none`).
#[must_use]
pub fn no_shadow() -> Vec<BoxShadow> {
    Vec::new()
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
        assert_eq!(theme.bg, 0x001b_1510);
        assert_eq!(theme.surface, 0x0024_1b14);
        assert_eq!(theme.raised, 0x0031_261c);
        assert_eq!(theme.surface_hover, 0x0031_261c);
        assert_eq!(theme.surface_pressed, 0x001b_1510);
        assert_eq!(theme.overlay, 0x004b_4238);
        assert_eq!(theme.border, 0x004b_4238);
        assert_eq!(theme.hairline, 0x0047_4039);
        assert_eq!(theme.control, 0x0092_8d83);
        assert_eq!(theme.rule, 0x00d7_d1c3);
        assert_eq!(theme.text, 0x00f5_eee0);
        assert_eq!(theme.text_muted, 0x00b5_aca4);
        assert_eq!(theme.disabled, 0x00b5_aca4);
        assert_eq!(theme.primary, 0x002d_6f4f);
        assert_eq!(theme.primary_hover, 0x002a_674a);
        assert_eq!(theme.primary_active, 0x0026_5d43);
        assert_eq!(theme.primary_soft, 0x0027_3829);
        assert_eq!(theme.on_primary, 0x00f5_eee0);
        assert_eq!(theme.accent, 0x00d3_162c);
        assert_eq!(theme.accent_text, 0x00f8_2b34);
        assert_eq!(theme.danger, 0x00f8_2b34);
        assert_eq!(theme.success, 0x007c_c7a1);
        assert_eq!(theme.warning, 0x00e3_b45e);
        assert_eq!(theme.info, 0x007a_a7d1);
        assert_eq!(theme.focus, 0x00f8_2b34);
        assert_eq!(theme.ledge, 0x0000_0000);
        assert_eq!(theme.field_inset, 0x0000_0000);
    }

    #[test]
    fn light_palette_matches_design_system_table() {
        let theme = Theme::light();
        assert_eq!(theme.bg, 0x00ef_e5d0);
        assert_eq!(theme.surface, 0x00fa_f6ed);
        assert_eq!(theme.raised, 0x00ff_fdf7);
        assert_eq!(theme.surface_hover, 0x00f5_eee0);
        assert_eq!(theme.surface_pressed, 0x00ef_e5d0);
        assert_eq!(theme.overlay, 0x00ff_ffff);
        assert_eq!(theme.border, 0x00d7_d1c3);
        assert_eq!(theme.hairline, 0x00b4_ab9a);
        assert_eq!(theme.control, 0x0031_261c);
        assert_eq!(theme.rule, 0x0031_261c);
        assert_eq!(theme.text, 0x001b_1510);
        assert_eq!(theme.text_muted, 0x006b_6259);
        assert_eq!(theme.disabled, 0x006b_6259);
        assert_eq!(theme.primary, 0x002d_6f4f);
        assert_eq!(theme.primary_hover, 0x002a_674a);
        assert_eq!(theme.primary_active, 0x0026_5d43);
        assert_eq!(theme.primary_soft, 0x00d9_e0d4);
        assert_eq!(theme.on_primary, 0x00f5_eee0);
        assert_eq!(theme.accent, 0x00d3_162c);
        assert_eq!(theme.accent_text, 0x00c8_0024);
        assert_eq!(theme.danger, 0x00c8_0024);
        assert_eq!(theme.success, 0x002d_6f4f);
        assert_eq!(theme.warning, 0x0082_5c00);
        assert_eq!(theme.info, 0x001b_6394);
        assert_eq!(theme.focus, 0x00c8_0024);
        assert_eq!(theme.ledge, 0x0031_261c);
        assert_eq!(theme.field_inset, 0x0031_261c);
    }

    #[test]
    fn spacing_and_type_follow_the_new_scale() {
        assert_eq!(
            [
                SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5, SPACE_6, SPACE_7, SPACE_8,
            ],
            [4.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0]
        );
        assert_eq!(
            [
                FONT_SIZE_2XS,
                FONT_SIZE_XS,
                FONT_SIZE_SM,
                FONT_SIZE_MD,
                FONT_SIZE_LG,
                FONT_SIZE_XL,
                FONT_SIZE_2XL,
                FONT_SIZE_3XL,
                FONT_SIZE_4XL,
            ],
            [11.0, 13.0, 15.0, 17.0, 21.0, 28.0, 42.0, 56.0, 72.0]
        );
        assert_eq!([RADIUS_SM, RADIUS_MD, RADIUS_LG, RADIUS_XL], [0.0; 4]);
    }

    #[test]
    fn theme_mode_cycles_through_auto_dark_light() {
        assert_eq!(ThemeMode::System.cycle(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.cycle(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.cycle(), ThemeMode::System);
        assert_eq!(ThemeMode::System.label(), "Auto");
    }

    #[test]
    fn hard_edge_shadows_have_no_blur() {
        let theme = Theme::light();
        for shadow in [
            shadow_ledge(&theme),
            shadow_halo(&theme),
            shadow_halo_pressed(&theme),
            field_inset_shadow(&theme),
        ] {
            assert!(shadow.iter().all(|layer| layer.blur_radius == px(0.0)));
        }
        assert!(no_shadow().is_empty());
    }

    #[test]
    fn easing_tracks_cubic_bezier_endpoints() {
        assert!((ease_standard(0.0)).abs() < 0.001);
        assert!(ease_standard(0.5) > 0.8);
        assert!((ease_standard(1.0) - 1.0).abs() < 0.001);
    }
}
