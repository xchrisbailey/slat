//! Shared macOS-native glass surfaces, hairlines, close buttons, status dots, and keycaps.

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use rune::{BackdropBlur, Color, El, Family, Transition, Tx, el, text};
use slat_core::InputMode;

/// Applies a frosted translucent modal surface, continuous corners, specular rim,
/// multi-layer drop shadows, and a centered scale transition.
pub fn apply_modal_surface(dialog: El, palette: &ThemePalette) -> El {
    let blur = BackdropBlur::new(24.0).saturate(palette.backdrop_saturate);
    let mut styled = dialog
        .continuous_corners()
        .radius(14.0)
        .clip_rounded(14.0)
        .backdrop_blur(blur)
        .fill(palette.surface_glass)
        .border(1.0, palette.border_elevated)
        .transition(Transition::scale(0.97));
    for shadow in palette.modal_shadows() {
        styled = styled.box_shadow(shadow);
    }
    styled
}

/// Applies a compact floating surface (e.g. find bar, download toast, pagination pill)
/// with continuous corners, backdrop blur, elevated border, and multi-layer shadow.
pub fn apply_floating_surface(panel: El, palette: &ThemePalette, radius: f32) -> El {
    let blur = BackdropBlur::new(20.0).saturate(palette.backdrop_saturate);
    let mut styled = panel
        .continuous_corners()
        .radius(radius)
        .clip_rounded(radius)
        .backdrop_blur(blur)
        .fill(palette.surface_glass)
        .border(1.0, palette.border_elevated);
    for shadow in palette.floating_shadows() {
        styled = styled.box_shadow(shadow);
    }
    styled
}

/// Returns the user-facing mode label matching the active theme preset's tone.
pub fn mode_label(mode: InputMode, palette: &ThemePalette) -> &'static str {
    if palette.friendly_labels {
        mode.friendly_label()
    } else {
        mode.label()
    }
}

/// Borderless 24x24 icon close button with subtle hover/press wash and press scale feedback.
pub fn close_button(
    key_name: &str,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let icon_style = palette.text_style(14.0, 500.0, Family::Sans);
    el().key(key_name)
        .role("button")
        .size(24.0, 24.0)
        .radius(7.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.93)
        .on_press(on_press)
        .child(text("×").font(icon_style).color(palette.fg_muted))
}

/// Whisper-quiet 1pt horizontal hairline divider.
pub fn hairline_h(palette: &ThemePalette) -> El {
    el().w_full()
        .h(1.0)
        .shrink_by(0.0)
        .fill(palette.border_subtle)
}

/// Whisper-quiet 1pt vertical hairline divider of the given height in points.
pub fn hairline_v(palette: &ThemePalette, height: f32) -> El {
    el().w(1.0)
        .h(height)
        .shrink_by(0.0)
        .fill(palette.border_subtle)
}

/// Circular indicator dot sized in points.
pub fn status_dot(color: Color, size: f32) -> El {
    el().size(size, size)
        .radius(size * 0.5)
        .shrink_by(0.0)
        .fill(color)
}

/// Recessed monospace keycap pill for keyboard shortcuts.
pub fn kbd_pill(label: &str, palette: &ThemePalette) -> El {
    let kbd_style = palette.text_style(10.5, 550.0, Family::Mono);
    el().px(6.0)
        .py(2.0)
        .radius(5.0)
        .continuous_corners()
        .shrink_by(0.0)
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .child(
            text(label.to_string())
                .font(kbd_style)
                .color(palette.fg_muted),
        )
}
