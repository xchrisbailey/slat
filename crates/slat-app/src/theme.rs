//! OKLCH theme palette supporting `System | Light | Dark` modes.

use rune::{Color, ColorScheme, oklch, oklcha};
use slat_core::ThemeMode;

/// Semantic OKLCH color palette for Slat's minimal native chrome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePalette {
    pub is_dark: bool,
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

impl ThemePalette {
    pub fn light() -> Self {
        let accent = oklch(0.52, 0.14, 248.0);
        Self {
            is_dark: false,
            bg: oklch(0.96, 0.006, 250.0),
            rail_bg: oklch(0.94, 0.007, 250.0),
            surface: oklch(0.99, 0.003, 250.0),
            surface_hover: oklch(0.925, 0.008, 250.0),
            surface_active: oklch(0.90, 0.020, 248.0),
            well: oklch(0.93, 0.007, 250.0),
            border: oklch(0.86, 0.008, 250.0),
            border_focus: accent,
            fg: oklch(0.20, 0.010, 255.0),
            fg_muted: oklch(0.45, 0.010, 255.0),
            fg_subtle: oklch(0.58, 0.009, 255.0),
            accent,
            accent_soft: oklcha(0.52, 0.14, 248.0, 0.14),
            pill_bg: oklcha(0.52, 0.14, 248.0, 0.12),
            pill_fg: oklch(0.42, 0.13, 248.0),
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
        let accent = oklch(0.72, 0.13, 248.0);
        Self {
            is_dark: true,
            bg: oklch(0.14, 0.006, 255.0),
            rail_bg: oklch(0.165, 0.007, 255.0),
            surface: oklch(0.20, 0.008, 255.0),
            surface_hover: oklch(0.24, 0.009, 255.0),
            surface_active: oklch(0.27, 0.025, 248.0),
            well: oklch(0.12, 0.006, 255.0),
            border: oklch(0.27, 0.008, 255.0),
            border_focus: accent,
            fg: oklch(0.93, 0.005, 250.0),
            fg_muted: oklch(0.72, 0.008, 255.0),
            fg_subtle: oklch(0.56, 0.008, 255.0),
            accent,
            accent_soft: oklcha(0.72, 0.13, 248.0, 0.18),
            pill_bg: oklcha(0.72, 0.13, 248.0, 0.18),
            pill_fg: oklch(0.83, 0.11, 248.0),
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
        match mode {
            ThemeMode::System => {
                if system_dark {
                    Self::dark()
                } else {
                    Self::light()
                }
            }
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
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
