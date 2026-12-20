//! OKLCH theme palette supporting `System | Light | Dark` modes, dynamic accent colors,
//! font size scaling, frosted glass surfaces, and elevation shadows.

use rune::{Color, ColorScheme, Family, Shadow, TextStyle, oklch, oklcha};
use slat_core::{AccentColor, CornerRadius, ThemeMode, UiFontSize};

/// Semantic OKLCH color, shadow, & typography palette for Slat's native chrome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub font_scale: f32,
    pub slat_radius: f32,
    pub bg: Color,
    pub rail_bg: Color,
    pub surface: Color,
    pub surface_glass: Color,
    pub card_bg: Color,
    pub surface_hover: Color,
    pub surface_active: Color,
    pub surface_press: Color,
    pub well: Color,
    pub border: Color,
    pub border_subtle: Color,
    pub border_elevated: Color,
    pub border_focus: Color,
    pub highlight: Color,
    pub scrim: Color,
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

    pub fn title_style(&self, base_size: f32) -> TextStyle {
        TextStyle::new(base_size * self.font_scale, 600.0)
            .family(Family::Sans)
            .tracking(-0.15)
    }

    pub fn modal_shadows(&self) -> [Shadow; 3] {
        let (ambient_a, key_a) = if self.is_dark {
            (0.48, 0.34)
        } else {
            (0.16, 0.10)
        };
        [
            Shadow {
                x: 0.0,
                y: 22.0,
                blur: 56.0,
                spread: -4.0,
                color: oklcha(0.05, 0.01, 258.0, ambient_a),
                inset: false,
            },
            Shadow {
                x: 0.0,
                y: 6.0,
                blur: 16.0,
                spread: -2.0,
                color: oklcha(0.05, 0.01, 258.0, key_a),
                inset: false,
            },
            Shadow {
                x: 0.0,
                y: 1.0,
                blur: 0.0,
                spread: 0.0,
                color: self.highlight,
                inset: true,
            },
        ]
    }

    pub fn floating_shadows(&self) -> [Shadow; 3] {
        let (ambient_a, key_a) = if self.is_dark {
            (0.40, 0.28)
        } else {
            (0.12, 0.08)
        };
        [
            Shadow {
                x: 0.0,
                y: 10.0,
                blur: 28.0,
                spread: -2.0,
                color: oklcha(0.05, 0.01, 258.0, ambient_a),
                inset: false,
            },
            Shadow {
                x: 0.0,
                y: 2.0,
                blur: 8.0,
                spread: 0.0,
                color: oklcha(0.05, 0.01, 258.0, key_a),
                inset: false,
            },
            Shadow {
                x: 0.0,
                y: 1.0,
                blur: 0.0,
                spread: 0.0,
                color: self.highlight,
                inset: true,
            },
        ]
    }

    pub fn segment_shadow(&self) -> Shadow {
        Shadow {
            x: 0.0,
            y: 1.0,
            blur: 3.0,
            spread: 0.0,
            color: oklcha(0.05, 0.01, 258.0, if self.is_dark { 0.34 } else { 0.10 }),
            inset: false,
        }
    }

    pub fn slat_shadow(&self, focused: bool) -> Shadow {
        let alpha = match (self.is_dark, focused) {
            (true, true) => 0.36,
            (true, false) => 0.18,
            (false, true) => 0.10,
            (false, false) => 0.05,
        };
        if focused {
            Shadow {
                x: 0.0,
                y: 4.0,
                blur: 16.0,
                spread: 0.0,
                color: oklcha(0.05, 0.01, 258.0, alpha),
                inset: false,
            }
        } else {
            Shadow {
                x: 0.0,
                y: 1.0,
                blur: 4.0,
                spread: 0.0,
                color: oklcha(0.05, 0.01, 258.0, alpha),
                inset: false,
            }
        }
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
            bg: oklch(0.955, 0.005, 252.0),
            rail_bg: oklch(0.945, 0.006, 252.0),
            surface: oklch(0.992, 0.002, 252.0),
            surface_glass: oklcha(0.985, 0.003, 255.0, 0.88),
            card_bg: oklcha(0.955, 0.004, 255.0, 0.65),
            surface_hover: oklcha(0.20, 0.008, 255.0, 0.06),
            surface_active: oklcha(l, (c * 0.45).min(0.06), h, 0.14),
            surface_press: oklcha(0.20, 0.008, 255.0, 0.11),
            well: oklch(0.932, 0.006, 252.0),
            border: oklcha(0.20, 0.008, 255.0, 0.12),
            border_subtle: oklcha(0.20, 0.008, 255.0, 0.08),
            border_elevated: oklcha(0.20, 0.008, 255.0, 0.14),
            border_focus: oklcha(l, c, h, 0.65),
            highlight: oklcha(1.0, 0.0, 0.0, 0.72),
            scrim: oklcha(0.10, 0.01, 258.0, 0.24),
            fg: oklch(0.19, 0.010, 255.0),
            fg_muted: oklch(0.44, 0.010, 255.0),
            fg_subtle: oklch(0.57, 0.009, 255.0),
            accent,
            accent_fg: oklch(0.985, 0.003, 250.0),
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
            bg: oklch(0.135, 0.006, 256.0),
            rail_bg: oklch(0.155, 0.007, 256.0),
            surface: oklch(0.205, 0.008, 256.0),
            surface_glass: oklcha(0.185, 0.008, 258.0, 0.86),
            card_bg: oklcha(0.155, 0.007, 258.0, 0.65),
            surface_hover: oklcha(0.95, 0.005, 255.0, 0.07),
            surface_active: oklcha(l, (c * 0.45).min(0.06), h, 0.18),
            surface_press: oklcha(0.95, 0.005, 255.0, 0.12),
            well: oklch(0.125, 0.006, 256.0),
            border: oklcha(0.95, 0.005, 255.0, 0.12),
            border_subtle: oklcha(0.95, 0.005, 255.0, 0.08),
            border_elevated: oklcha(0.96, 0.004, 255.0, 0.16),
            border_focus: oklcha(l, c, h, 0.68),
            highlight: oklcha(1.0, 0.0, 0.0, 0.09),
            scrim: oklcha(0.04, 0.01, 258.0, 0.48),
            fg: oklch(0.935, 0.005, 250.0),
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
