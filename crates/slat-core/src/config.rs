use crate::keymap::{Action, KeyStroke, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// UI theme selection supporting OS appearance or explicit mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Curated visual theme preset for Slat's native Rune chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    #[default]
    Classic,
    NeoTokyo,
    MacOsGlass,
    PaperStudio,
    SpatialAurora,
}

impl ThemePreset {
    pub const ALL: [Self; 5] = [
        Self::Classic,
        Self::NeoTokyo,
        Self::MacOsGlass,
        Self::PaperStudio,
        Self::SpatialAurora,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::NeoTokyo => "Neo-Tokyo",
            Self::MacOsGlass => "macOS Glass",
            Self::PaperStudio => "Paper Studio",
            Self::SpatialAurora => "Spatial Aurora",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Classic => "Minimal HUD",
            Self::NeoTokyo => "Cyber-noir",
            Self::MacOsGlass => "Liquid glass",
            Self::PaperStudio => "Warm tactile",
            Self::SpatialAurora => "Left rail",
        }
    }

    pub fn parse_cli(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "classic" | "vim" | "default" => Some(Self::Classic),
            "neo-tokyo" | "neo_tokyo" | "neotokyo" | "cyber" | "cyberpunk" => Some(Self::NeoTokyo),
            "macos" | "mac" | "macos-glass" | "macos_glass" | "liquid" | "glass" => {
                Some(Self::MacOsGlass)
            }
            "studio" | "paper" | "paper-studio" | "paper_studio" | "warm" | "braun" => {
                Some(Self::PaperStudio)
            }
            "aurora" | "spatial" | "spatial-aurora" | "spatial_aurora" | "arc" => {
                Some(Self::SpatialAurora)
            }
            _ => None,
        }
    }

    /// Resolves dark vs. light polarity under `ThemeMode`: explicit `Light`/`Dark` always wins,
    /// while `System` uses signature polarity for opinionated presets and OS polarity otherwise.
    pub fn resolve_dark(self, mode: ThemeMode, system_dark: bool) -> bool {
        match mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => match self {
                Self::NeoTokyo | Self::SpatialAurora => true,
                Self::PaperStudio => false,
                Self::Classic | Self::MacOsGlass => system_dark,
            },
        }
    }

    pub fn default_ui_font(self) -> UiFont {
        match self {
            Self::Classic => UiFont::OpenMono,
            Self::NeoTokyo | Self::MacOsGlass | Self::PaperStudio | Self::SpatialAurora => {
                UiFont::Geist
            }
        }
    }

    pub fn default_rail_position(self) -> RailPosition {
        match self {
            Self::SpatialAurora => RailPosition::Left,
            Self::Classic | Self::NeoTokyo | Self::MacOsGlass | Self::PaperStudio => {
                RailPosition::Top
            }
        }
    }

    pub fn default_corner_radius(self) -> CornerRadius {
        match self {
            Self::Classic => CornerRadius::Rounded,
            Self::NeoTokyo | Self::MacOsGlass | Self::PaperStudio | Self::SpatialAurora => {
                CornerRadius::Soft
            }
        }
    }

    pub fn default_window_padding(self) -> WindowPadding {
        match self {
            Self::Classic => WindowPadding::None,
            Self::NeoTokyo | Self::MacOsGlass | Self::PaperStudio | Self::SpatialAurora => {
                WindowPadding::Cozy
            }
        }
    }

    pub fn default_slat_gap(self) -> SlatGap {
        match self {
            Self::Classic => SlatGap::Default,
            Self::NeoTokyo | Self::MacOsGlass | Self::PaperStudio | Self::SpatialAurora => {
                SlatGap::Wide
            }
        }
    }

    pub fn default_accent(self) -> AccentColor {
        match self {
            Self::Classic | Self::MacOsGlass => AccentColor::Blue,
            Self::NeoTokyo => AccentColor::Blue,
            Self::PaperStudio => AccentColor::Amber,
            Self::SpatialAurora => AccentColor::Indigo,
        }
    }
}

/// Placement of Slat's primary Space & status navigation rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RailPosition {
    #[default]
    Top,
    Left,
}

impl RailPosition {
    pub const ALL: [Self; 2] = [Self::Top, Self::Left];

    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "Top Bar",
            Self::Left => "Left Sidebar",
        }
    }

    pub fn parse_cli(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top" | "bar" | "horizontal" => Some(Self::Top),
            "left" | "sidebar" | "side" | "vertical" => Some(Self::Left),
            _ => None,
        }
    }
}

/// UI font preset bundled into Slat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiFont {
    #[default]
    OpenMono,
    Katagami,
    Geist,
    GeistMono,
    PaperMono,
}

impl UiFont {
    pub const ALL: [Self; 5] = [
        Self::OpenMono,
        Self::Katagami,
        Self::Geist,
        Self::GeistMono,
        Self::PaperMono,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenMono => "OpenMono",
            Self::Katagami => "Katagami",
            Self::Geist => "Geist",
            Self::GeistMono => "Geist Mono",
            Self::PaperMono => "Paper Mono",
        }
    }

    pub fn families(self) -> (&'static str, &'static str) {
        match self {
            Self::OpenMono => ("OpenMono", "OpenMono"),
            Self::Katagami => ("Katagami Sans", "Katagami Mono"),
            Self::Geist => ("Geist", "Geist Mono"),
            Self::GeistMono => ("Geist Mono", "Geist Mono"),
            Self::PaperMono => ("Paper Mono", "Paper Mono"),
        }
    }
}

/// Global UI text size preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiFontSize {
    Small,
    #[default]
    Regular,
    Large,
}

impl UiFontSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Regular, Self::Large];

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Regular => "Regular",
            Self::Large => "Large",
        }
    }

    pub fn scale(self) -> f32 {
        match self {
            Self::Small => 0.90,
            Self::Regular => 1.00,
            Self::Large => 1.12,
        }
    }
}

/// OKLCH accent color preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AccentColor {
    #[default]
    Blue,
    Indigo,
    Emerald,
    Amber,
    Rose,
    Graphite,
}

impl AccentColor {
    pub const ALL: [Self; 6] = [
        Self::Blue,
        Self::Indigo,
        Self::Emerald,
        Self::Amber,
        Self::Rose,
        Self::Graphite,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Indigo => "Indigo",
            Self::Emerald => "Emerald",
            Self::Amber => "Amber",
            Self::Rose => "Rose",
            Self::Graphite => "Graphite",
        }
    }
}

/// Outer padding around Slats inside the main window canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WindowPadding {
    #[default]
    None,
    Subtle,
    Cozy,
}

impl WindowPadding {
    pub const ALL: [Self; 3] = [Self::None, Self::Subtle, Self::Cozy];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Subtle => "Subtle",
            Self::Cozy => "Cozy",
        }
    }

    pub fn pts(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Subtle => 6.0,
            Self::Cozy => 12.0,
        }
    }
}

/// Spacing between Slats in Strip and Tile mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SlatGap {
    Tight,
    #[default]
    Default,
    Wide,
}

impl SlatGap {
    pub const ALL: [Self; 3] = [Self::Tight, Self::Default, Self::Wide];

    pub fn label(self) -> &'static str {
        match self {
            Self::Tight => "Tight",
            Self::Default => "Default",
            Self::Wide => "Wide",
        }
    }

    pub fn pts(self) -> f32 {
        match self {
            Self::Tight => 4.0,
            Self::Default => 6.0,
            Self::Wide => 12.0,
        }
    }
}

/// Corner radius of Slat frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CornerRadius {
    Sharp,
    #[default]
    Rounded,
    Soft,
}

impl CornerRadius {
    pub const ALL: [Self; 3] = [Self::Sharp, Self::Rounded, Self::Soft];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sharp => "Sharp",
            Self::Rounded => "Rounded",
            Self::Soft => "Soft",
        }
    }

    pub fn pts(self) -> f32 {
        match self {
            Self::Sharp => 0.0,
            Self::Rounded => 6.0,
            Self::Soft => 12.0,
        }
    }
}

/// Grouping category for editable shortcuts in Settings -> Keybindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeybindingCategory {
    Navigation,
    SpacesAndSlats,
    ModesAndPrivacy,
}

impl KeybindingCategory {
    pub const ALL: [Self; 3] = [
        Self::Navigation,
        Self::SpacesAndSlats,
        Self::ModesAndPrivacy,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Navigation => "Navigation & Scrolling",
            Self::SpacesAndSlats => "Spaces & Slats",
            Self::ModesAndPrivacy => "Modes, Privacy & Deadbolt",
        }
    }
}

/// Static specification of a customizable Slat shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeybindingSpec {
    pub id: &'static str,
    pub category: KeybindingCategory,
    pub label: &'static str,
    pub default_key: &'static str,
    pub is_cmd: bool,
}

/// All customizable Dual-Layer keybindings shown in Settings -> Keybindings.
pub const KEYBINDING_SPECS: &[KeybindingSpec] = &[
    // Navigation & Scrolling
    KeybindingSpec {
        id: "open_omnibar",
        category: KeybindingCategory::Navigation,
        label: "Open Omnibar (current Slat)",
        default_key: "o",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "open_omnibar_cmd",
        category: KeybindingCategory::Navigation,
        label: "Open Omnibar (Cmd)",
        default_key: "cmd+l",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "open_omnibar_new_slat",
        category: KeybindingCategory::Navigation,
        label: "Open Omnibar (new Slat)",
        default_key: "O",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "go_back",
        category: KeybindingCategory::Navigation,
        label: "Back",
        default_key: "H",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "go_forward",
        category: KeybindingCategory::Navigation,
        label: "Forward",
        default_key: "L",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "reload",
        category: KeybindingCategory::Navigation,
        label: "Reload page",
        default_key: "cmd+r",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "scroll_down",
        category: KeybindingCategory::Navigation,
        label: "Scroll down",
        default_key: "j",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "scroll_up",
        category: KeybindingCategory::Navigation,
        label: "Scroll up",
        default_key: "k",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "scroll_left",
        category: KeybindingCategory::Navigation,
        label: "Scroll left",
        default_key: "h",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "scroll_right",
        category: KeybindingCategory::Navigation,
        label: "Scroll right",
        default_key: "l",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "scroll_half_down",
        category: KeybindingCategory::Navigation,
        label: "Half-page down",
        default_key: "d",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "scroll_half_up",
        category: KeybindingCategory::Navigation,
        label: "Half-page up",
        default_key: "u",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "scroll_bottom",
        category: KeybindingCategory::Navigation,
        label: "Scroll to bottom",
        default_key: "G",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "open_find",
        category: KeybindingCategory::Navigation,
        label: "Find in page",
        default_key: "cmd+f",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "toggle_downloads",
        category: KeybindingCategory::Navigation,
        label: "Open Downloads manager",
        default_key: "cmd+shift+j",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "toggle_bookmark",
        category: KeybindingCategory::Navigation,
        label: "Bookmark current page",
        default_key: "cmd+d",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "open_bookmarks",
        category: KeybindingCategory::Navigation,
        label: "Open Bookmarks manager",
        default_key: "cmd+shift+b",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "open_history",
        category: KeybindingCategory::Navigation,
        label: "Open History manager",
        default_key: "cmd+y",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "zoom_in",
        category: KeybindingCategory::Navigation,
        label: "Zoom in",
        default_key: "cmd+=",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "zoom_out",
        category: KeybindingCategory::Navigation,
        label: "Zoom out",
        default_key: "cmd+-",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "zoom_reset",
        category: KeybindingCategory::Navigation,
        label: "Reset zoom",
        default_key: "cmd+0",
        is_cmd: true,
    },
    // Spaces & Slats
    KeybindingSpec {
        id: "focus_prev_slat",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Focus previous Slat",
        default_key: "[",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "focus_next_slat",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Focus next Slat",
        default_key: "]",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "move_slat_left",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Move Slat left",
        default_key: "{",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "move_slat_right",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Move Slat right",
        default_key: "}",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "toggle_layout_mode",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Toggle Strip / Tile mode",
        default_key: "t",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "toggle_overview",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Toggle Space Overview",
        default_key: "z",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "toggle_overview_cmd",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Toggle Space Overview (Cmd)",
        default_key: "cmd+shift+o",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "cycle_width_preset",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Cycle Strip width preset",
        default_key: "r",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "new_slat",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Open new Slat",
        default_key: "cmd+t",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "close_slat",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Close focused Slat",
        default_key: "x",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "close_slat_cmd",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Close focused Slat (Cmd)",
        default_key: "cmd+w",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "reopen_closed_slat",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Reopen closed Slat",
        default_key: "X",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "reopen_closed_slat_cmd",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Reopen closed Slat (Cmd)",
        default_key: "cmd+shift+t",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "open_space_switcher",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Space & Slat switcher",
        default_key: "cmd+k",
        is_cmd: true,
    },
    // Modes, Privacy & Deadbolt
    KeybindingSpec {
        id: "enter_hint_mode",
        category: KeybindingCategory::ModesAndPrivacy,
        label: "Hint mode (current Slat)",
        default_key: "f",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "enter_hint_mode_new_slat",
        category: KeybindingCategory::ModesAndPrivacy,
        label: "Hint mode (new Slat)",
        default_key: "F",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "enter_pass_through",
        category: KeybindingCategory::ModesAndPrivacy,
        label: "Enter Pass-through mode",
        default_key: "i",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "open_deadbolt_picker",
        category: KeybindingCategory::ModesAndPrivacy,
        label: "Deadbolt autofill picker",
        default_key: "cmd+shift+p",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "toggle_shield",
        category: KeybindingCategory::ModesAndPrivacy,
        label: "Toggle site shield",
        default_key: "",
        is_cmd: false,
    },
    KeybindingSpec {
        id: "toggle_devtools",
        category: KeybindingCategory::ModesAndPrivacy,
        label: "Toggle DevTools",
        default_key: "cmd+shift+i",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "toggle_settings",
        category: KeybindingCategory::ModesAndPrivacy,
        label: "Open / toggle Settings",
        default_key: "cmd+,",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "toggle_sidebar",
        category: KeybindingCategory::SpacesAndSlats,
        label: "Collapse / expand Left Sidebar",
        default_key: "cmd+shift+s",
        is_cmd: true,
    },
    KeybindingSpec {
        id: "toggle_help",
        category: KeybindingCategory::ModesAndPrivacy,
        label: "Toggle keybinding cheatsheet",
        default_key: "?",
        is_cmd: false,
    },
];

/// Optional bare-key & Cmd-chord binding overrides loaded from `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct KeymapOverrides {
    #[serde(default)]
    pub bare: HashMap<String, String>,
    #[serde(default)]
    pub cmd: HashMap<String, String>,
}

impl KeymapOverrides {
    pub fn action_from_id(name: &str) -> Option<Action> {
        match name {
            "open_omnibar" | "open_omnibar_cmd" => Some(Action::OpenOmnibar),
            "open_omnibar_new_slat" => Some(Action::OpenOmnibarNewSlat),
            "open_space_switcher" => Some(Action::OpenSpaceSwitcher),
            "focus_prev_slat" => Some(Action::FocusSlatDelta(-1)),
            "focus_next_slat" => Some(Action::FocusSlatDelta(1)),
            "move_slat_left" => Some(Action::MoveSlatDelta(-1)),
            "move_slat_right" => Some(Action::MoveSlatDelta(1)),
            "toggle_layout_mode" => Some(Action::ToggleLayoutMode),
            "toggle_overview" | "toggle_overview_cmd" => Some(Action::ToggleOverview),
            "cycle_width_preset" => Some(Action::CycleWidthPreset),
            "new_slat" => Some(Action::NewSlat),
            "close_slat" | "close_slat_cmd" => Some(Action::CloseSlat),
            "reopen_closed_slat" | "reopen_closed_slat_cmd" => Some(Action::ReopenClosedSlat),
            "reload" => Some(Action::Reload),
            "go_back" => Some(Action::GoBack),
            "go_forward" => Some(Action::GoForward),
            "scroll_down" => Some(Action::ScrollBy { dx: 0, dy: 80 }),
            "scroll_up" => Some(Action::ScrollBy { dx: 0, dy: -80 }),
            "scroll_left" => Some(Action::ScrollBy { dx: -80, dy: 0 }),
            "scroll_right" => Some(Action::ScrollBy { dx: 80, dy: 0 }),
            "scroll_half_down" => Some(Action::ScrollBy { dx: 0, dy: 320 }),
            "scroll_half_up" => Some(Action::ScrollBy { dx: 0, dy: -320 }),
            "scroll_bottom" => Some(Action::ScrollBottom),
            "open_find" => Some(Action::OpenFind),
            "toggle_downloads" => Some(Action::ToggleDownloads),
            "toggle_bookmark" => Some(Action::ToggleBookmark),
            "open_bookmarks" => Some(Action::OpenBookmarks),
            "open_history" => Some(Action::OpenHistory),
            "zoom_in" => Some(Action::ZoomIn),
            "zoom_out" => Some(Action::ZoomOut),
            "zoom_reset" => Some(Action::ZoomReset),
            "enter_hint_mode" => Some(Action::EnterHintMode { new_slat: false }),
            "enter_hint_mode_new_slat" => Some(Action::EnterHintMode { new_slat: true }),
            "enter_pass_through" => Some(Action::EnterPassThrough),
            "open_deadbolt_picker" => Some(Action::OpenDeadboltPicker),
            "toggle_shield" => Some(Action::ToggleShield),
            "toggle_devtools" => Some(Action::ToggleDevTools),
            "toggle_help" => Some(Action::ToggleHelp),
            "toggle_settings" => Some(Action::ToggleSettings),
            "toggle_sidebar" => Some(Action::ToggleSidebar),
            _ => None,
        }
    }

    pub fn spec_by_id(action_id: &str) -> Option<&'static KeybindingSpec> {
        KEYBINDING_SPECS.iter().find(|s| s.id == action_id)
    }

    pub fn normalize_cmd_key(key: &str, shift: bool) -> String {
        let lower = key.trim().to_ascii_lowercase();
        if shift {
            format!("cmd+shift+{lower}")
        } else {
            format!("cmd+{lower}")
        }
    }

    pub fn format_chord(raw: &str) -> String {
        if raw.is_empty() {
            return "Unbound".to_string();
        }
        if !raw.starts_with("cmd+") {
            return raw.to_string();
        }
        let mut parts = Vec::new();
        for seg in raw.split('+') {
            match seg {
                "cmd" => parts.push("Cmd".to_string()),
                "shift" => parts.push("Shift".to_string()),
                other if other.len() == 1 => parts.push(other.to_ascii_uppercase()),
                other => parts.push(other.to_string()),
            }
        }
        parts.join("+")
    }

    pub fn lookup_bare(&self, key: &str) -> Option<Action> {
        if self.bare.is_empty() {
            return None;
        }
        let name = self.bare.get(key)?;
        Self::action_from_id(name)
    }

    pub fn lookup_cmd(&self, key: &str, mods: Modifiers) -> Option<Action> {
        if !mods.cmd || self.cmd.is_empty() {
            return None;
        }
        let normalized = Self::normalize_cmd_key(key, mods.shift);
        let name = self.cmd.get(&normalized)?;
        Self::action_from_id(name)
    }

    pub fn has_override_for(&self, action_id: &str) -> bool {
        self.bare.values().any(|v| v == action_id) || self.cmd.values().any(|v| v == action_id)
    }

    pub fn is_action_rebound(&self, action_id: &str) -> bool {
        if self.bare.is_empty() && self.cmd.is_empty() {
            return false;
        }
        if self.has_override_for(action_id) {
            return true;
        }
        let Some(spec) = Self::spec_by_id(action_id) else {
            return false;
        };
        if spec.default_key.is_empty() {
            return false;
        }
        if spec.default_key.starts_with("cmd+") {
            self.cmd
                .get(spec.default_key)
                .is_some_and(|v| v != action_id)
        } else {
            self.bare
                .get(spec.default_key)
                .is_some_and(|v| v != action_id)
        }
    }

    pub fn effective_key_for(&self, action_id: &str) -> String {
        if let Some((k, _)) = self.cmd.iter().find(|(_, v)| v.as_str() == action_id) {
            return k.clone();
        }
        if let Some((k, _)) = self.bare.iter().find(|(_, v)| v.as_str() == action_id) {
            return k.clone();
        }
        let Some(spec) = Self::spec_by_id(action_id) else {
            return String::new();
        };
        if spec.default_key.is_empty() {
            return String::new();
        }
        let shadowed = if spec.default_key.starts_with("cmd+") {
            self.cmd.contains_key(spec.default_key)
        } else {
            self.bare.contains_key(spec.default_key)
        };
        if shadowed {
            String::new()
        } else {
            spec.default_key.to_string()
        }
    }

    /// Validates a captured [`KeyStroke`] against reserved Spaceman WM / modal guardrails
    /// and returns the canonical key string (`"cmd+..."` or bare key).
    pub fn validate_stroke(stroke: &KeyStroke) -> Result<String, &'static str> {
        let key = stroke.key.as_str();
        if stroke.modifiers.opt {
            return Err("Option chords are reserved for Spaceman WM");
        }
        if matches!(
            key,
            "" | "Shift" | "Control" | "Meta" | "Alt" | "Super" | "CapsLock"
        ) {
            return Err("Press a key (not a lone modifier)");
        }
        if stroke.modifiers.cmd {
            let canonical = Self::normalize_cmd_key(key, stroke.modifiers.shift);
            if canonical == "cmd+q" {
                return Err("Cmd+Q is reserved to quit Slat");
            }
            if canonical == "cmd+escape" {
                return Err("Cmd+Esc is reserved");
            }
            return Ok(canonical);
        }
        if stroke.modifiers.ctrl {
            return Err("Ctrl chords are reserved for half-page scrolling");
        }
        if matches!(key, "Escape" | "Tab") {
            return Err("Escape and Tab are reserved navigation keys");
        }
        Ok(key.to_string())
    }

    /// Assigns `canonical_key` to `action_id`, resolving any conflict cleanly and returning
    /// the label of any previously bound action that lost its key.
    pub fn set_binding(
        &mut self,
        action_id: &str,
        canonical_key: &str,
    ) -> Result<Option<&'static str>, &'static str> {
        let Some(spec) = Self::spec_by_id(action_id) else {
            return Err("Unknown action identifier");
        };
        if canonical_key.is_empty() {
            return Err("Key cannot be empty");
        }

        self.bare.retain(|_, v| v != action_id);
        self.cmd.retain(|_, v| v != action_id);

        let mut replaced_label: Option<&'static str> = None;
        if let Some(prev_id) = if canonical_key.starts_with("cmd+") {
            self.cmd.remove(canonical_key)
        } else {
            self.bare.remove(canonical_key)
        } && prev_id != action_id
        {
            replaced_label = Self::spec_by_id(&prev_id).map(|s| s.label);
        }

        if replaced_label.is_none()
            && let Some(owner) = KEYBINDING_SPECS.iter().find(|other| {
                other.id != action_id
                    && !other.default_key.is_empty()
                    && self.effective_key_for(other.id) == canonical_key
            })
        {
            replaced_label = Some(owner.label);
        }

        if canonical_key != spec.default_key {
            if canonical_key.starts_with("cmd+") {
                self.cmd
                    .insert(canonical_key.to_string(), action_id.to_string());
            } else {
                self.bare
                    .insert(canonical_key.to_string(), action_id.to_string());
            }
        }

        Ok(replaced_label)
    }

    pub fn reset_binding(&mut self, action_id: &str) {
        self.bare.retain(|_, v| v != action_id);
        self.cmd.retain(|_, v| v != action_id);
        if let Some(spec) = Self::spec_by_id(action_id)
            && !spec.default_key.is_empty()
        {
            if spec.default_key.starts_with("cmd+") {
                self.cmd.remove(spec.default_key);
            } else {
                self.bare.remove(spec.default_key);
            }
        }
    }

    pub fn reset_all(&mut self) {
        self.bare.clear();
        self.cmd.clear();
    }
}

/// User configuration loaded from `~/.config/slat/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeMode,
    pub theme_preset: ThemePreset,
    pub rail_position: RailPosition,
    pub sidebar_collapsed: bool,
    pub ui_font: UiFont,
    pub font_size: UiFontSize,
    pub accent_color: AccentColor,
    pub window_padding: WindowPadding,
    pub slat_gap: SlatGap,
    pub corner_radius: CornerRadius,
    pub search_engine_url: String,
    pub default_new_slat_url: String,
    pub auto_update_filters: bool,
    pub auto_check_updates: bool,
    pub widevine_cdm_path: Option<PathBuf>,
    pub keybindings: KeymapOverrides,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            theme_preset: ThemePreset::default(),
            rail_position: RailPosition::default(),
            sidebar_collapsed: false,
            ui_font: UiFont::default(),
            font_size: UiFontSize::default(),
            accent_color: AccentColor::default(),
            window_padding: WindowPadding::default(),
            slat_gap: SlatGap::default(),
            corner_radius: CornerRadius::default(),
            search_engine_url: "https://duckduckgo.com/?q={query}".to_string(),
            default_new_slat_url: "https://duckduckgo.com".to_string(),
            auto_update_filters: false,
            auto_check_updates: true,
            widevine_cdm_path: None,
            keybindings: KeymapOverrides::default(),
        }
    }
}

impl Config {
    /// Returns `~/.config/slat/config.toml` when `$HOME` is set.
    pub fn default_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join(".config/slat/config.toml"))
    }

    /// Loads TOML config from `path`, returning `Config::default()` if the file is missing.
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(contents) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        toml::from_str(&contents).unwrap_or_default()
    }

    /// Serializes this [`Config`] to pretty TOML and atomically writes it to `path`.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp_name = format!(
            ".{}.tmp.{}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.toml"),
            std::process::id()
        );
        let tmp_path = path.with_file_name(tmp_name);
        std::fs::write(&tmp_path, body)?;
        if let Err(err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_parses_partial_toml_and_defaults() {
        let raw = r#"
theme = "dark"
auto_update_filters = false

[keybindings.bare]
"s" = "toggle_shield"
"#;
        let cfg: Config = toml::from_str(raw).expect("valid config toml");
        assert_eq!(cfg.theme, ThemeMode::Dark);
        assert_eq!(cfg.theme_preset, ThemePreset::Classic);
        assert_eq!(cfg.rail_position, RailPosition::Top);
        assert!(!cfg.sidebar_collapsed);
        assert!(!cfg.auto_update_filters);
        assert!(cfg.auto_check_updates);
        assert_eq!(cfg.widevine_cdm_path, None);
        assert_eq!(cfg.keybindings.lookup_bare("s"), Some(Action::ToggleShield));

        let with_widevine = r#"
widevine_cdm_path = "/tmp/widevine"
"#;
        let cfg_wv: Config = toml::from_str(with_widevine).expect("valid widevine config");
        assert_eq!(
            cfg_wv.widevine_cdm_path,
            Some(PathBuf::from("/tmp/widevine"))
        );
    }

    #[test]
    fn config_save_and_load_round_trip() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let path = tmp.path().join("slat/config.toml");
        let mut cfg = Config {
            theme: ThemeMode::Dark,
            theme_preset: ThemePreset::SpatialAurora,
            rail_position: RailPosition::Left,
            sidebar_collapsed: true,
            ui_font: UiFont::PaperMono,
            font_size: UiFontSize::Large,
            accent_color: AccentColor::Emerald,
            window_padding: WindowPadding::Cozy,
            slat_gap: SlatGap::Wide,
            corner_radius: CornerRadius::Soft,
            search_engine_url: "https://kagi.com/search?q={query}".to_string(),
            default_new_slat_url: "about:blank".to_string(),
            auto_update_filters: true,
            auto_check_updates: false,
            widevine_cdm_path: Some(PathBuf::from("/opt/widevine/WidevineCdm")),
            ..Config::default()
        };
        cfg.keybindings
            .bare
            .insert("S".to_string(), "toggle_settings".to_string());
        cfg.keybindings
            .cmd
            .insert("cmd+shift+r".to_string(), "reload".to_string());

        cfg.save(&path).expect("save config.toml");
        let loaded = Config::load_or_default(&path);
        assert_eq!(loaded, cfg);
    }

    #[test]
    fn theme_preset_and_rail_position_parse_and_polarity() {
        assert_eq!(
            ThemePreset::parse_cli("classic"),
            Some(ThemePreset::Classic)
        );
        assert_eq!(ThemePreset::parse_cli("vim"), Some(ThemePreset::Classic));
        assert_eq!(
            ThemePreset::parse_cli("neo-tokyo"),
            Some(ThemePreset::NeoTokyo)
        );
        assert_eq!(
            ThemePreset::parse_cli("cyberpunk"),
            Some(ThemePreset::NeoTokyo)
        );
        assert_eq!(
            ThemePreset::parse_cli("macos"),
            Some(ThemePreset::MacOsGlass)
        );
        assert_eq!(
            ThemePreset::parse_cli("studio"),
            Some(ThemePreset::PaperStudio)
        );
        assert_eq!(
            ThemePreset::parse_cli("aurora"),
            Some(ThemePreset::SpatialAurora)
        );
        assert_eq!(ThemePreset::parse_cli("unknown"), None);

        assert_eq!(RailPosition::parse_cli("top"), Some(RailPosition::Top));
        assert_eq!(RailPosition::parse_cli("left"), Some(RailPosition::Left));
        assert_eq!(RailPosition::parse_cli("sidebar"), Some(RailPosition::Left));
        assert_eq!(RailPosition::parse_cli("bottom"), None);

        // Signature polarity under System mode, explicit overrides always respected.
        assert!(ThemePreset::NeoTokyo.resolve_dark(ThemeMode::System, false));
        assert!(!ThemePreset::NeoTokyo.resolve_dark(ThemeMode::Light, true));
        assert!(!ThemePreset::PaperStudio.resolve_dark(ThemeMode::System, true));
        assert!(ThemePreset::PaperStudio.resolve_dark(ThemeMode::Dark, false));
        assert!(ThemePreset::SpatialAurora.resolve_dark(ThemeMode::System, false));
        assert!(ThemePreset::MacOsGlass.resolve_dark(ThemeMode::System, true));
        assert!(!ThemePreset::MacOsGlass.resolve_dark(ThemeMode::System, false));

        assert_eq!(
            ThemePreset::SpatialAurora.default_rail_position(),
            RailPosition::Left
        );
        assert_eq!(
            ThemePreset::PaperStudio.default_rail_position(),
            RailPosition::Top
        );
    }

    #[test]
    fn keymap_overrides_validate_spaceman_guard_conflicts_and_reset() {
        assert_eq!(
            KeymapOverrides::validate_stroke(&KeyStroke {
                key: "1".into(),
                modifiers: Modifiers {
                    opt: true,
                    ..Modifiers::default()
                },
            }),
            Err("Option chords are reserved for Spaceman WM")
        );
        assert_eq!(
            KeymapOverrides::validate_stroke(&KeyStroke {
                key: "h".into(),
                modifiers: Modifiers {
                    opt: true,
                    shift: true,
                    ..Modifiers::default()
                },
            }),
            Err("Option chords are reserved for Spaceman WM")
        );
        assert_eq!(
            KeymapOverrides::validate_stroke(&KeyStroke::cmd("q")),
            Err("Cmd+Q is reserved to quit Slat")
        );
        assert_eq!(
            KeymapOverrides::validate_stroke(&KeyStroke::bare("Escape")),
            Err("Escape and Tab are reserved navigation keys")
        );
        assert_eq!(
            KeymapOverrides::validate_stroke(&KeyStroke::cmd_shift("r")),
            Ok("cmd+shift+r".to_string())
        );

        let mut km = KeymapOverrides::default();
        assert_eq!(km.effective_key_for("reload"), "cmd+r");
        let replaced = km.set_binding("reload", "cmd+shift+r").unwrap();
        assert_eq!(replaced, None);
        assert_eq!(km.effective_key_for("reload"), "cmd+shift+r");
        assert!(km.is_action_rebound("reload"));

        // Reassigning "cmd+r" now works without conflicting because reload left it; stealing "o" from open_omnibar reports conflict.
        let conflict = km.set_binding("toggle_shield", "o").unwrap();
        assert_eq!(conflict, Some("Open Omnibar (current Slat)"));
        assert_eq!(km.effective_key_for("toggle_shield"), "o");
        assert_eq!(km.effective_key_for("open_omnibar"), "");
        assert!(km.is_action_rebound("open_omnibar"));

        km.reset_binding("open_omnibar");
        assert_eq!(km.effective_key_for("open_omnibar"), "o");
        assert_eq!(km.effective_key_for("toggle_shield"), "");

        km.reset_all();
        assert_eq!(km.effective_key_for("reload"), "cmd+r");
        assert!(!km.has_override_for("reload"));
        assert_eq!(km.effective_key_for("toggle_overview"), "z");
        assert_eq!(km.effective_key_for("toggle_overview_cmd"), "cmd+shift+o");
    }

    #[test]
    fn keymap_validate_rejects_option_chords_pbt() {
        use tear_pbt::r#gen as pbt_gen;
        use tear_pbt::prelude::*;

        let key_gen = pbt_gen::one_of([
            pbt_gen::constant("1"),
            pbt_gen::constant("h"),
            pbt_gen::constant("j"),
            pbt_gen::constant("k"),
            pbt_gen::constant("l"),
            pbt_gen::constant("d"),
            pbt_gen::constant("i"),
            pbt_gen::constant("Space"),
            pbt_gen::constant("Escape"),
        ]);

        property(
            pbt_gen::tuple((key_gen, pbt_gen::bool(), pbt_gen::bool(), pbt_gen::bool())),
            |_cx, (key, cmd, shift, ctrl)| {
                let stroke = KeyStroke {
                    key: key.to_string(),
                    modifiers: Modifiers {
                        cmd,
                        opt: true,
                        shift,
                        ctrl,
                    },
                };
                prop_assert!(KeymapOverrides::validate_stroke(&stroke).is_err());
            },
        )
        .check();
    }
}
