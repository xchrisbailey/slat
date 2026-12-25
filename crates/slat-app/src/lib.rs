#![forbid(unsafe_code)]
//! Native macOS Rune UI for Slat.

pub mod engine_host;
pub mod smoke;
pub mod state;
pub mod theme;
pub mod updater;
pub mod views;

pub use engine_host::{EngineBackend, MockEngineHost, RealEngineHost};
pub use state::{SlatApp, app_spec};

/// Bundled macOS multi-resolution application icon (`.icns`).
pub const APP_ICON_ICNS: &[u8] = include_bytes!("../assets/icons/AppIcon.icns");

/// Installs Slat's bundled application icon for the macOS Dock and app switcher.
pub fn install_app_icon() -> Result<(), String> {
    rune::set_app_icon(APP_ICON_ICNS.to_vec())
}
