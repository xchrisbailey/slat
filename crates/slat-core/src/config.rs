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
            _ => None,
        }
    }
}

/// User configuration loaded from `~/.config/slat/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeMode,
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
}
