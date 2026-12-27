#![forbid(unsafe_code)]
//! Native macOS Rune UI entry point for Slat.

use rune::App;
use slat_app::theme::color_scheme_of;
use slat_app::{SlatApp, app_spec};
use std::process::ExitCode;

fn placeholder_init() -> SlatApp {
    unreachable!("App::with_state supplies SlatApp")
}

fn main() -> ExitCode {
    if std::env::args().any(|arg| arg == "--smoke") {
        return slat_app::smoke::run();
    }

    let slat_app = match SlatApp::connect_live() {
        Ok(app) => app,
        Err(err) => {
            eprintln!("slat-app: {err}");
            return ExitCode::FAILURE;
        }
    };

    let initial_scheme = color_scheme_of(slat_app.config.theme, slat_app.config.theme_preset);
    let app = App::new(app_spec(placeholder_init))
        .transparent(true)
        .chrome(rune::Chrome {
            full_size_content: true,
            traffic_lights: Some((12.0, 10.0)),
            drag_regions: true,
        })
        .with_state(slat_app);
    let handle = app.handle();
    handle.set_color_scheme(initial_scheme);
    let h_clone = handle.clone();
    handle.update(move |state, _tx| {
        state.app_handle = Some(h_clone);
    });
    if let Err(err) = slat_app::install_app_icon() {
        eprintln!("slat-app: failed to set app icon: {err}");
    }
    app.run();
    ExitCode::SUCCESS
}
