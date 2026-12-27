//! OKLCH theme palette supporting 5 curated presets (`Classic`, `NeoTokyo`, `MacOsGlass`,
//! `PaperStudio`, `SpatialAurora`), `System | Light | Dark` modes, dynamic accent colors,
//! font size scaling, native macOS `SystemMaterial` vibrancy, frosted glass surfaces,
//! gradients, and elevation shadows.

use rune::{Color, ColorScheme, Family, Shadow, SystemMaterial, TextStyle, oklch, oklcha};
use slat_core::{AccentColor, CornerRadius, ThemeMode, ThemePreset, UiFontSize};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
struct ThemeCacheKey {
    preset: ThemePreset,
    mode: ThemeMode,
    accent: AccentColor,
    font_size: UiFontSize,
    corner_radius: CornerRadius,
    system_dark: bool,
}

thread_local! {
    static THEME_PALETTE_CACHE: Cell<Option<(ThemeCacheKey, ThemePalette)>> = const { Cell::new(None) };
}

/// Visual focus indicator treatment for the active Slat card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusStyle {
    /// Subtle 1pt accent hairline (Classic).
    Hairline,
    /// Luminous 1.5pt rim with outer plasma glow shadow (Neo-Tokyo).
    NeonGlow,
    /// Calm 2pt system-accent focus ring with soft ambient lift (macOS Glass).
    AppleRing,
    /// Signature 3pt warm terracotta top accent bar (Paper Studio).
    TopStripe,
    /// Luminous frosted glass rim with ambient shadow (Spatial Aurora).
    AuroraRim,
}

/// Optional floating bottom bar rendered inside the workspace canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomDockStyle {
    /// No floating bottom dock (Classic, Neo-Tokyo, Spatial Aurora).
    None,
    /// Whisper-quiet Strip pagination dots & shortcut hints (macOS Glass).
    StripDots,
    /// Tactile floating bottom command & URL trigger pill (Paper Studio).
    CommandPill,
}

/// Semantic OKLCH color, shadow, material, & typography palette for Slat's native chrome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePalette {
    pub preset: ThemePreset,
    pub is_dark: bool,
    pub font_scale: f32,
    pub slat_radius: f32,
    pub focus_style: FocusStyle,
    pub bottom_dock: BottomDockStyle,
    pub friendly_labels: bool,
    pub backdrop_saturate: f32,
    pub shell_material: Option<SystemMaterial>,
    pub sidebar_material: Option<SystemMaterial>,
    pub shell_gradient: Option<(Color, Color)>,
    pub glow_color: Option<Color>,
    pub focus_stripe_color: Option<Color>,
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
    pub mode_normal_bg: Color,
    pub mode_normal_fg: Color,
    pub success: Color,
    pub warning: Color,
    pub warning_soft: Color,
    pub danger: Color,
    pub danger_soft: Color,
    pub hint_bg: Color,
    pub hint_fg: Color,
    pub hint_border: Color,
    pub hint_matched: Color,
    pub hint_glow: Option<Color>,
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

fn preset_accent_oklch(preset: ThemePreset, accent: AccentColor, dark: bool) -> (f32, f32, f32) {
    match (preset, accent, dark) {
        // Neo-Tokyo defaults to electric Shibuya cyan when using default Blue accent.
        (ThemePreset::NeoTokyo, AccentColor::Blue, true) => (0.83, 0.15, 202.0),
        (ThemePreset::NeoTokyo, AccentColor::Blue, false) => (0.54, 0.14, 205.0),
        // macOS Glass uses authentic Apple system blue for Blue accent.
        (ThemePreset::MacOsGlass, AccentColor::Blue, false) => (0.58, 0.19, 255.0),
        (ThemePreset::MacOsGlass, AccentColor::Blue, true) => (0.70, 0.17, 254.0),
        // Paper Studio uses warm Braun terracotta when Amber is chosen.
        (ThemePreset::PaperStudio, AccentColor::Amber, false) => (0.58, 0.17, 36.0),
        (ThemePreset::PaperStudio, AccentColor::Amber, true) => (0.71, 0.16, 38.0),
        // Spatial Aurora uses luminous dusk lavender-indigo when Indigo is chosen.
        (ThemePreset::SpatialAurora, AccentColor::Indigo, true) => (0.74, 0.16, 286.0),
        (ThemePreset::SpatialAurora, AccentColor::Indigo, false) => (0.52, 0.17, 282.0),
        _ => accent_oklch(accent, dark),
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

    /// Dual-tone swatch preview colors for the Settings -> Appearance theme preset picker.
    pub fn preset_swatch(preset: ThemePreset) -> (Color, Color) {
        match preset {
            ThemePreset::Classic => (oklch(0.18, 0.008, 256.0), oklch(0.72, 0.13, 248.0)),
            ThemePreset::NeoTokyo => (oklch(0.14, 0.025, 258.0), oklch(0.83, 0.15, 202.0)),
            ThemePreset::MacOsGlass => (oklch(0.95, 0.012, 248.0), oklch(0.58, 0.19, 255.0)),
            ThemePreset::PaperStudio => (oklch(0.94, 0.016, 80.0), oklch(0.58, 0.17, 36.0)),
            ThemePreset::SpatialAurora => (oklch(0.25, 0.075, 294.0), oklch(0.70, 0.17, 344.0)),
        }
    }

    /// Per-Space indicator dot color for presets with color-coded Spaces.
    pub fn space_dot_color(&self, space_idx: usize) -> Color {
        match self.preset {
            ThemePreset::PaperStudio => match space_idx % 4 {
                0 => oklch(0.58, 0.17, 36.0),  // Terracotta
                1 => oklch(0.56, 0.10, 158.0), // Sage
                2 => oklch(0.68, 0.14, 78.0),  // Ochre
                _ => oklch(0.52, 0.10, 245.0), // Slate blue
            },
            ThemePreset::NeoTokyo => match space_idx % 4 {
                0 => oklch(0.83, 0.15, 202.0), // Shibuya Cyan
                1 => oklch(0.68, 0.21, 355.0), // Neon Vermilion
                2 => oklch(0.81, 0.16, 78.0),  // Amber
                _ => oklch(0.74, 0.15, 160.0), // Emerald
            },
            ThemePreset::SpatialAurora => match space_idx % 4 {
                0 => oklch(0.73, 0.17, 340.0), // Dusk Rose
                1 => oklch(0.74, 0.14, 210.0), // Glacial Teal
                2 => oklch(0.78, 0.15, 65.0),  // Warm Sunset
                _ => oklch(0.74, 0.16, 286.0), // Indigo Violet
            },
            ThemePreset::Classic | ThemePreset::MacOsGlass => self.accent,
        }
    }

    /// Atmospheric window gradient for Space-adaptive aurora and cyber-noir backdrops.
    pub fn shell_gradient_for_space(&self, space_idx: usize) -> Option<(Color, Color)> {
        if self.preset == ThemePreset::SpatialAurora {
            return Some(if self.is_dark {
                match space_idx % 3 {
                    0 => (oklch(0.21, 0.065, 286.0), oklch(0.24, 0.072, 336.0)),
                    1 => (oklch(0.20, 0.055, 232.0), oklch(0.23, 0.062, 188.0)),
                    _ => (oklch(0.22, 0.062, 315.0), oklch(0.25, 0.070, 28.0)),
                }
            } else {
                match space_idx % 3 {
                    0 => (oklch(0.92, 0.028, 282.0), oklch(0.93, 0.032, 342.0)),
                    1 => (oklch(0.92, 0.025, 226.0), oklch(0.94, 0.028, 178.0)),
                    _ => (oklch(0.93, 0.026, 325.0), oklch(0.94, 0.032, 52.0)),
                }
            });
        }
        self.shell_gradient
    }

    pub fn modal_shadows(&self) -> [Shadow; 3] {
        let (ambient_a, key_a) = if self.is_dark {
            (0.50, 0.34)
        } else {
            (0.16, 0.10)
        };
        let shadow_hue = if self.preset == ThemePreset::PaperStudio {
            68.0
        } else {
            258.0
        };
        [
            Shadow {
                x: 0.0,
                y: 22.0,
                blur: 56.0,
                spread: -4.0,
                color: oklcha(0.05, 0.012, shadow_hue, ambient_a),
                inset: false,
            },
            Shadow {
                x: 0.0,
                y: 6.0,
                blur: 16.0,
                spread: -2.0,
                color: oklcha(0.05, 0.012, shadow_hue, key_a),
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
            (0.42, 0.28)
        } else {
            (0.13, 0.08)
        };
        let shadow_hue = if self.preset == ThemePreset::PaperStudio {
            68.0
        } else {
            258.0
        };
        [
            Shadow {
                x: 0.0,
                y: 10.0,
                blur: 28.0,
                spread: -2.0,
                color: oklcha(0.05, 0.012, shadow_hue, ambient_a),
                inset: false,
            },
            Shadow {
                x: 0.0,
                y: 2.0,
                blur: 8.0,
                spread: 0.0,
                color: oklcha(0.05, 0.012, shadow_hue, key_a),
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
            color: oklcha(0.05, 0.01, 258.0, if self.is_dark { 0.34 } else { 0.11 }),
            inset: false,
        }
    }

    pub fn slat_shadow(&self, focused: bool) -> Shadow {
        if focused
            && self.focus_style == FocusStyle::NeonGlow
            && let Some(glow) = self.glow_color
        {
            return Shadow {
                x: 0.0,
                y: 0.0,
                blur: 24.0,
                spread: 0.0,
                color: glow,
                inset: false,
            };
        }
        let shadow_hue = if self.preset == ThemePreset::PaperStudio {
            68.0
        } else {
            258.0
        };
        let alpha = match (self.is_dark, focused) {
            (true, true) => 0.40,
            (true, false) => 0.18,
            (false, true) => 0.12,
            (false, false) => 0.05,
        };
        if focused {
            Shadow {
                x: 0.0,
                y: 6.0,
                blur: 20.0,
                spread: -1.0,
                color: oklcha(0.05, 0.012, shadow_hue, alpha),
                inset: false,
            }
        } else {
            Shadow {
                x: 0.0,
                y: 1.0,
                blur: 5.0,
                spread: 0.0,
                color: oklcha(0.05, 0.012, shadow_hue, alpha),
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
        Self::classic(false, accent_choice, font_size, radius)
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
        Self::classic(true, accent_choice, font_size, radius)
    }

    pub fn for_mode(mode: ThemeMode, system_dark: bool) -> Self {
        Self::for_appearance(
            ThemePreset::default(),
            mode,
            AccentColor::default(),
            UiFontSize::default(),
            CornerRadius::default(),
            system_dark,
        )
    }

    pub fn for_appearance(
        preset: ThemePreset,
        mode: ThemeMode,
        accent: AccentColor,
        font_size: UiFontSize,
        corner_radius: CornerRadius,
        system_dark: bool,
    ) -> Self {
        let key = ThemeCacheKey {
            preset,
            mode,
            accent,
            font_size,
            corner_radius,
            system_dark,
        };
        if let Some(cached) =
            THEME_PALETTE_CACHE.with(|c| c.get().and_then(|(k, v)| (k == key).then_some(v)))
        {
            return cached;
        }
        let dark = preset.resolve_dark(mode, system_dark);
        let palette = match preset {
            ThemePreset::Classic => Self::classic(dark, accent, font_size, corner_radius),
            ThemePreset::NeoTokyo => Self::neo_tokyo(dark, accent, font_size, corner_radius),
            ThemePreset::MacOsGlass => Self::macos_glass(dark, accent, font_size, corner_radius),
            ThemePreset::PaperStudio => Self::paper_studio(dark, accent, font_size, corner_radius),
            ThemePreset::SpatialAurora => {
                Self::spatial_aurora(dark, accent, font_size, corner_radius)
            }
        };
        THEME_PALETTE_CACHE.with(|c| c.set(Some((key, palette))));
        palette
    }

    fn classic(
        dark: bool,
        accent_choice: AccentColor,
        font_size: UiFontSize,
        radius: CornerRadius,
    ) -> Self {
        let (l, c, h) = preset_accent_oklch(ThemePreset::Classic, accent_choice, dark);
        let accent = oklch(l, c, h);
        if dark {
            Self {
                preset: ThemePreset::Classic,
                is_dark: true,
                font_scale: font_size.scale(),
                slat_radius: radius.pts(),
                focus_style: FocusStyle::Hairline,
                bottom_dock: BottomDockStyle::None,
                friendly_labels: false,
                backdrop_saturate: 1.1,
                shell_material: None,
                sidebar_material: None,
                shell_gradient: None,
                glow_color: None,
                focus_stripe_color: None,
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
                mode_normal_bg: Color::TRANSPARENT,
                mode_normal_fg: oklch(0.56, 0.008, 255.0),
                success: oklch(0.70, 0.14, 150.0),
                warning: oklch(0.78, 0.14, 75.0),
                warning_soft: oklcha(0.72, 0.14, 75.0, 0.20),
                danger: oklch(0.70, 0.17, 25.0),
                danger_soft: oklcha(0.65, 0.16, 25.0, 0.18),
                hint_bg: oklch(0.85, 0.17, 88.0),
                hint_fg: oklch(0.15, 0.02, 85.0),
                hint_border: oklch(0.15, 0.02, 85.0),
                hint_matched: oklch(0.52, 0.08, 88.0),
                hint_glow: None,
            }
        } else {
            Self {
                preset: ThemePreset::Classic,
                is_dark: false,
                font_scale: font_size.scale(),
                slat_radius: radius.pts(),
                focus_style: FocusStyle::Hairline,
                bottom_dock: BottomDockStyle::None,
                friendly_labels: false,
                backdrop_saturate: 1.1,
                shell_material: None,
                sidebar_material: None,
                shell_gradient: None,
                glow_color: None,
                focus_stripe_color: None,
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
                mode_normal_bg: Color::TRANSPARENT,
                mode_normal_fg: oklch(0.57, 0.009, 255.0),
                success: oklch(0.52, 0.14, 150.0),
                warning: oklch(0.58, 0.15, 72.0),
                warning_soft: oklcha(0.76, 0.14, 76.0, 0.22),
                danger: oklch(0.54, 0.19, 25.0),
                danger_soft: oklcha(0.54, 0.18, 25.0, 0.14),
                hint_bg: oklch(0.84, 0.17, 88.0),
                hint_fg: oklch(0.18, 0.02, 85.0),
                hint_border: oklch(0.18, 0.02, 85.0),
                hint_matched: oklch(0.55, 0.10, 88.0),
                hint_glow: None,
            }
        }
    }

    fn neo_tokyo(
        dark: bool,
        accent_choice: AccentColor,
        font_size: UiFontSize,
        radius: CornerRadius,
    ) -> Self {
        let (l, c, h) = preset_accent_oklch(ThemePreset::NeoTokyo, accent_choice, dark);
        let accent = oklch(l, c, h);
        if dark {
            Self {
                preset: ThemePreset::NeoTokyo,
                is_dark: true,
                font_scale: font_size.scale(),
                slat_radius: radius.pts().max(10.0),
                focus_style: FocusStyle::NeonGlow,
                bottom_dock: BottomDockStyle::None,
                friendly_labels: false,
                backdrop_saturate: 1.45,
                shell_material: None,
                sidebar_material: None,
                shell_gradient: Some((oklch(0.115, 0.022, 262.0), oklch(0.135, 0.028, 286.0))),
                glow_color: Some(oklcha(l, c, h, 0.34)),
                focus_stripe_color: None,
                bg: oklch(0.115, 0.022, 262.0),
                rail_bg: oklch(0.145, 0.024, 260.0),
                surface: oklch(0.175, 0.022, 258.0),
                surface_glass: oklcha(0.155, 0.026, 262.0, 0.90),
                card_bg: oklcha(0.150, 0.022, 260.0, 0.78),
                surface_hover: oklcha(l, c * 0.7, h, 0.10),
                surface_active: oklcha(l, c * 0.85, h, 0.18),
                surface_press: oklcha(l, c * 0.85, h, 0.24),
                well: oklch(0.105, 0.020, 262.0),
                border: oklcha(0.84, 0.06, 212.0, 0.18),
                border_subtle: oklcha(0.84, 0.04, 224.0, 0.11),
                border_elevated: oklcha(l, c, h, 0.36),
                border_focus: oklcha(l, c, h, 0.88),
                highlight: oklcha(0.92, 0.06, 206.0, 0.14),
                scrim: oklcha(0.04, 0.02, 268.0, 0.56),
                fg: oklch(0.945, 0.012, 226.0),
                fg_muted: oklch(0.73, 0.024, 238.0),
                fg_subtle: oklch(0.55, 0.024, 244.0),
                accent,
                accent_fg: oklch(0.12, 0.02, 256.0),
                accent_soft: oklcha(l, c, h, 0.18),
                pill_bg: oklcha(l, c, h, 0.16),
                pill_fg: oklch(0.86, 0.13, h),
                // Signature restrained Neo-Tokyo neon vermilion/magenta NORMAL pill.
                mode_normal_bg: oklcha(0.66, 0.21, 355.0, 0.20),
                mode_normal_fg: oklch(0.78, 0.17, 355.0),
                success: oklch(0.78, 0.15, 165.0),
                warning: oklch(0.81, 0.16, 78.0),
                warning_soft: oklcha(0.81, 0.16, 78.0, 0.22),
                danger: oklch(0.68, 0.21, 355.0),
                danger_soft: oklcha(0.68, 0.21, 355.0, 0.20),
                hint_bg: oklch(0.81, 0.16, 78.0),
                hint_fg: oklch(0.13, 0.02, 260.0),
                hint_border: oklch(0.93, 0.10, 86.0),
                hint_matched: oklch(0.48, 0.10, 62.0),
                hint_glow: Some(oklcha(0.81, 0.16, 78.0, 0.55)),
            }
        } else {
            // Crisp daylight Shibuya cyber-slate variant when user forces Light mode.
            Self {
                preset: ThemePreset::NeoTokyo,
                is_dark: false,
                font_scale: font_size.scale(),
                slat_radius: radius.pts().max(10.0),
                focus_style: FocusStyle::NeonGlow,
                bottom_dock: BottomDockStyle::None,
                friendly_labels: false,
                backdrop_saturate: 1.35,
                shell_material: None,
                sidebar_material: None,
                shell_gradient: Some((oklch(0.95, 0.014, 224.0), oklch(0.94, 0.018, 274.0))),
                glow_color: Some(oklcha(l, c, h, 0.26)),
                focus_stripe_color: None,
                bg: oklch(0.945, 0.014, 230.0),
                rail_bg: oklch(0.965, 0.012, 226.0),
                surface: oklch(0.992, 0.006, 224.0),
                surface_glass: oklcha(0.985, 0.010, 228.0, 0.90),
                card_bg: oklcha(0.955, 0.012, 232.0, 0.78),
                surface_hover: oklcha(l, c * 0.7, h, 0.08),
                surface_active: oklcha(l, c * 0.85, h, 0.16),
                surface_press: oklcha(l, c * 0.85, h, 0.22),
                well: oklch(0.915, 0.014, 234.0),
                border: oklcha(0.28, 0.04, 240.0, 0.16),
                border_subtle: oklcha(0.28, 0.03, 240.0, 0.10),
                border_elevated: oklcha(l, c, h, 0.34),
                border_focus: oklcha(l, c, h, 0.85),
                highlight: oklcha(1.0, 0.0, 0.0, 0.78),
                scrim: oklcha(0.10, 0.02, 260.0, 0.26),
                fg: oklch(0.18, 0.022, 250.0),
                fg_muted: oklch(0.42, 0.024, 244.0),
                fg_subtle: oklch(0.56, 0.022, 240.0),
                accent,
                accent_fg: oklch(0.99, 0.004, 220.0),
                accent_soft: oklcha(l, c, h, 0.15),
                pill_bg: oklcha(l, c, h, 0.13),
                pill_fg: oklch((l - 0.12).max(0.26), c, h),
                mode_normal_bg: oklcha(0.56, 0.20, 355.0, 0.14),
                mode_normal_fg: oklch(0.50, 0.20, 355.0),
                success: oklch(0.52, 0.14, 165.0),
                warning: oklch(0.58, 0.16, 74.0),
                warning_soft: oklcha(0.76, 0.16, 76.0, 0.24),
                danger: oklch(0.54, 0.20, 355.0),
                danger_soft: oklcha(0.54, 0.20, 355.0, 0.15),
                hint_bg: oklch(0.82, 0.16, 78.0),
                hint_fg: oklch(0.15, 0.02, 255.0),
                hint_border: oklch(0.46, 0.12, 62.0),
                hint_matched: oklch(0.54, 0.10, 62.0),
                hint_glow: Some(oklcha(0.81, 0.16, 78.0, 0.35)),
            }
        }
    }

    fn macos_glass(
        dark: bool,
        accent_choice: AccentColor,
        font_size: UiFontSize,
        radius: CornerRadius,
    ) -> Self {
        let (l, c, h) = preset_accent_oklch(ThemePreset::MacOsGlass, accent_choice, dark);
        let accent = oklch(l, c, h);
        if dark {
            Self {
                preset: ThemePreset::MacOsGlass,
                is_dark: true,
                font_scale: font_size.scale(),
                slat_radius: radius.pts().max(12.0),
                focus_style: FocusStyle::AppleRing,
                bottom_dock: BottomDockStyle::StripDots,
                friendly_labels: true,
                backdrop_saturate: 1.65,
                shell_material: Some(SystemMaterial::Glass),
                sidebar_material: Some(SystemMaterial::Sidebar),
                shell_gradient: None,
                glow_color: None,
                focus_stripe_color: None,
                bg: oklcha(0.16, 0.012, 255.0, 0.78),
                rail_bg: oklcha(0.19, 0.012, 255.0, 0.72),
                surface: oklch(0.215, 0.010, 256.0),
                surface_glass: oklcha(0.20, 0.012, 256.0, 0.76),
                card_bg: oklcha(0.23, 0.010, 256.0, 0.62),
                surface_hover: oklcha(0.98, 0.004, 255.0, 0.09),
                surface_active: oklcha(l, c * 0.65, h, 0.22),
                surface_press: oklcha(0.98, 0.004, 255.0, 0.15),
                well: oklcha(0.12, 0.010, 256.0, 0.64),
                border: oklcha(0.98, 0.004, 255.0, 0.16),
                border_subtle: oklcha(0.98, 0.004, 255.0, 0.11),
                border_elevated: oklcha(0.99, 0.004, 255.0, 0.22),
                border_focus: oklcha(l, c, h, 0.78),
                highlight: oklcha(1.0, 0.0, 0.0, 0.14),
                scrim: oklcha(0.05, 0.01, 258.0, 0.40),
                fg: oklch(0.96, 0.004, 250.0),
                fg_muted: oklch(0.76, 0.008, 255.0),
                fg_subtle: oklch(0.60, 0.008, 255.0),
                accent,
                accent_fg: oklch(0.99, 0.003, 250.0),
                accent_soft: oklcha(l, c, h, 0.20),
                pill_bg: oklcha(l, c, h, 0.18),
                pill_fg: oklch((l + 0.12).min(0.90), c * 0.85, h),
                mode_normal_bg: oklcha(l, c, h, 0.16),
                mode_normal_fg: oklch((l + 0.10).min(0.88), c * 0.85, h),
                success: oklch(0.72, 0.15, 148.0),
                warning: oklch(0.79, 0.15, 74.0),
                warning_soft: oklcha(0.75, 0.15, 74.0, 0.22),
                danger: oklch(0.68, 0.19, 25.0),
                danger_soft: oklcha(0.65, 0.18, 25.0, 0.20),
                hint_bg: accent,
                hint_fg: oklch(0.99, 0.003, 250.0),
                hint_border: oklcha(1.0, 0.0, 0.0, 0.72),
                hint_matched: oklcha(0.98, 0.01, 250.0, 0.55),
                hint_glow: None,
            }
        } else {
            Self {
                preset: ThemePreset::MacOsGlass,
                is_dark: false,
                font_scale: font_size.scale(),
                slat_radius: radius.pts().max(12.0),
                focus_style: FocusStyle::AppleRing,
                bottom_dock: BottomDockStyle::StripDots,
                friendly_labels: true,
                backdrop_saturate: 1.75,
                shell_material: Some(SystemMaterial::Glass),
                sidebar_material: Some(SystemMaterial::Sidebar),
                shell_gradient: None,
                glow_color: None,
                focus_stripe_color: None,
                bg: oklcha(0.955, 0.010, 248.0, 0.72),
                rail_bg: oklcha(0.985, 0.005, 248.0, 0.76),
                surface: oklch(0.996, 0.002, 248.0),
                surface_glass: oklcha(0.992, 0.004, 248.0, 0.82),
                card_bg: oklcha(0.978, 0.006, 250.0, 0.74),
                surface_hover: oklcha(0.18, 0.010, 255.0, 0.06),
                surface_active: oklcha(l, c * 0.55, h, 0.14),
                surface_press: oklcha(0.18, 0.010, 255.0, 0.11),
                well: oklcha(0.22, 0.010, 255.0, 0.065),
                border: oklcha(0.18, 0.010, 255.0, 0.12),
                border_subtle: oklcha(0.18, 0.010, 255.0, 0.08),
                border_elevated: oklcha(1.0, 0.0, 0.0, 0.82),
                border_focus: oklcha(l, c, h, 0.72),
                highlight: oklcha(1.0, 0.0, 0.0, 0.85),
                scrim: oklcha(0.12, 0.015, 258.0, 0.18),
                fg: oklch(0.18, 0.010, 255.0),
                fg_muted: oklch(0.43, 0.012, 254.0),
                fg_subtle: oklch(0.56, 0.010, 252.0),
                accent,
                accent_fg: oklch(0.99, 0.003, 250.0),
                accent_soft: oklcha(l, c, h, 0.13),
                pill_bg: oklcha(l, c, h, 0.11),
                pill_fg: oklch((l - 0.08).max(0.28), c, h),
                mode_normal_bg: oklcha(l, c, h, 0.11),
                mode_normal_fg: accent,
                success: oklch(0.54, 0.15, 148.0),
                warning: oklch(0.60, 0.16, 70.0),
                warning_soft: oklcha(0.78, 0.15, 74.0, 0.22),
                danger: oklch(0.55, 0.20, 25.0),
                danger_soft: oklcha(0.55, 0.19, 25.0, 0.14),
                hint_bg: accent,
                hint_fg: oklch(0.99, 0.003, 250.0),
                hint_border: oklcha(1.0, 0.0, 0.0, 0.88),
                hint_matched: oklcha(0.98, 0.01, 250.0, 0.55),
                hint_glow: None,
            }
        }
    }

    fn paper_studio(
        dark: bool,
        accent_choice: AccentColor,
        font_size: UiFontSize,
        radius: CornerRadius,
    ) -> Self {
        let (l, c, h) = preset_accent_oklch(ThemePreset::PaperStudio, accent_choice, dark);
        let accent = oklch(l, c, h);
        if dark {
            // Warm espresso-charcoal studio variant when user forces Dark mode.
            Self {
                preset: ThemePreset::PaperStudio,
                is_dark: true,
                font_scale: font_size.scale(),
                slat_radius: radius.pts().max(11.0),
                focus_style: FocusStyle::TopStripe,
                bottom_dock: BottomDockStyle::CommandPill,
                friendly_labels: true,
                backdrop_saturate: 1.15,
                shell_material: None,
                sidebar_material: None,
                shell_gradient: None,
                glow_color: None,
                focus_stripe_color: Some(accent),
                bg: oklch(0.175, 0.012, 68.0),
                rail_bg: oklch(0.200, 0.014, 70.0),
                surface: oklch(0.235, 0.013, 72.0),
                surface_glass: oklcha(0.220, 0.014, 70.0, 0.94),
                card_bg: oklcha(0.205, 0.013, 70.0, 0.82),
                surface_hover: oklcha(0.94, 0.015, 78.0, 0.07),
                surface_active: oklcha(l, c * 0.55, h, 0.22),
                surface_press: oklcha(0.94, 0.015, 78.0, 0.12),
                well: oklch(0.155, 0.011, 68.0),
                border: oklcha(0.88, 0.020, 76.0, 0.15),
                border_subtle: oklcha(0.88, 0.018, 76.0, 0.10),
                border_elevated: oklcha(0.90, 0.020, 76.0, 0.20),
                border_focus: oklcha(l, c * 0.8, h, 0.65),
                highlight: oklcha(0.96, 0.014, 80.0, 0.09),
                scrim: oklcha(0.08, 0.012, 64.0, 0.48),
                fg: oklch(0.935, 0.014, 80.0),
                fg_muted: oklch(0.74, 0.018, 76.0),
                fg_subtle: oklch(0.58, 0.016, 72.0),
                accent,
                accent_fg: oklch(0.985, 0.008, 82.0),
                accent_soft: oklcha(l, c, h, 0.20),
                pill_bg: oklcha(0.56, 0.10, 158.0, 0.22),
                pill_fg: oklch(0.76, 0.10, 158.0),
                mode_normal_bg: oklcha(0.92, 0.015, 78.0, 0.08),
                mode_normal_fg: oklch(0.74, 0.018, 76.0),
                success: oklch(0.68, 0.11, 158.0),
                warning: oklch(0.76, 0.14, 78.0),
                warning_soft: oklcha(0.74, 0.14, 78.0, 0.22),
                danger: oklch(0.66, 0.17, 30.0),
                danger_soft: oklcha(0.64, 0.16, 30.0, 0.20),
                hint_bg: accent,
                hint_fg: oklch(0.985, 0.008, 82.0),
                hint_border: oklch((l - 0.14).max(0.25), c, h),
                hint_matched: oklcha(0.98, 0.01, 82.0, 0.55),
                hint_glow: None,
            }
        } else {
            // Signature warm oat-linen & Braun terracotta light palette.
            Self {
                preset: ThemePreset::PaperStudio,
                is_dark: false,
                font_scale: font_size.scale(),
                slat_radius: radius.pts().max(11.0),
                focus_style: FocusStyle::TopStripe,
                bottom_dock: BottomDockStyle::CommandPill,
                friendly_labels: true,
                backdrop_saturate: 1.15,
                shell_material: None,
                sidebar_material: None,
                shell_gradient: None,
                glow_color: None,
                focus_stripe_color: Some(accent),
                bg: oklch(0.942, 0.015, 80.0),
                rail_bg: oklch(0.922, 0.017, 79.0),
                surface: oklch(0.986, 0.008, 82.0),
                surface_glass: oklcha(0.986, 0.009, 82.0, 0.95),
                card_bg: oklcha(0.958, 0.013, 80.0, 0.85),
                surface_hover: oklcha(0.30, 0.016, 72.0, 0.06),
                surface_active: oklcha(l, c * 0.45, h, 0.14),
                surface_press: oklcha(0.30, 0.016, 72.0, 0.11),
                well: oklch(0.896, 0.018, 78.0),
                border: oklch(0.845, 0.020, 76.0),
                border_subtle: oklch(0.875, 0.017, 78.0),
                border_elevated: oklch(0.825, 0.020, 75.0),
                border_focus: oklcha(l, c * 0.72, h, 0.58),
                highlight: oklcha(1.0, 0.004, 84.0, 0.78),
                scrim: oklcha(0.22, 0.016, 68.0, 0.24),
                fg: oklch(0.24, 0.014, 70.0),
                fg_muted: oklch(0.47, 0.016, 72.0),
                fg_subtle: oklch(0.58, 0.015, 74.0),
                accent,
                accent_fg: oklch(0.986, 0.008, 82.0),
                accent_soft: oklcha(l, c, h, 0.14),
                pill_bg: oklcha(0.56, 0.10, 158.0, 0.16),
                pill_fg: oklch(0.44, 0.09, 158.0),
                mode_normal_bg: oklch(0.986, 0.008, 82.0),
                mode_normal_fg: oklch(0.47, 0.016, 72.0),
                success: oklch(0.54, 0.10, 158.0),
                warning: oklch(0.64, 0.14, 78.0),
                warning_soft: oklcha(0.76, 0.14, 78.0, 0.22),
                danger: oklch(0.54, 0.18, 28.0),
                danger_soft: oklcha(0.54, 0.18, 28.0, 0.14),
                hint_bg: accent,
                hint_fg: oklch(0.986, 0.008, 82.0),
                hint_border: oklch((l - 0.12).max(0.24), c, h),
                hint_matched: oklcha(0.98, 0.01, 82.0, 0.55),
                hint_glow: None,
            }
        }
    }

    fn spatial_aurora(
        dark: bool,
        accent_choice: AccentColor,
        font_size: UiFontSize,
        radius: CornerRadius,
    ) -> Self {
        let (l, c, h) = preset_accent_oklch(ThemePreset::SpatialAurora, accent_choice, dark);
        let accent = oklch(l, c, h);
        if dark {
            Self {
                preset: ThemePreset::SpatialAurora,
                is_dark: true,
                font_scale: font_size.scale(),
                slat_radius: radius.pts().max(13.0),
                focus_style: FocusStyle::AuroraRim,
                bottom_dock: BottomDockStyle::None,
                friendly_labels: true,
                backdrop_saturate: 1.7,
                shell_material: None,
                sidebar_material: Some(SystemMaterial::Sidebar),
                shell_gradient: Some((oklch(0.21, 0.065, 286.0), oklch(0.24, 0.072, 336.0))),
                glow_color: Some(oklcha(0.78, 0.15, 326.0, 0.28)),
                focus_stripe_color: None,
                bg: oklch(0.20, 0.060, 294.0),
                rail_bg: oklcha(0.17, 0.055, 292.0, 0.72),
                surface: oklch(0.21, 0.032, 286.0),
                surface_glass: oklcha(0.22, 0.055, 296.0, 0.80),
                card_bg: oklcha(0.26, 0.048, 296.0, 0.58),
                surface_hover: oklcha(0.98, 0.010, 300.0, 0.10),
                surface_active: oklcha(0.98, 0.015, 310.0, 0.18),
                surface_press: oklcha(0.98, 0.015, 310.0, 0.24),
                well: oklcha(0.11, 0.040, 292.0, 0.52),
                border: oklcha(0.98, 0.012, 310.0, 0.20),
                border_subtle: oklcha(0.98, 0.012, 310.0, 0.13),
                border_elevated: oklcha(0.98, 0.016, 316.0, 0.28),
                border_focus: oklcha(0.97, 0.025, 320.0, 0.62),
                highlight: oklcha(1.0, 0.010, 320.0, 0.18),
                scrim: oklcha(0.08, 0.035, 292.0, 0.48),
                fg: oklch(0.965, 0.008, 300.0),
                fg_muted: oklch(0.80, 0.020, 304.0),
                fg_subtle: oklch(0.64, 0.024, 304.0),
                accent,
                accent_fg: oklch(0.16, 0.04, 294.0),
                accent_soft: oklcha(l, c, h, 0.24),
                pill_bg: oklcha(0.98, 0.015, 310.0, 0.15),
                pill_fg: oklch(0.94, 0.020, 312.0),
                mode_normal_bg: oklcha(0.98, 0.012, 310.0, 0.12),
                mode_normal_fg: oklch(0.90, 0.020, 310.0),
                success: oklch(0.78, 0.14, 162.0),
                warning: oklch(0.81, 0.14, 72.0),
                warning_soft: oklcha(0.80, 0.14, 72.0, 0.24),
                danger: oklch(0.72, 0.18, 12.0),
                danger_soft: oklcha(0.70, 0.17, 12.0, 0.22),
                hint_bg: oklch(0.96, 0.014, 310.0),
                hint_fg: oklch(0.22, 0.06, 292.0),
                hint_border: oklch(0.80, 0.14, 326.0),
                hint_matched: oklch(0.56, 0.10, 300.0),
                hint_glow: Some(oklcha(0.80, 0.16, 326.0, 0.40)),
            }
        } else {
            Self {
                preset: ThemePreset::SpatialAurora,
                is_dark: false,
                font_scale: font_size.scale(),
                slat_radius: radius.pts().max(13.0),
                focus_style: FocusStyle::AuroraRim,
                bottom_dock: BottomDockStyle::None,
                friendly_labels: true,
                backdrop_saturate: 1.65,
                shell_material: None,
                sidebar_material: Some(SystemMaterial::Sidebar),
                shell_gradient: Some((oklch(0.92, 0.028, 282.0), oklch(0.93, 0.032, 342.0))),
                glow_color: Some(oklcha(l, c, h, 0.22)),
                focus_stripe_color: None,
                bg: oklch(0.925, 0.026, 298.0),
                rail_bg: oklcha(0.965, 0.020, 300.0, 0.72),
                surface: oklch(0.992, 0.006, 296.0),
                surface_glass: oklcha(0.985, 0.014, 300.0, 0.84),
                card_bg: oklcha(0.965, 0.018, 300.0, 0.72),
                surface_hover: oklcha(0.24, 0.05, 292.0, 0.07),
                surface_active: oklcha(l, c * 0.60, h, 0.16),
                surface_press: oklcha(0.24, 0.05, 292.0, 0.12),
                well: oklcha(0.24, 0.045, 294.0, 0.075),
                border: oklcha(0.28, 0.050, 294.0, 0.14),
                border_subtle: oklcha(0.28, 0.045, 294.0, 0.09),
                border_elevated: oklcha(1.0, 0.008, 310.0, 0.84),
                border_focus: oklcha(l, c, h, 0.74),
                highlight: oklcha(1.0, 0.008, 310.0, 0.84),
                scrim: oklcha(0.16, 0.040, 292.0, 0.22),
                fg: oklch(0.20, 0.032, 290.0),
                fg_muted: oklch(0.44, 0.035, 294.0),
                fg_subtle: oklch(0.56, 0.030, 296.0),
                accent,
                accent_fg: oklch(0.99, 0.005, 296.0),
                accent_soft: oklcha(l, c, h, 0.15),
                pill_bg: oklcha(l, c, h, 0.12),
                pill_fg: oklch((l - 0.10).max(0.26), c, h),
                mode_normal_bg: oklcha(l, c, h, 0.12),
                mode_normal_fg: accent,
                success: oklch(0.52, 0.14, 162.0),
                warning: oklch(0.60, 0.15, 72.0),
                warning_soft: oklcha(0.76, 0.15, 74.0, 0.22),
                danger: oklch(0.54, 0.19, 12.0),
                danger_soft: oklcha(0.54, 0.18, 12.0, 0.14),
                hint_bg: accent,
                hint_fg: oklch(0.99, 0.005, 296.0),
                hint_border: oklcha(1.0, 0.0, 0.0, 0.86),
                hint_matched: oklcha(0.98, 0.01, 296.0, 0.55),
                hint_glow: None,
            }
        }
    }
}

pub fn color_scheme_of(mode: ThemeMode, preset: ThemePreset) -> ColorScheme {
    match mode {
        ThemeMode::Light => ColorScheme::Light,
        ThemeMode::Dark => ColorScheme::Dark,
        ThemeMode::System => match preset {
            ThemePreset::NeoTokyo | ThemePreset::SpatialAurora => ColorScheme::Dark,
            ThemePreset::PaperStudio => ColorScheme::Light,
            ThemePreset::Classic | ThemePreset::MacOsGlass => ColorScheme::System,
        },
    }
}
