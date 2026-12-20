use crate::keymap::Action;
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

/// Optional bare-key binding overrides loaded from `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct KeymapOverrides {
    #[serde(default)]
    pub bare: HashMap<String, String>,
}

impl KeymapOverrides {
    pub fn lookup_bare(&self, key: &str) -> Option<Action> {
        let name = self.bare.get(key)?;
        match name.as_str() {
            "open_omnibar" => Some(Action::OpenOmnibar),
            "open_omnibar_new_slat" => Some(Action::OpenOmnibarNewSlat),
            "toggle_layout_mode" => Some(Action::ToggleLayoutMode),
            "cycle_width_preset" => Some(Action::CycleWidthPreset),
            "close_slat" => Some(Action::CloseSlat),
            "reopen_closed_slat" => Some(Action::ReopenClosedSlat),
            "enter_hint_mode" => Some(Action::EnterHintMode { new_slat: false }),
            "enter_hint_mode_new_slat" => Some(Action::EnterHintMode { new_slat: true }),
            "enter_pass_through" => Some(Action::EnterPassThrough),
            "reload" => Some(Action::Reload),
            "toggle_shield" => Some(Action::ToggleShield),
            "toggle_help" => Some(Action::ToggleHelp),
            "toggle_settings" => Some(Action::ToggleSettings),
            _ => None,
        }
    }
}

/// User configuration loaded from `~/.config/slat/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeMode,
    pub ui_font: UiFont,
    pub font_size: UiFontSize,
    pub accent_color: AccentColor,
    pub window_padding: WindowPadding,
    pub slat_gap: SlatGap,
    pub corner_radius: CornerRadius,
    pub search_engine_url: String,
    pub default_new_slat_url: String,
    pub auto_update_filters: bool,
    pub widevine_cdm_path: Option<PathBuf>,
    pub keybindings: KeymapOverrides,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            ui_font: UiFont::default(),
            font_size: UiFontSize::default(),
            accent_color: AccentColor::default(),
            window_padding: WindowPadding::default(),
            slat_gap: SlatGap::default(),
            corner_radius: CornerRadius::default(),
            search_engine_url: "https://duckduckgo.com/?q={query}".to_string(),
            default_new_slat_url: "https://duckduckgo.com".to_string(),
            auto_update_filters: false,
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
        assert!(!cfg.auto_update_filters);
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
            ui_font: UiFont::PaperMono,
            font_size: UiFontSize::Large,
            accent_color: AccentColor::Emerald,
            window_padding: WindowPadding::Cozy,
            slat_gap: SlatGap::Wide,
            corner_radius: CornerRadius::Soft,
            search_engine_url: "https://kagi.com/search?q={query}".to_string(),
            default_new_slat_url: "about:blank".to_string(),
            auto_update_filters: true,
            widevine_cdm_path: Some(PathBuf::from("/opt/widevine/WidevineCdm")),
            ..Config::default()
        };
        cfg.keybindings
            .bare
            .insert("S".to_string(), "toggle_settings".to_string());

        cfg.save(&path).expect("save config.toml");
        let loaded = Config::load_or_default(&path);
        assert_eq!(loaded, cfg);
    }
}
