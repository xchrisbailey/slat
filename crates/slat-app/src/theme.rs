//! OKLCH theme palette supporting `System | Light | Dark` modes, dynamic accent colors,
//! font size scaling, and Slat corner radius.

use rune::{Color, ColorScheme, Family, TextStyle, oklch, oklcha};
use slat_core::{AccentColor, CornerRadius, ThemeMode, UiFontSize};

/// Semantic OKLCH color & typography palette for Slat's minimal native chrome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub font_scale: f32,
    pub slat_radius: f32,
    pub bg: Color,
    pub rail_bg: Color,
    pub surface: Color,
    pub surface_hover: Color,
    pub surface_active: Color,
    pub well: Color,
    pub border: Color,
    pub border_focus: Color,
    pub fg: Color,
    pub fg_muted: Color,
    pub fg_subtle: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub accent_soft: Color,
    pub pill_bg: Color,
    pub pill_fg: Color,
    pub success: Color,
    pub warning: Color,
    pub warning_soft: Color,
    pub danger: Color,
    pub danger_soft: Color,
    pub hint_bg: Color,
    pub hint_fg: Color,
    pub hint_matched: Color,
}

fn accent_oklch(accent: AccentColor, dark: bool) -> (f32, f32, f32) {
    match (accent, dark) {
        (AccentColor::Blue, false) => (0.52, 0.14, 248.0),
        (AccentColor::Blue, true) => (0.72, 0.13, 248.0),
        (AccentColor::Indigo, false) => (0.50, 0.16, 275.0),
        (AccentColor::Indigo, true) => (0.72, 0.15, 275.0),
        (AccentColor::Emerald, false) => (0.50, 0.13, 155.0),
        (AccentColor::Emerald, true) => (0.72, 0.14, 155.0),
        (AccentColor::Amber, false) => (0.58, 0.15, 68.0),
        (AccentColor::Amber, true) => (0.78, 0.14, 72.0),
        (AccentColor::Rose, false) => (0.53, 0.18, 12.0),
        (AccentColor::Rose, true) => (0.72, 0.17, 12.0),
        (AccentColor::Graphite, false) => (0.38, 0.012, 255.0),
        (AccentColor::Graphite, true) => (0.78, 0.012, 255.0),
    }
}

impl ThemePalette {
    pub fn text_style(&self, base_size: f32, weight: f32, family: Family) -> TextStyle {
        TextStyle::new(base_size * self.font_scale, weight).family(family)
    }

    pub fn accent_swatch(accent: AccentColor, dark: bool) -> Color {
        let (l, c, h) = accent_oklch(accent, dark);
        oklch(l, c, h)
    }

    pub fn light() -> Self {
        Self::light_with(
            AccentColor::default(),
            UiFontSize::default(),
            CornerRadius::default(),
        )
    }

    pub fn light_with(
        accent_choice: AccentColor,
        font_size: UiFontSize,
        radius: CornerRadius,
    ) -> Self {
        let (l, c, h) = accent_oklch(accent_choice, false);
        let accent = oklch(l, c, h);
        Self {
            is_dark: false,
            font_scale: font_size.scale(),
            slat_radius: radius.pts(),
            bg: oklch(0.96, 0.006, 250.0),
            rail_bg: oklch(0.94, 0.007, 250.0),
            surface: oklch(0.99, 0.003, 250.0),
            surface_hover: oklch(0.925, 0.008, 250.0),
            surface_active: oklch(0.90, (c * 0.15).min(0.03), h),
            well: oklch(0.93, 0.007, 250.0),
            border: oklch(0.86, 0.008, 250.0),
            border_focus: accent,
            fg: oklch(0.20, 0.010, 255.0),
            fg_muted: oklch(0.45, 0.010, 255.0),
            fg_subtle: oklch(0.58, 0.009, 255.0),
            accent,
            accent_fg: oklch(0.98, 0.004, 250.0),
            accent_soft: oklcha(l, c, h, 0.14),
            pill_bg: oklcha(l, c, h, 0.12),
            pill_fg: oklch((l - 0.10).max(0.28), c, h),
            success: oklch(0.52, 0.14, 150.0),
            warning: oklch(0.58, 0.15, 72.0),
            warning_soft: oklcha(0.76, 0.14, 76.0, 0.22),
            danger: oklch(0.54, 0.19, 25.0),
            danger_soft: oklcha(0.54, 0.18, 25.0, 0.14),
            hint_bg: oklch(0.84, 0.17, 88.0),
            hint_fg: oklch(0.18, 0.02, 85.0),
            hint_matched: oklch(0.55, 0.10, 88.0),
        }
    }

    pub fn dark() -> Self {
        Self::dark_with(
            AccentColor::default(),
            UiFontSize::default(),
            CornerRadius::default(),
        )
    }

    pub fn dark_with(
        accent_choice: AccentColor,
        font_size: UiFontSize,
        radius: CornerRadius,
    ) -> Self {
        let (l, c, h) = accent_oklch(accent_choice, true);
        let accent = oklch(l, c, h);
        Self {
            is_dark: true,
            font_scale: font_size.scale(),
            slat_radius: radius.pts(),
            bg: oklch(0.14, 0.006, 255.0),
            rail_bg: oklch(0.165, 0.007, 255.0),
            surface: oklch(0.20, 0.008, 255.0),
            surface_hover: oklch(0.24, 0.009, 255.0),
            surface_active: oklch(0.27, (c * 0.18).min(0.03), h),
            well: oklch(0.12, 0.006, 255.0),
            border: oklch(0.27, 0.008, 255.0),
            border_focus: accent,
            fg: oklch(0.93, 0.005, 250.0),
            fg_muted: oklch(0.72, 0.008, 255.0),
            fg_subtle: oklch(0.56, 0.008, 255.0),
            accent,
            accent_fg: oklch(0.14, 0.008, 255.0),
            accent_soft: oklcha(l, c, h, 0.18),
            pill_bg: oklcha(l, c, h, 0.18),
            pill_fg: oklch((l + 0.11).min(0.88), (c * 0.85).max(0.01), h),
            success: oklch(0.70, 0.14, 150.0),
            warning: oklch(0.78, 0.14, 75.0),
            warning_soft: oklcha(0.72, 0.14, 75.0, 0.20),
            danger: oklch(0.70, 0.17, 25.0),
            danger_soft: oklcha(0.65, 0.16, 25.0, 0.18),
            hint_bg: oklch(0.85, 0.17, 88.0),
            hint_fg: oklch(0.15, 0.02, 85.0),
            hint_matched: oklch(0.52, 0.08, 88.0),
        }
    }

    pub fn for_mode(mode: ThemeMode, system_dark: bool) -> Self {
        Self::for_appearance(
            mode,
            AccentColor::default(),
            UiFontSize::default(),
            CornerRadius::default(),
            system_dark,
        )
    }

    pub fn for_appearance(
        mode: ThemeMode,
        accent: AccentColor,
        font_size: UiFontSize,
        corner_radius: CornerRadius,
        system_dark: bool,
    ) -> Self {
        let dark = match mode {
            ThemeMode::System => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        if dark {
            Self::dark_with(accent, font_size, corner_radius)
        } else {
            Self::light_with(accent, font_size, corner_radius)
        }
    }
}

pub fn color_scheme_of(mode: ThemeMode) -> ColorScheme {
    match mode {
        ThemeMode::System => ColorScheme::System,
        ThemeMode::Light => ColorScheme::Light,
        ThemeMode::Dark => ColorScheme::Dark,
    }
}
